//! Elastic pressure of loads on the surface of the ground, parallel to the wall.
//!
//! In a half-space, a line load `P` at a distance `x` gives at depth `z` the horizontal stress
//! `(2P/π)·x²z/(x² + z²)²` (Flamant). A strip is its integral over `x`. Both are integrated along
//! the wall in closed form.
use super::{finite, invalid, not_negative, positive, Cut, Thrust};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Line load on level ground, parallel to the wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineLoad {
    /// Load, N/m, not negative.
    pub load: Real,
    /// Distance from the wall, m, positive.
    pub distance: Real,
    /// Times the stress of the half-space: 1 when the wall moves with the ground, 2 when it
    /// is rigid and does not, as if an equal load stood on the other side.
    pub wall_factor: Real,
}

/// Uniform load on a strip of level ground, parallel to the wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripLoad {
    /// Pressure on the ground, Pa, not negative.
    pub pressure: Real,
    /// Distance from the wall to the near edge, m, not negative.
    pub near: Real,
    /// Distance from the wall to the far edge, m.
    pub far: Real,
    /// As [`LineLoad::wall_factor`].
    pub wall_factor: Real,
}

impl LineLoad {
    /// `factor·P/π`, N/m.
    fn scale(&self) -> EResult<Real> {
        positive(self.distance, "distance of the line load (m)")?;
        Ok(
            not_negative(self.load, "line load (N/m)")?
                * positive(self.wall_factor, "wall factor")?
                / PI,
        )
    }

    /// Pressure on the wall at a depth, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a negative load or
    /// depth, or a distance or factor that is not positive.
    pub fn pressure_at(&self, depth: Real) -> EResult<Real> {
        let scale = self.scale()?;
        let z = not_negative(depth, "depth (m)")?;
        let r = math::hypot(self.distance, z);
        let (sin, cos) = (self.distance / r, z / r);
        finite(2.0 * scale * sin * sin * cos / r, "pressure (Pa)")
    }
}

impl Thrust for LineLoad {
    fn above(&self, depth: Real) -> EResult<Cut> {
        let scale = self.scale()?;
        let z = not_negative(depth, "depth of the cut (m)")?;
        let cos = z / math::hypot(self.distance, z);
        let moment = z - self.distance * math::atan2(z, self.distance);
        Ok(Cut {
            force: finite(scale * cos * cos, "force (N/m)")?,
            moment: finite(scale * moment, "moment (N·m/m)")?,
        })
    }
}

impl StripLoad {
    /// `factor·q/π`, Pa.
    fn scale(&self) -> EResult<Real> {
        not_negative(self.near, "near edge of the strip (m)")?;
        if finite(self.far, "far edge of the strip (m)")? <= self.near {
            return Err(invalid(
                "Earth pressure: the far edge of the strip must be beyond the near one.",
            ));
        }
        Ok(not_negative(self.pressure, "pressure of the strip (Pa)")?
            * positive(self.wall_factor, "wall factor")?
            / PI)
    }

    /// Pressure on the wall at a depth, Pa. At the surface it is zero, or the factor times half
    /// the load if the strip touches the wall.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a negative load,
    /// distance or depth, edges out of order, or a factor that is not positive.
    pub fn pressure_at(&self, depth: Real) -> EResult<Real> {
        let scale = self.scale()?;
        let z = not_negative(depth, "depth (m)")?;
        if z == 0.0 {
            return Ok(if self.near == 0.0 {
                scale * PI / 2.0
            } else {
                0.0
            });
        }
        // ∫ 2x²z/(x² + z²)² dx = atan(x/z) − xz/(x² + z²).
        let at = |x: Real| {
            let r = math::hypot(x, z);
            math::atan2(x, z) - (x / r) * (z / r)
        };
        finite(scale * (at(self.far) - at(self.near)), "pressure (Pa)")
    }
}

impl Thrust for StripLoad {
    fn above(&self, depth: Real) -> EResult<Cut> {
        let scale = self.scale()?;
        let z = not_negative(depth, "depth of the cut (m)")?;
        if z == 0.0 {
            return Ok(Cut::ZERO);
        }
        // The line load integrated over x: ∫ z²/(x² + z²) dx and ∫ (z − x·atan(z/x)) dx.
        let force = |x: Real| z * math::atan2(x, z);
        let moment =
            |x: Real| (x * z + z * z * math::atan2(x, z) - x * x * math::atan2(z, x)) / 2.0;
        Ok(Cut {
            force: finite(scale * (force(self.far) - force(self.near)), "force (N/m)")?,
            moment: finite(
                scale * (moment(self.far) - moment(self.near)),
                "moment (N·m/m)",
            )?,
        })
    }
}
