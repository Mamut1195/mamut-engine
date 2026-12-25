//! Vectors and symmetric matrices of space.
use crate::finite;
use engine_core::math;
use engine_core::{EResult, Real};

pub(crate) type Vector = [Real; 3];
pub(crate) type Matrix = [[Real; 3]; 3];

pub(crate) fn dot(a: &[Real], b: &[Real]) -> Real {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
pub(crate) fn add(a: Vector, b: Vector) -> Vector {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn sub(a: Vector, b: Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn scale(a: Vector, factor: Real) -> Vector {
    a.map(|v| v * factor)
}
pub(crate) fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(crate) fn norm(a: Vector) -> Real {
    math::hypot(math::hypot(a[0], a[1]), a[2])
}
/// Greatest magnitude of a component.
pub(crate) fn greatest(values: &[Real]) -> Real {
    values.iter().fold(0.0, |m, v| m.max(v.abs()))
}
pub(crate) fn finite_vector(a: Vector, name: &str) -> EResult<Vector> {
    for v in a {
        finite(v, name)?;
    }
    Ok(a)
}
/// `Σ cᵢⱼ aᵢ aⱼᵀ` for orthonormal axes and symmetric coefficients.
pub(crate) fn in_axes(axes: [Vector; 3], coefficients: Matrix) -> Matrix {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..=i {
            let mut sum = 0.0;
            for a in 0..3 {
                for b in 0..3 {
                    sum += coefficients[a][b] * axes[a][i] * axes[b][j];
                }
            }
            out[i][j] = sum;
            out[j][i] = sum;
        }
    }
    out
}
pub(crate) fn apply(m: &Matrix, v: Vector) -> Vector {
    [dot(&m[0], &v), dot(&m[1], &v), dot(&m[2], &v)]
}
