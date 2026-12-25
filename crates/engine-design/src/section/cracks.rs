//! Spacing of cracks and strain between them, from the bond of the bars.
//!
//! A crack leaves the concrete around the bars without stress. Bond gives it back along the
//! bar until the concrete reaches its tensile strength and cracks again. Codes agree on this
//! and differ in the factors, so the caller gives them.
use super::parts::Section;
use super::service::{CrackWidth, ServiceState};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Factors of the bond between bars and concrete.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bond {
    /// Depth of the concrete that the bars crack, from the face with most tension, m. It
    /// never goes past the neutral axis.
    pub depth: Real,
    /// Spacing that each unit of clear cover adds.
    pub cover_factor: Real,
    /// Spacing that each unit of bar diameter over steel ratio adds. By equilibrium, with
    /// constant bond stress τ, the least spacing is `fct / (4 τ)` and the largest its double.
    pub bond_factor: Real,
    /// Tensile strength of the concrete, Pa.
    pub tensile_strength: Real,
    /// Elastic modulus of the steel over that of the concrete.
    pub modular_ratio: Real,
    /// Mean stress of the concrete between cracks over its tensile strength, 0 to 1.
    pub mean_tension: Real,
    /// Least mean strain, as a share of the strain of the bar at the crack, 0 to 1.
    pub least_strain: Real,
}

/// Cracks of a section under service loads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cracks {
    /// Distance between cracks, m.
    pub spacing: Real,
    /// Mean strain that the concrete between cracks takes away.
    pub stiffening: Real,
    /// Width with both.
    pub width: CrackWidth,
    /// Area of the bars over that of the concrete that they crack.
    pub ratio: Real,
    /// Clear cover of the bar farthest inside that concrete, m.
    pub cover: Real,
    /// Bar diameter with the same area and perimeter as all of them, m.
    pub diameter: Real,
}

impl Bond {
    /// Checks that the factors are in range.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` when they are not.
    pub fn check(&self) -> EResult<()> {
        positive(self.depth, "depth of cracked concrete (m)")?;
        positive(self.tensile_strength, "tensile strength (Pa)")?;
        positive(self.modular_ratio, "modular ratio")?;
        if finite(self.cover_factor, "cover factor")? < 0.0
            || finite(self.bond_factor, "bond factor")? < 0.0
            || self.cover_factor + self.bond_factor == 0.0
        {
            return Err(invalid(
                "Cover and bond factors cannot be negative, nor both zero.",
            ));
        }
        for (value, name) in [
            (self.mean_tension, "mean tension"),
            (self.least_strain, "least strain"),
        ] {
            if !(0.0..=1.0).contains(&finite(value, name)?) {
                return Err(invalid(format!("The {name} goes from 0 to 1.")));
            }
        }
        Ok(())
    }
}

impl Section {
    /// Spacing and width of the cracks of a state of this section. `None` when no bar is in
    /// tension.
    ///
    /// The concrete that the bars crack is a strip along the face with most tension. In a
    /// section stretched without bending it is all of it, which gives the largest spacing.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for factors out of range, or when the strip has no bars.
    pub fn cracks(&self, state: &ServiceState, bond: &Bond) -> EResult<Option<Cracks>> {
        bond.check()?;
        let most = state
            .bars
            .iter()
            .zip(&self.bars)
            .filter(|(_, placed)| placed.fixed.is_none())
            // Only what a tendon gains since the concrete around it had no strain.
            .map(|([strain, stress], placed)| [*strain, stress - self.bar_stress(placed, 0.0)])
            .fold([0.0; 2], |m: [Real; 2], b| if b[0] > m[0] { b } else { m });
        let [strain, stress] = most;
        if strain <= 0.0 {
            return Ok(None);
        }
        let toward = [-math::cos(state.angle), -math::sin(state.angle)];
        let along = |p: [Real; 2]| p[0] * toward[0] + p[1] * toward[1];
        let slope = math::hypot(state.strains[1], state.strains[2]);
        let shape = self.shape();
        let face = shape
            .edges()
            .fold(Real::NEG_INFINITY, |m, (p, _)| m.max(along(p)));
        let depth = if slope > 0.0 {
            bond.depth.min(state.far_strain / slope)
        } else {
            Real::INFINITY
        };
        let limit = face - depth;
        let (mut steel, mut perimeter, mut cover) = (0.0, 0.0, 0.0);
        let bonded = self.bars.iter().filter(|placed| placed.fixed.is_none());
        let bonded = bonded.map(|placed| placed.bar);
        for bar in bonded.filter(|b| along([b.y, b.z]) >= limit) {
            let diameter = math::sqrt(4.0 * bar.area / PI);
            steel += bar.area;
            perimeter += PI * diameter;
            cover = Real::max(cover, shape.depth_of([bar.y, bar.z]) - diameter / 2.0);
        }
        if steel == 0.0 {
            return Err(invalid(
                "No bar is within the depth of cracked concrete; the depth is too small.",
            ));
        }
        let ratio = steel / shape.area_beyond(toward, limit);
        let diameter = 4.0 * steel / perimeter;
        let spacing = bond.cover_factor * cover + bond.bond_factor * diameter / ratio;
        // Stress of the bars at a crack that has just opened, over their secant modulus.
        let opening = bond.tensile_strength * (1.0 + bond.modular_ratio * ratio) / ratio;
        let stiffening = if stress > 0.0 {
            bond.mean_tension * opening * strain / stress
        } else {
            0.0
        };
        let stiffening = stiffening.min((1.0 - bond.least_strain) * strain);
        Ok(Some(Cracks {
            spacing,
            stiffening,
            width: state.crack_width(spacing, stiffening)?,
            ratio,
            cover,
            diameter,
        }))
    }
}
