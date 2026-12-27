//! Slopes whose ground had no time to drain: rapid drawdown, in the three stages of Duncan, Wright
//! and Wong (1990).
//!
//! 1. The slope before, with drained strengths and its own water, gives on each base the
//!    effective normal stress and the shear stress under which the soil consolidated.
//! 2. With them, the soils that do not drain take an undrained strength, and the slope is solved
//!    with the water after.
//! 3. Where the drained strength with the water after is lower than that one, it takes its place,
//!    and the slope is solved again. That is its factor of safety.
//!
//! The soils that do not drain keep the water that they had: they weigh as saturated below the
//! higher of the two.
//!
//! With the same water before and after, and an earthquake, it is the pseudostatic analysis with
//! undrained strengths: the earthquake does not act in the first stage. The surcharges and the
//! anchors act in all of them.
use super::body::Body;
use super::{finite, friction_angle, invalid, not_negative};
use super::{Method, SlipSurface, Slope, Solution, Strength, Water};
use engine_core::math;
use engine_core::{EResult, Real};

/// Undrained strength of a soil from consolidated undrained triaxial tests: the line
/// `c + σ·tan φ` that touches the circles of the total stresses, consolidated the same all around.
/// The effective line is the [`Strength`] of the soil.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Undrained {
    /// Pa, not negative.
    pub cohesion: Real,
    /// rad, in `[0, π/2)`.
    pub friction_angle: Real,
}

/// What the ground consolidated under, and what does not drain.
#[derive(Clone, Debug, PartialEq)]
pub struct Consolidated {
    /// Before; `None` if there was none.
    pub water: Option<Water>,
    /// Of each region of the ground, in its order; `None` for those that drain.
    pub undrained: Vec<Option<Undrained>>,
}

/// The three stages of a slip surface.
#[derive(Clone, Debug, PartialEq)]
pub struct Stages {
    /// Factor of safety before.
    pub before: Real,
    /// That of the second stage, without looking at the drained strengths.
    pub undrained: Real,
    /// The last one, with its factor of safety and its forces.
    pub last: Solution,
    /// The mass of the last one, with the strength of each slice.
    pub body: Body,
    /// For each of its slices, whether it kept its undrained strength.
    pub kept: Vec<bool>,
}

impl Undrained {
    /// Shear strength on the plane of failure of a soil that consolidated under an effective
    /// normal stress and a shear stress, Pa, with the effective cohesion and friction angle.
    ///
    /// It goes in a line between that of the same stress all around and the effective one, by how
    /// far the ratio of the principal stresses at consolidation is from that at failure. If one of
    /// them is a tension, it is the lower of the two.
    pub fn strength(&self, normal: Real, shear: Real, cohesion: Real, angle: Real) -> Real {
        let (sin, cos) = (math::sin(angle), math::cos(angle));
        let total = math::sin(self.friction_angle);
        let scale = cos / (1.0 - total);
        let even = scale * (self.cohesion * math::cos(self.friction_angle) + normal * total);
        let effective = cohesion + normal * sin / cos;
        let consolidated = [
            normal + shear * (sin + 1.0) / cos,
            normal + shear * (sin - 1.0) / cos,
        ];
        let failed = [
            (normal + cohesion * cos) * (1.0 + sin),
            (normal - cohesion * cos) * (1.0 - sin),
        ];
        if consolidated[1] <= 0.0 || failed[1] <= 0.0 {
            return even.min(effective).max(0.0);
        }
        let last = failed[0] / failed[1];
        if last <= 1.0 {
            return even.min(effective).max(0.0);
        }
        let own = (consolidated[0] / consolidated[1]).clamp(1.0, last);
        ((last - own) * even + (own - 1.0) * effective) / (last - 1.0)
    }
}

impl Slope {
    /// Factor of safety and forces of a slip surface: those of [`Self::stages`] if the ground was
    /// [`Consolidated`], and those of its [`Body`] otherwise.
    ///
    /// # Errors
    /// Those of [`Self::body`] and of the method.
    pub fn solve(
        &self,
        surface: &SlipSurface,
        slices: usize,
        method: &Method,
    ) -> EResult<Solution> {
        self.solve_cut(&self.body(surface, slices)?, surface, slices, method)
    }

