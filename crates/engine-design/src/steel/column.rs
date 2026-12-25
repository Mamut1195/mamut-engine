//! Elastic buckling of a compressed bar by bending, twisting, or both at once.
use super::properties::{Elasticity, Properties};
use crate::positive;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Effective lengths of a bar, m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lengths {
    /// For bending about the strong axis.
    pub strong: Real,
    /// For bending about the weak axis.
    pub weak: Real,
    /// For twisting.
    pub torsion: Real,
}

/// Compressions that buckle a bar, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnBuckling {
    /// Bending about the strong axis alone (Euler).
    pub strong: Real,
    /// Bending about the weak axis alone (Euler).
    pub weak: Real,
    /// Twisting alone, about the shear center.
    pub torsion: Real,
    /// The least with the three together. It is below all of them unless the shear center is
    /// at the centroid.
    pub critical: Real,
}

/// Loads that buckle a bar compressed at its centroid (Vlasov, Timoshenko).
///
/// `critical` is the lowest root of the cubic equation that joins the three modes. It is
/// exact when the three have the same shape, as with simple supports and one length. With
/// different lengths it takes the shapes as equal, which is the safe side; [`super::ThinBar`]
/// follows the real shapes.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn column_buckling(
    material: Elasticity,
    properties: &Properties,
    lengths: Lengths,
) -> EResult<ColumnBuckling> {
    let Elasticity { e, g } = material.checked()?;
    let p = properties.checked()?;
    let wave = |length: Real| -> EResult<Real> {
        let k = PI / positive(length, "effective length (m)")?;
        Ok(k * k)
    };
    let radius = p.polar_radius_squared();
    let strong = e * p.gross.principal[0] * wave(lengths.strong)?;
    let weak = e * p.gross.principal[1] * wave(lengths.weak)?;
    let torsion = (g * p.torsion + e * p.warping * wave(lengths.torsion)?) / radius;
    let [u, v] = p.principal_position(p.shear_center).map(|x| x * x / radius);
    // Determinant of the three equations, over that of the modes apart. Up to the least of
    // the three it only decreases, so the root is the only change of sign.
    let left = |load: Real| {
        let [a, b, c] = [strong, weak, torsion].map(|critical| critical - load);
        // Displacement along u goes with bending about the strong axis, and twist takes it
        // where the shear center is off along v.
        a * b * c - load * load * (v * b + u * a)
    };
    let (mut low, mut high) = (0.0, strong.min(weak).min(torsion));
    if u + v > 1e-18 {
        for _ in 0..200 {
            let middle = low + (high - low) / 2.0;
            if middle <= low || middle >= high {
                break;
            }
            if left(middle) > 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
    }
    Ok(ColumnBuckling {
        strong,
        weak,
        torsion,
        critical: high,
    })
}
