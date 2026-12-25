//! Lateral-torsional buckling in closed form.
use super::properties::{Elasticity, Properties};
use crate::{finite, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Beam bent about its strong axis between two points that hold it sideways.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LateralBuckling {
    /// Effective length for bending sideways, m.
    pub weak_length: Real,
    /// Effective length for warping, m.
    pub torsion_length: Real,
    /// Whether the compressed side is that of positive `u`; see [`Properties`].
    pub positive_side_compressed: bool,
    /// Factor of the moment diagram, over a uniform moment.
    pub moment_factor: Real,
    /// Factor of the height of the load.
    pub height_factor: Real,
    /// Factor of the monosymmetry; 1 with a uniform moment.
    pub monosymmetry_factor: Real,
    /// Distance from the shear center to the load, m, positive when the load pushes toward
    /// the shear center, as on the top flange, and so makes the beam less stable.
    pub load_height: Real,
}

impl LateralBuckling {
    /// Uniform moment on a length with simple supports that let its ends warp.
    pub fn uniform(length: Real, positive_side_compressed: bool) -> Self {
        Self {
            weak_length: length,
            torsion_length: length,
            positive_side_compressed,
            moment_factor: 1.0,
            height_factor: 0.0,
            monosymmetry_factor: 1.0,
            load_height: 0.0,
        }
    }

    /// Largest moment of the diagram when the beam buckles, N·m, positive.
    ///
    /// Exact for a uniform moment; for others it is as good as the three factors, which the
    /// caller gives. [`super::ThinBar`] needs none.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn critical_moment(&self, material: Elasticity, properties: &Properties) -> EResult<Real> {
        let Elasticity { e, g } = material.checked()?;
        let p = properties.checked()?;
        let wave = |length: Real| -> EResult<Real> {
            let k = PI / positive(length, "effective length (m)")?;
            Ok(k * k)
        };
        let sideways = e * p.gross.principal[1] * wave(self.weak_length)?;
        let twist = g * p.torsion + e * p.warping * wave(self.torsion_length)?;
        let side = if self.positive_side_compressed {
            -1.0
        } else {
            1.0
        };
        let shift = finite(self.height_factor, "height factor")?
            * finite(self.load_height, "load height (m)")?
            - finite(self.monosymmetry_factor, "monosymmetry factor")? * side * p.monosymmetry[0]
                / 2.0;
        let root = math::sqrt(shift * shift + twist / sideways);
        // Written so that a large positive shift does not cancel.
        let arm = if shift > 0.0 {
            twist / sideways / (root + shift)
        } else {
            root - shift
        };
        Ok(positive(self.moment_factor, "moment factor")? * sideways * arm)
    }
}
