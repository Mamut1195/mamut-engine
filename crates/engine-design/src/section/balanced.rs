//! Balanced state: the concrete reaches its crushing strain when the farthest steel yields.
use super::integral::Turned;
use super::limits::{Plane, StrainLimits};
use super::material::Curve;
use super::root::{narrow, Sample};
use super::strength::{SectionStrength, StrengthPoint};
use crate::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// Depths that differ less than this part of the height are the same.
const SAME: Real = 1e-9;

/// State where the concrete crushes and the farthest steel yields at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Balanced {
    /// Its point of the strength surface, with the bars that the section has.
    pub point: StrengthPoint,
    /// From the most compressed concrete to the neutral axis, m.
    pub neutral_axis: Real,
    /// `None` with profiles, which are not bars that can be fewer.
    pub steel: Option<BalancedSteel>,
}

/// The bars in tension of a balanced state, and how much of them balances the section.
///
/// More of them, in the same places, and the concrete crushes before the farthest one yields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BalancedSteel {
    /// Area of the bars with bond beyond the neutral axis, m².
    pub area: Real,
    /// From the most compressed concrete to their centroid, m.
    pub depth: Real,
    /// Of the concrete from its most compressed point to that depth, m²: `b d` in a rectangle.
    pub effective_area: Real,
    /// Area of those bars that balances the axial force, the concrete, and the other bars, m².
    /// `None` if the compression is so large that no steel does.
    pub balanced_area: Option<Real>,
    /// The one that balances the concrete alone, without other bars nor axial force, m².
    pub concrete_area: Real,
}

impl BalancedSteel {
    /// `area` over the effective one: what the section has.
    pub fn ratio(&self) -> Real {
        self.area / self.effective_area
    }

    /// `balanced_area` over the effective one.
    pub fn balanced_ratio(&self) -> Option<Real> {
        self.balanced_area.map(|area| area / self.effective_area)
    }

    /// `concrete_area` over the effective one: that of a section with bars only in tension.
    pub fn concrete_ratio(&self) -> Real {
        self.concrete_area / self.effective_area
    }
}

impl SectionStrength {
    /// Balanced state with the compressed face at `angle`, as in [`Self::curve`].
    ///
    /// The farthest steel is the bar with bond, or the profile, at the largest depth; its
    /// strain counts the one that it had before the section worked. `axial` is the axial force
    /// for the area of the bars, N, tension positive; with a reduction, it is the reduced one.
    /// `yield_strain` is that of the farthest steel; without it, the one where its curve
    /// leaves its first straight line.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite and `ENG-E-0010` for a yield strain that is
    /// not positive, that the steel already has, or above its strain limit.
    pub fn balanced(
        &self,
        angle: Real,
        axial: Real,
        yield_strain: Option<Real>,
    ) -> EResult<Balanced> {
        finite(angle, "angle (rad)")?;
        finite(axial, "axial force (N)")?;
        if let Some(strain) = yield_strain {
            positive(strain, "yield strain")?;
        }
        let mut turned = self.turned(angle);
        let [depth, strain] = turned
            .farthest(yield_strain)
            .ok_or_else(|| invalid("The balanced state needs a bar with bond, or a profile."))?;
        if strain <= 0.0 {
            return Err(invalid(format!(
                "The farthest steel has already passed its yield strain by {:.4e} before the section works, so there is no balanced state.",
                0.0 - strain
            )));
        }
        let plane = self.balanced_plane(&turned, depth, strain)?;
        let force = turned.forces(plane);
        let point = self.point_at(&turned, plane, force);
        let above = turned.above();
        let neutral_axis = above - plane.top / plane.slope;
        if self.section().joined.iter().any(|part| part.steel) {
            return Ok(Balanced {
                point,
                neutral_axis,
                steel: None,
            });
        }
        let [area, moment, tension] = turned.stretched(plane, SAME * self.limits().crushing);
        if tension <= 0.0 {
            return Err(invalid(
                "The bars in tension have no stress in the balanced state.",
            ));
        }
        let concrete = -turned.concrete_axial(plane);
        // What the bars in tension have to pull, over what they pull.
        let needed = (axial / point.factor - (force[0] - tension)) / tension;
        let steel = BalancedSteel {
            area,
            depth: above + moment / area,
            effective_area: turned.area_to(moment / area),
            balanced_area: (needed > 0.0).then_some(needed * area),
            concrete_area: concrete / tension * area,
        };
        Ok(Balanced {
            point,
            neutral_axis,
            steel: Some(steel),
        })
    }

    /// Plane at the crushing of the concrete with a strain at some depth.
    fn balanced_plane(&self, turned: &Turned<'_>, depth: Real, strain: Real) -> EResult<Plane> {
        let at = |plane: Plane| plane.top + plane.slope * depth;
        let breaks = |limit: Real| {
            invalid(format!(
                "The farthest steel yields {strain:.4e} after the section starts to work, above its strain limit of {limit:.4e}: it breaks before the concrete crushes.",
            ))
        };
        let limits = self.limits();
        if turned.reach.is_none() {
            let slope = (strain + limits.crushing) / depth;
            let plane = Plane {
                top: -limits.crushing,
                slope,
            };
            return match limits.steel {
                Some(limit) if turned.bar_strain(plane) > limit * (1.0 + SAME) => {
                    Err(breaks(limit))
                }
                _ => Ok(plane),
            };
        }
        let eval = |t: Real| {
            let plane = self.plane(turned, t);
            Sample {
                x: t,
                f: at(plane) - strain,
                value: plane,
            }
        };
        // From where the steel is at its limit to uniform compression.
        let (first, last) = (eval(1.0), eval(StrainLimits::END));
        if first.f < 0.0 {
            return Err(breaks(limits.steel.unwrap_or(strain)));
        }
        let [a, b] = narrow(first, last, 1e-15, eval);
        Ok(if a.f.abs() <= b.f.abs() {
            a.value
        } else {
            b.value
        })
    }
}

impl Turned<'_> {
    /// Depth from the face of the farthest steel, and how much the section strains there when
    /// it yields.
    fn farthest(&self, given: Option<Real>) -> Option<[Real; 2]> {
        let own = |line: &[[Real; 2]]| given.unwrap_or_else(|| first_line(line));
        let bars = self
            .bonded()
            .map(|(depth, steel, initial)| [depth, own(steel) - initial]);
        let mut all: Vec<[Real; 2]> = bars.collect();
        for part in self.joined().iter().filter(|part| part.steel) {
            if let Curve::Points(line) = &part.curve().0 {
                let corners = part.shape().edges();
                all.extend(corners.map(|(p, _)| [self.depth(p), own(line) - part.own_strain(p)]));
            }
        }
        let deepest = all.iter().fold(Real::NEG_INFINITY, |m, s| m.max(s[0]));
        let there = all
            .into_iter()
            .filter(|s| deepest - s[0] <= SAME * self.height);
        // Of those at the same depth, the first one that yields.
        there.min_by(|a, b| a[1].total_cmp(&b[1]))
    }
}

/// Strain where a line of points leaves its first straight part.
fn first_line(line: &[[Real; 2]]) -> Real {
    let slope = |w: &[[Real; 2]]| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]);
    let mut parts = line.windows(2);
    let mut end = parts.next().map_or(0.0, |w| w[1][0]);
    let first = line.windows(2).next().map_or(0.0, slope);
    for part in parts {
        if (slope(part) - first).abs() > SAME * first.abs() {
            break;
        }
        end = part[1][0];
    }
    end
}
