//! Elevated tank with two masses: the structure with the impulsive liquid, and the convective
//! liquid.
use crate::{finite, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Two masses in a row on two springs, from the ground up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoMass {
    /// Impulsive liquid, container and the part of the support that moves with them, kg.
    pub lower_mass: Real,
    /// Horizontal stiffness of the support at the level of that mass, N/m.
    pub support_stiffness: Real,
    /// Convective liquid, kg.
    pub convective_mass: Real,
    /// Its spring, N/m.
    pub convective_stiffness: Real,
}

/// Mode of a [`TwoMass`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElevatedMode {
    /// Period, s.
    pub period: Real,
    /// Displacements of the lower and the convective mass, m, for a spectral displacement of
    /// 1 m: the shape times its participation. Those of the two modes add up to 1 for each mass.
    pub shape: [Real; 2],
    /// Mass that the base shear sees, kg. Those of the two modes add up to the whole.
    pub effective_mass: Real,
}

impl TwoMass {
    /// The two modes, the longer period first.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for values that are not
    /// positive.
    pub fn modes(&self) -> EResult<[ElevatedMode; 2]> {
        let m0 = positive(self.lower_mass, "lower mass (kg)")?;
        let m1 = positive(self.convective_mass, "convective mass (kg)")?;
        let k0 = positive(self.support_stiffness, "stiffness of the support (N/m)")?;
        let k1 = positive(self.convective_stiffness, "convective stiffness (N/m)")?;
        // With displacements times the root of each mass: [[a, −c], [−c, b]].
        let (a, b) = ((k0 + k1) / m0, k1 / m1);
        let c = k1 / math::sqrt(m0) / math::sqrt(m1);
        let high = (a + b) / 2.0 + math::hypot((a - b) / 2.0, c);
        // The product of the two is k0·k1/(m0·m1), which keeps the digits of the lower one.
        let low = (k0 / m0) * (k1 / m1) / high;
        let mode = |square: Real| -> EResult<ElevatedMode> {
            // The row with the larger difference keeps the digits.
            let v = if (a - square).abs() > (b - square).abs() {
                [c, a - square]
            } else {
                [b - square, c]
            };
            let roots = [math::sqrt(m0), math::sqrt(m1)];
            let gain = (v[0] * roots[0] + v[1] * roots[1]) / (v[0] * v[0] + v[1] * v[1]);
            let shape = [v[0] / roots[0] * gain, v[1] / roots[1] * gain];
            Ok(ElevatedMode {
                period: finite(2.0 * PI / math::sqrt(square), "period (s)")?,
                shape,
                effective_mass: finite(m0 * shape[0] + m1 * shape[1], "effective mass (kg)")?,
            })
        };
        Ok([mode(low)?, mode(high)?])
    }

    /// Horizontal force on each mass, N, for the spectral acceleration of a mode, m/s². Their
    /// sum is its base shear; their moments use the heights of the impulsive and convective
    /// liquid **with** the pressure on the floor.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn forces(&self, mode: &ElevatedMode, acceleration: Real) -> EResult<[Real; 2]> {
        let force = |mass: Real, shape: Real| finite(mass * shape * acceleration, "force (N)");
        Ok([
            force(self.lower_mass, mode.shape[0])?,
            force(self.convective_mass, mode.shape[1])?,
        ])
    }

    /// Shear, N, and moment, N·m, at the base of the support in a mode, with the heights of the
    /// lower and the convective mass above it, m.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn base(
        &self,
        mode: &ElevatedMode,
        acceleration: Real,
        heights: [Real; 2],
    ) -> EResult<[Real; 2]> {
        let [lower, slow] = self.forces(mode, acceleration)?;
        Ok([
            finite(lower + slow, "shear (N)")?,
            finite(lower * heights[0] + slow * heights[1], "moment (N·m)")?,
        ])
    }
}
