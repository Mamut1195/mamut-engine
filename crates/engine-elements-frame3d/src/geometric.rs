//! N∫(v′²+w′²)dx, second variation of transverse elongation.
use crate::{finite, loads::Loads, stiffness::block, Matrix, PLANES};
use engine_core::{EResult, Real};
use engine_elements_frame::span::LocalLoad;

pub(crate) fn local_matrix(l: Real, n: Real, phi: [Real; 2]) -> EResult<Matrix> {
    let mut m = [[0.0; 12]; 12];
    for ((ids, sign), phi) in PLANES.into_iter().zip(phi) {
        // Slopes of the deflections with shear ratio Φ; Hermite when Φ = 0.
        let n = n / (1.0 + phi) / (1.0 + phi);
        let a = finite((n / l) / 30.0, "N/(30L)")?;
        let b = finite(n / 30.0, "N/30")?;
        let c = finite(b * l, "NL/30")?;
        let side = 36.0 + 60.0 * phi + 30.0 * phi * phi;
        let near = 4.0 + 5.0 * phi + 2.5 * phi * phi;
        let far = 1.0 + 5.0 * phi + 2.5 * phi * phi;
        let bending = [
            [side * a, 3.0 * b, -side * a, 3.0 * b],
            [3.0 * b, near * c, -3.0 * b, -far * c],
            [-side * a, -3.0 * b, side * a, -3.0 * b],
            [3.0 * b, -far * c, -3.0 * b, near * c],
        ];
        block(&mut m, ids, sign, bending)?;
    }
    Ok(m)
}

/// Adds the part of N(x) that the span loads make vary; `local_matrix` has N(0).
pub(crate) fn add_varying(m: &mut Matrix, loads: &Loads, l: Real, phi: [Real; 2]) -> EResult<()> {
    let along = LocalLoad::along(loads.uniform[0]);
    for ((ids, sign), phi) in PLANES.into_iter().zip(phi) {
        let signs = [1.0, sign, 1.0, sign];
        for load in std::iter::once(&along).chain(&loads.others) {
            let bending = load.axial_stiffness(l, phi)?;
            for (i, &r) in ids.iter().enumerate() {
                for (j, &s) in ids.iter().enumerate() {
                    let value = signs[i] * signs[j] * bending[i][j];
                    m[r][s] = finite(m[r][s] + value, "Kg of span loads")?;
                }
            }
        }
    }
    Ok(())
}
