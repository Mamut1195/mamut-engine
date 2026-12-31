//! Slabs that are also stretched in their plane, as those that work as a diaphragm or the wall
//! of a tank.
//!
//! The tension takes part of the bars, so what is left for bending comes from the section of
//! the bars with that axial force: [`StripStrength`]. The shear in the plane goes to the bars
//! as the torsion does, through struts at an angle. Compression in the plane helps the bars,
//! and here it counts as zero.
//!
//! With tension, the moment that a face resists can be negative: bars near the other face,
//! pulled at mid depth, need some bending that stretches theirs.
use super::{FaceMoments, Mesh, Moments};
use crate::section::SectionStrength;
use crate::{finite, invalid};
use engine_core::{EResult, Real};
use std::f64::consts::FRAC_PI_2;

/// Tensions of the table, as shares of the largest one.
const STEPS: u32 = 16;
/// The last one, just below the tension that leaves no bending at all.
const LAST: Real = 0.999;
/// Halvings of the interval where the strength is; the last one is below rounding.
const HALVINGS: usize = 52;

/// Moment that the bars of one direction resist with each tension, per unit width.
#[derive(Clone, Debug, PartialEq)]
pub struct StripStrength {
    /// `[tension, moment of the positive face, of the negative one]`, from no tension.
    points: Vec<[Real; 3]>,
}

impl StripStrength {
    /// From a section of any width along its y, with the thickness of the slab along z and the
    /// negative face, the top one, toward +z. Without `tension` it skips the slabs that have
    /// some, which is faster. The tension acts at the middle of its depth, and the moments are
    /// about it, wherever the section has its origin.
    ///
    /// Between its points it is a line, below the curve of a section whose factor is constant.
    ///
    /// # Errors
    /// Those of [`SectionStrength::strength_toward`].
    pub fn new(section: &SectionStrength, tension: bool) -> EResult<Self> {
        let width = section.height(0.0);
        let most = section.pure_tension();
        let middle = section.section().middle();
        let mut points: Vec<[Real; 3]> = Vec::with_capacity(STEPS as usize + 1);
        for step in 0..=if tension { STEPS } else { 0 } {
            let share = Real::from(step) / Real::from(STEPS);
            let axial = most * share.min(LAST);
            // The moment that compresses the +z face is negative about y.
            let toward = |angle: Real| -> EResult<Option<Real>> {
                let point = section.strength_toward(axial, angle)?;
                Ok(point.map(|p| -angle.signum() * (p.force[1] - axial * middle) / width))
            };
            let found = [toward(FRAC_PI_2)?, toward(-FRAC_PI_2)?];
            let [positive, negative] = match points.last() {
                None => found.map(|m| m.unwrap_or(0.0).max(0.0)),
                // Never more than with less tension, so that a larger demand is always worse.
                Some(&[_, positive, negative]) => match found {
                    [Some(p), Some(n)] => [p.min(positive), n.min(negative)],
                    _ => break,
                },
            };
            points.push([axial / width, positive, negative]);
        }
        Ok(Self { points })
    }

    /// Moments that it resists on the positive and the negative face with a tension, or `None`
    /// if the tension alone is too much.
    pub fn at(&self, tension: Real) -> Option<[Real; 2]> {
        let after = self.points.partition_point(|p| p[0] < tension);
        let next = self.points.get(after)?;
        let Some(before) = after.checked_sub(1).map(|i| self.points[i]) else {
            return Some([next[1], next[2]]);
        };
        let share = (tension - before[0]) / (next[0] - before[0]);
        Some([1, 2].map(|i| before[i] + share * (next[i] - before[i])))
    }
}

/// What reaches the bars of both directions at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Demand {
    /// Moments of the slab.
    pub moments: Moments,
    /// Tension of the bars of each direction, per unit width across them, not negative; see
    /// [`Mesh::tension`].
    pub tension: [Real; 2],
}

impl Mesh {
    /// Tension that the forces in the plane `[x, y, xy]`, N/m, give to the bars of each
    /// direction, with the least sum.
    ///
    /// # Errors
    /// `ENG-E-0008` for forces that are not finite.
    pub fn tension(&self, [x, y, xy]: [Real; 3]) -> EResult<[Real; 2]> {
        Ok(self.required(Moments { x, y, xy })?.positive)
    }

    /// Demand over strength when the moments and the tensions grow together: up to 1 the bars
    /// resist. `None` when they do not resist at any scale.
    ///
    /// # Errors
    /// As [`Self::utilization`].
    pub fn utilization_with_tension(
        &self,
        demand: &Demand,
        strength: [&StripStrength; 2],
    ) -> EResult<Option<Real>> {
        check(demand.tension)?;
        if demand.tension == [0.0; 2] {
            let [first, second] = strength.map(|s| s.at(0.0).unwrap_or([0.0; 2]));
            let bars = FaceMoments {
                positive: [first[0], second[0]],
                negative: [first[1], second[1]],
            };
            return self.utilization(demand.moments, bars);
        }
        let parts = self.parts(demand.moments)?;
        Ok(share(|scale| {
            let r = [0, 1].map(|i| strength[i].at(scale * demand.tension[i]));
            let [Some(first), Some(second)] = r else {
                return false;
            };
            let [a, b, c] = parts.map(|v| scale * v);
            [1.0, -1.0].iter().zip(0..2).all(|(sense, face)| {
                let left = [first[face] - sense * a, second[face] - sense * b];
                left[0] >= 0.0 && left[1] >= 0.0 && left[0] * left[1] >= c * c
            })
        }))
    }
}

/// Demand over strength of the bars of one direction alone, whose needs come from
/// [`Mesh::apart`] as `[positive, negative]`; `None` when they do not resist at any scale.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite and `ENG-E-0010` for a negative tension.
pub fn strip_utilization(
    needs: [Real; 2],
    tension: Real,
    strength: &StripStrength,
) -> EResult<Option<Real>> {
    check([tension, 0.0])?;
    for need in needs {
        finite(need, "slab moment (N·m/m)")?;
    }
    if tension == 0.0 && needs.iter().all(|m| *m <= 0.0) {
        return Ok(Some(0.0));
    }
    Ok(share(|scale| {
        let resisted = strength.at(scale * tension);
        resisted.is_some_and(|r| (0..2).all(|face| r[face] >= scale * needs[face]))
    }))
}

fn check(tension: [Real; 2]) -> EResult<()> {
    for value in tension {
        if finite(value, "tension of the bars (N/m)")? < 0.0 {
            return Err(invalid("The tension of the bars cannot be negative."));
        }
    }
    Ok(())
}

/// Inverse of the largest scale that resists. What resists at a scale resists at any smaller
/// one, because the states that some bars resist are a convex set around zero.
fn share(resists: impl Fn(Real) -> bool) -> Option<Real> {
    let (mut low, mut high) = (0.0, 1.0);
    if resists(1.0) {
        while resists(high) {
            low = high;
            high *= 2.0;
            if high > 1e15 {
                return Some(0.0);
            }
        }
    } else {
        low = 0.5;
        while !resists(low) {
            high = low;
            low *= 0.5;
            if low < 1e-15 {
                return None;
            }
        }
    }
    for _ in 0..HALVINGS {
        let middle = 0.5 * (low + high);
        if resists(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(1.0 / low)
}
