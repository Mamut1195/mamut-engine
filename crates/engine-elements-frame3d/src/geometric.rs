//! N∫(v′²+w′²)dx, second variation of transverse elongation.
use crate::{finite, stiffness::block, Matrix, PLANES};
use engine_core::{EResult, Real};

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