    /// [`Self::solve`] with the mass already cut.
    pub(super) fn solve_cut(
        &self,
        body: &Body,
        surface: &SlipSurface,
        slices: usize,
        method: &Method,
    ) -> EResult<Solution> {
        if self.consolidated.is_some() {
            Ok(self.stages(surface, slices, method)?.last)
        } else {
            body.solve(method)
        }
    }

    /// Checks what the ground consolidated under.
    pub(super) fn check_consolidated(&self) -> EResult<()> {
        let Some(own) = &self.consolidated else {
            return Ok(());
        };
        let regions = self.ground.regions();
        if own.undrained.len() != regions.len() {
            return Err(invalid(
                "give an undrained strength, or none, for each region.",
            ));
        }
        if let Some(water) = &own.water {
            water.check(self.ground.range(), self.ground.tolerance())?;
        }
        for (region, undrained) in regions.iter().zip(&own.undrained) {
            let Some(undrained) = undrained else {
                continue;
            };
            not_negative(undrained.cohesion, "undrained cohesion (Pa)")?;
            friction_angle(undrained.friction_angle)?;
            if !matches!(region.soil.strength, Strength::MohrCoulomb { .. }) {
                return Err(invalid(
                    "a soil consolidated before needs its effective cohesion and friction angle.",
                ));
            }
        }
        Ok(())
    }

    /// The three stages of a slip surface.
    ///
    /// Where the slope already failed before, the soil is taken at failure: its undrained strength
    /// is the effective one of that stress.
    ///
    /// # Errors
    /// Those of [`Self::body`] and of the method, and `ENG-E-0010` if nothing was
    /// [`Consolidated`].
    pub fn stages(&self, surface: &SlipSurface, slices: usize, method: &Method) -> EResult<Stages> {
        let Some(own) = &self.consolidated else {
            return Err(invalid("say what the ground consolidated under."));
        };
        // Each one is cut where either water changes something, so their slices agree.
        let before = Slope {
            water: own.water.clone(),
            seismic: None,
            consolidated: Some(Consolidated {
                water: self.water.clone(),
                undrained: vec![None; own.undrained.len()],
            }),
            ..self.clone()
        };
        let start = before.body(surface, slices)?.solve(method)?;
        let drained = self.body(surface, slices)?;
        let mut body = drained.clone();
        for (slice, base) in body.slices.iter_mut().zip(&start.bases) {
            let region = slice.region;
            let strength = self.ground.regions()[region].soil.strength;
            if let (
                Some(undrained),
                Strength::MohrCoulomb {
                    cohesion,
                    friction_angle,
                },
            ) = (own.undrained[region], strength)
            {
                let normal = ((base.normal - base.pore) / base.length).max(0.0);
                let shear = base.shear / base.length;
                let found = undrained.strength(normal, shear, cohesion, friction_angle);
                slice.cohesion = finite(found, "undrained strength (Pa)")? * slice.length;
                slice.friction = 0.0;
                slice.pore = 0.0;
            }
        }
        let second = body.solve(method)?;
        let mut kept = Vec::with_capacity(body.slices.len());
        let mut lowered = false;
        let pairs = body.slices.iter_mut().zip(&drained.slices);
        for ((slice, own_slice), base) in pairs.zip(&second.bases) {
            let undrained = own.undrained[slice.region].is_some();
            let normal = (base.normal - own_slice.pore).max(0.0);
            let lower = own_slice.cohesion + normal * own_slice.friction < slice.cohesion;
            if undrained && lower {
                *slice = *own_slice;
                lowered = true;
            }
            kept.push(undrained && !lower);
        }
        let undrained = second.factor;
        let last = if lowered { body.solve(method)? } else { second };
        Ok(Stages {
            before: start.factor,
            undrained,
            last,
            body,
            kept,
        })
    }
}
