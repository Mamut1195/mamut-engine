//! Linearized equations of one bar. Partial pivoting; the unknowns are already scaled.
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

#[derive(Clone)]
pub(super) struct Equations {
    n: usize,
    /// By rows.
    matrix: Vec<Real>,
    pub residual: Vec<Real>,
    order: Vec<usize>,
}

pub(super) fn unbalanced() -> EngineError {
    EngineError::new(
        "ENG-E-0007",
        "Nonlinear spatial bar: its sections do not balance the actions of the bar.",
    )
}

impl Equations {
    pub fn new(n: usize) -> Self {
        Self {
            n,
            matrix: vec![0.0; n * n],
            residual: vec![0.0; n],
            order: (0..n).collect(),
        }
    }

    pub fn at(&mut self, row: usize, column: usize) -> &mut Real {
        &mut self.matrix[row * self.n + column]
    }

    pub fn norm(&self) -> Real {
        math::sqrt(self.residual.iter().map(|v| v * v).sum())
    }

    pub fn factorize(&mut self) -> EResult<()> {
        let n = self.n;
        for k in 0..n {
            let mut pivot = k;
            for row in k + 1..n {
                if self.matrix[row * n + k].abs() > self.matrix[pivot * n + k].abs() {
                    pivot = row;
                }
            }
            if pivot != k {
                let (above, below) = self.matrix.split_at_mut(pivot * n);
                above[k * n..(k + 1) * n].swap_with_slice(&mut below[..n]);
                self.order.swap(k, pivot);
            }
            let (above, below) = self.matrix.split_at_mut((k + 1) * n);
            let upper = &above[k * n..];
            if !upper[k].is_finite() || upper[k].abs() < 1e-14 {
                return Err(unbalanced());
            }
            for row in below.chunks_exact_mut(n) {
                // Most of the matrix is zero: only its blocks and the actions are not.
                if row[k] != 0.0 {
                    let factor = row[k] / upper[k];
                    row[k] = factor;
                    for (value, u) in row[k + 1..].iter_mut().zip(&upper[k + 1..]) {
                        *value -= factor * u;
                    }
                }
            }
        }
        Ok(())
    }

    /// After [`Self::factorize`].
    pub fn solve(&self, right: &[Real]) -> Vec<Real> {
        let n = self.n;
        let mut x: Vec<Real> = self.order.iter().map(|&i| right[i]).collect();
        for i in 0..n {
            let row = &self.matrix[i * n..(i + 1) * n];
            let known: Real = row[..i].iter().zip(&x).map(|(a, x)| a * x).sum();
            x[i] -= known;
        }
        for i in (0..n).rev() {
            let row = &self.matrix[i * n..(i + 1) * n];
            let known: Real = row[i + 1..]
                .iter()
                .zip(&x[i + 1..])
                .map(|(a, x)| a * x)
                .sum();
            x[i] = (x[i] - known) / row[i];
        }
        x
    }
}
