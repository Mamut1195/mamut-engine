//! Principal stresses, and isotropic plastic laws written with them.
//!
//! The stress of an isotropic law keeps the principal axes of the elastic trial stress, so the
//! law only needs three numbers in and three out. Turning those axes gives the rest of the
//! tangent: in the plane of axes i and j the shear modulus is reduced by the ratio of the
//! difference of principal stresses after and before the return.
use crate::voigt::{strain_rotation, times, to_global, transposed, Tangent, Voigt};
use engine_core::math;
use engine_core::Real;

/// Principal stresses from the largest to the smallest, and their unit axes by rows.
pub(crate) struct Principal {
    pub values: [Real; 3],
    axes: [[Real; 3]; 3],
}

/// Principal stresses from the largest to the smallest, tension positive.
pub fn principal_stresses(stress: &Voigt) -> [Real; 3] {
    Principal::of(stress).values
}

/// What a law gives in principal axes.
pub(crate) struct PrincipalResponse {
    pub stress: [Real; 3],
    /// Derivative with respect to the principal strains.
    pub tangent: [[Real; 3]; 3],
}

impl Principal {
    /// Jacobi rotations; a direction that is already principal is kept exactly.
    pub fn of(stress: &Voigt) -> Self {
        let [xx, yy, zz, xy, yz, zx] = *stress;
        let mut a = [[xx, xy, zx], [xy, yy, yz], [zx, yz, zz]];
        let mut v: [[Real; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for _ in 0..30 {
            let off = a[0][1].abs() + a[1][2].abs() + a[0][2].abs();
            let size = a[0][0].abs() + a[1][1].abs() + a[2][2].abs();
            if off <= 1e-17 * size || off == 0.0 {
                break;
            }
            for (p, q) in [(0, 1), (1, 2), (0, 2)] {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let sign = if theta < 0.0 { -1.0 } else { 1.0 };
                let t = sign / (theta.abs() + math::hypot(theta, 1.0));
                let c = 1.0 / math::hypot(t, 1.0);
                let s = t * c;
                for row in &mut a {
                    (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
                }
                for k in 0..3 {
                    (a[p][k], a[q][k]) = (c * a[p][k] - s * a[q][k], s * a[p][k] + c * a[q][k]);
                    (v[p][k], v[q][k]) = (c * v[p][k] - s * v[q][k], s * v[p][k] + c * v[q][k]);
                }
                a[p][q] = 0.0;
                a[q][p] = 0.0;
            }
        }
        let mut order = [0, 1, 2];
        order.sort_by(|&i, &j| a[j][j].total_cmp(&a[i][i]));
        Self {
            values: order.map(|i| a[i][i]),
            axes: order.map(|i| v[i]),
        }
    }

    /// Stress and tangent in global directions of a law that returned this trial stress.
    pub fn to_global(&self, response: &PrincipalResponse, shear: Real) -> (Voigt, Tangent) {
        let rotation = strain_rotation(&self.axes);
        let [a, b, c] = response.stress;
        let stress = times(&transposed(&rotation), &[a, b, c, 0.0, 0.0, 0.0]);
        let m = &response.tangent;
        let mut local = [[0.0; 6]; 6];
        for i in 0..3 {
            local[i][..3].copy_from_slice(&m[i]);
            let j = (i + 1) % 3;
            let before = self.values[i] - self.values[j];
            let size = self.values.iter().fold(0.0, |m: Real, v| m.max(v.abs()));
            local[3 + i][3 + i] = if before.abs() > 1e-8 * size {
                shear * (response.stress[i] - response.stress[j]) / before
            } else {
                // Equal stresses: the limit of the ratio is a derivative.
                0.25 * (m[i][i] - m[i][j] + m[j][j] - m[j][i])
            };
        }
        (stress, to_global(&rotation, &local))
    }
}
