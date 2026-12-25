//! Linear systems with a nonsymmetric matrix, through a symmetric one already factorized.
//!
//! `engine-linalg` factorizes sparse matrices only if they are symmetric, and the plastic
//! tangent is not when the flow is not associated. GMRES needs only products with the
//! tangent; with the elastic stiffness as preconditioner the number of products does not grow
//! with the mesh, and one factorization serves the whole analysis.
use engine_core::math;
use engine_core::{EResult, Real};

/// Directions kept before starting again from the current solution.
const RESTART: usize = 60;
const MAX_PRODUCTS: usize = 600;

pub(crate) fn norm(v: &[Real]) -> Real {
    math::sqrt(v.iter().map(|x| x * x).sum())
}

/// Solves `A x = b` until the residual falls to `tolerance · |b|`, or returns the best
/// solution found. `apply` is the product with A and `precondition` an approximate inverse.
pub(crate) fn solve(
    b: &[Real],
    tolerance: Real,
    apply: &mut dyn FnMut(&[Real]) -> Vec<Real>,
    precondition: &mut dyn FnMut(&[Real]) -> EResult<Vec<Real>>,
) -> EResult<Vec<Real>> {
    let target = tolerance * norm(b);
    let mut x = vec![0.0; b.len()];
    let mut residual = b.to_vec();
    let mut products = 0;
    loop {
        let beta = norm(&residual);
        if beta <= target || products >= MAX_PRODUCTS {
            return Ok(x);
        }
        let mut basis = vec![residual.iter().map(|r| r / beta).collect::<Vec<Real>>()];
        let mut images: Vec<Vec<Real>> = Vec::new();
        // Hessenberg columns reduced by rotations, and the rotated right-hand side.
        let mut columns: Vec<Vec<Real>> = Vec::new();
        let mut rotations: Vec<(Real, Real)> = Vec::new();
        let mut g = vec![beta];
        while images.len() < RESTART && products < MAX_PRODUCTS {
            let k = images.len();
            let z = precondition(&basis[k])?;
            let mut w = apply(&z);
            products += 1;
            images.push(z);
            let mut h = vec![0.0; k + 1];
            // Twice, so that the basis stays orthogonal to rounding.
            for _ in 0..2 {
                for (h, v) in h.iter_mut().zip(&basis) {
                    let c: Real = w.iter().zip(v).map(|(w, v)| w * v).sum();
                    *h += c;
                    w.iter_mut().zip(v).for_each(|(w, v)| *w -= c * v);
                }
            }
            let next = norm(&w);
            for (i, &(c, s)) in rotations.iter().enumerate() {
                let (a, b) = (h[i], h[i + 1]);
                h[i] = c * a + s * b;
                h[i + 1] = c * b - s * a;
            }
            let radius = math::hypot(h[k], next);
            if radius <= 1e-300 {
                images.pop();
                break;
            }
            let (c, s) = (h[k] / radius, next / radius);
            h[k] = radius;
            rotations.push((c, s));
            columns.push(h);
            let last = g[k];
            g[k] = c * last;
            g.push(-s * last);
            if (s * last).abs() <= target || next <= 1e-14 * radius {
                break;
            }
            basis.push(w.iter().map(|w| w / next).collect());
        }
        let k = images.len();
        if k == 0 {
            return Ok(x);
        }
        let mut y = vec![0.0; k];
        for i in (0..k).rev() {
            let known: Real = (i + 1..k).map(|j| columns[j][i] * y[j]).sum();
            y[i] = (g[i] - known) / columns[i][i];
        }
        for (z, y) in images.iter().zip(&y) {
            x.iter_mut().zip(z).for_each(|(x, z)| *x += y * z);
        }
        let product = apply(&x);
        products += 1;
        let before = beta;
        residual = b.iter().zip(&product).map(|(b, p)| b - p).collect();
        // Rounding, or a singular matrix: more directions bring nothing.
        if norm(&residual) > 0.999 * before {
            return Ok(x);
        }
    }
}
