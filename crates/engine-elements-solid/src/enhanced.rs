//! Internal strain modes of the four-node quadrilateral and the eight-node hexahedron.
//!
//! The displacements gain, in each direction, the bubbles 1 − ξ², 1 − η², and 1 − ζ², which
//! no neighbour sees. They let the element bend and change volume along it. In the
//! hexahedron the volume also varies as ξη, ηζ, and ζξ, which no bubble compensates: three
//! modes of pure volume do. Each mode has zero mean over the element, so a constant stress
//! does no work on it and any distorted mesh reproduces a uniform deformation (patch test).
use crate::cell::Cell;
use crate::geometry::{jacobian, Point};
use crate::voigt::Voigt;
use engine_core::math;
use engine_core::Real;

/// Strain at a point of a displacement along `axis` with this value and gradient.
pub(crate) fn strain_column(axis: usize, grad: [Real; 3], hoop: Real) -> Voigt {
    let [x, y, z] = grad;
    match axis {
        0 => [x, 0.0, hoop, y, 0.0, z],
        1 => [0.0, y, 0.0, x, z, 0.0],
        _ => [0.0, 0.0, z, 0.0, y, x],
    }
}

/// Strain modes at every point: `modes[point][mode]`. Empty if the cell needs none.
pub(crate) fn modes(cell: Cell, coords: &[[Real; 3]], points: &[Point]) -> Vec<Vec<Voigt>> {
    if !matches!(cell, Cell::Quad4 | Cell::Hex8) {
        return vec![Vec::new(); points.len()];
    }
    let dim = cell.dim();
    // The Jacobian of the center, scaled by det J0 / det J, makes the integral of each
    // gradient the same as over the natural square: zero.
    let (det0, inverse0) = jacobian(coords, &cell.shape(cell.center()).d, dim);
    // Bubbles as tall as the element: every mode is then a strain, whatever the size, and the
    // small system that finds them does not mix scales.
    let size = if dim == 3 {
        math::cbrt(det0)
    } else {
        math::sqrt(det0)
    };
    let mut modes: Vec<Vec<Voigt>> = points
        .iter()
        .map(|p| {
            let mut row = Vec::with_capacity(dim * dim);
            for axis in 0..dim {
                for (k, &x) in p.natural.iter().enumerate().take(dim) {
                    let slope = -2.0 * size * x * det0 / p.det;
                    let grad = std::array::from_fn(|i| inverse0[i][k] * slope);
                    row.push(strain_column(
                        axis,
                        grad,
                        size * (1.0 - x * x) * p.inverse_radius,
                    ));
                }
            }
            if dim == 3 {
                let [x, y, z] = p.natural;
                for twist in [x * y, y * z, z * x] {
                    let v = twist * det0 / p.det;
                    row.push([v, v, v, 0.0, 0.0, 0.0]);
                }
            }
            row
        })
        .collect();
    // In a body of revolution the radius weighs the integral, and the hoop strain of a
    // bubble has a mean of its own: remove both.
    let volume: Real = points.iter().map(|p| p.volume).sum();
    for m in 0..modes[0].len() {
        for c in 0..6 {
            let mean = modes
                .iter()
                .zip(points)
                .map(|(row, p)| row[m][c] * p.volume)
                .sum::<Real>()
                / volume;
            for row in &mut modes {
                row[m][c] -= mean;
            }
        }
    }
    modes
}
