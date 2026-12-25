//! Six-component stresses and strains, and the few matrix operations they need.
//!
//! Order `[xx, yy, zz, xy, yz, zx]`; tension is positive and shear strains are the
//! engineering ones (twice the tensor component).
use engine_core::Real;

/// Stress in Pa, or strain with engineering shear: `[xx, yy, zz, xy, yz, zx]`.
pub type Voigt = [Real; 6];
/// Derivative of a stress with respect to a strain, Pa; rows are stresses.
pub type Tangent = [[Real; 6]; 6];

/// Tensor indices of each component.
const PAIRS: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (0, 1), (1, 2), (2, 0)];

pub(crate) fn dot(a: &Voigt, b: &Voigt) -> Real {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

pub(crate) fn times(m: &Tangent, v: &Voigt) -> Voigt {
    std::array::from_fn(|i| dot(&m[i], v))
}

/// `aᵀ`, for the column operations of a nonsymmetric tangent.
pub(crate) fn transposed(a: &Tangent) -> Tangent {
    std::array::from_fn(|i| std::array::from_fn(|j| a[j][i]))
}

fn product(a: &Tangent, b: &Tangent) -> Tangent {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..6).map(|k| a[i][k] * b[k][j]).sum()))
}

/// Matrix `R` with `strain in the axes = R · global strain`. Its transpose takes a stress
/// from the axes to global directions. Rows of `axes` are orthonormal global directions.
pub(crate) fn strain_rotation(axes: &[[Real; 3]; 3]) -> Tangent {
    std::array::from_fn(|row| {
        let (i, j) = PAIRS[row];
        let twice = if i == j { 1.0 } else { 2.0 };
        std::array::from_fn(|col| {
            let (k, l) = PAIRS[col];
            let (a, b) = (axes[i], axes[j]);
            if k == l {
                twice * a[k] * b[k]
            } else {
                twice * 0.5 * (a[k] * b[l] + a[l] * b[k])
            }
        })
    })
}

/// `Rᵀ D R`: a tangent given in the axes of [`strain_rotation`], in global directions.
pub(crate) fn to_global(rotation: &Tangent, d: &Tangent) -> Tangent {
    product(&transposed(rotation), &product(d, rotation))
}

/// Inverse of a symmetric matrix, or None if it is not positive definite.
pub(crate) fn inverse(m: &Tangent) -> Option<Tangent> {
    let mut a = *m;
    let mut inv: Tangent = std::array::from_fn(|i| std::array::from_fn(|j| f64::from(i == j)));
    for k in 0..6 {
        let pivot = a[k][k];
        // The pivots of a positive definite matrix are positive without interchanges.
        if pivot.is_nan() || pivot <= 1e-13 * m[k][k].abs() {
            return None;
        }
        for j in 0..6 {
            a[k][j] /= pivot;
            inv[k][j] /= pivot;
        }
        for i in (0..6).filter(|&i| i != k) {
            let factor = a[i][k];
            for j in 0..6 {
                a[i][j] -= factor * a[k][j];
                inv[i][j] -= factor * inv[k][j];
            }
        }
    }
    Some(std::array::from_fn(|i| {
        std::array::from_fn(|j| 0.5 * (inv[i][j] + inv[j][i]))
    }))
}
