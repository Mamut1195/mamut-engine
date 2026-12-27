//! Elastic condensation of unknowns inside a member that no node has.
//!
//! Shared by the elements of `frame2d` and `frame3d`, as [`crate::span`].
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_linalg::DMat;

/// What some inner unknowns take out of an element at rest. With `P` the directions of the
/// unknowns in the vectors of the element, and `k` what holds them besides it:
pub struct Condensed {
    /// `PᵀK`, one row per unknown.
    pub coupling: Vec<Vec<Real>>,
    /// Lower Cholesky factor of `PᵀKP + k`.
    factor: Vec<Vec<Real>>,
}

impl Condensed {
    /// `own(coupling, i, j)`, for j ≤ i, is `PᵀKP + k`. `loose` is the message of the
    /// ENG-E-0010 when it does not hold the unknowns; ENG-E-0008 for nonfinite values.
    pub fn new(
        coupling: Vec<Vec<Real>>,
        own: impl Fn(&[Vec<Real>], usize, usize) -> Real,
        loose: &str,
    ) -> EResult<Self> {
        let mut factor: Vec<Vec<Real>> = Vec::with_capacity(coupling.len());
        for i in 0..coupling.len() {
            let mut row = Vec::with_capacity(i + 1);
            for j in 0..=i {
                let value = own(&coupling, i, j);
                let known: Real = match factor.get(j) {
                    Some(done) => row.iter().zip(done).map(|(a, b): (&Real, _)| a * b).sum(),
                    None => row.iter().map(|a| a * a).sum(),
                };
                let rest = finite(value - known, "Stiffness of the ends")?;
                row.push(match factor.get(j) {
                    Some(done) => rest / done[j],
                    None if rest > 0.0 => math::sqrt(rest),
                    None => return Err(invalid(loose)),
                });
            }
            factor.push(row);
        }
        Ok(Self { coupling, factor })
    }

    /// `L⁻¹ b`.
    fn forward(&self, b: &[Real]) -> Vec<Real> {
        let mut y: Vec<Real> = Vec::with_capacity(b.len());
        for (row, value) in self.factor.iter().zip(b) {
            let known: Real = row.iter().zip(&y).map(|(l, y)| l * y).sum();
            y.push((value - known) / row[y.len()]);
        }
        y
    }

    /// Values of the unknowns that balance some forces on them.
    pub fn slips(&self, forces: &[Real]) -> Vec<Real> {
        let mut s = self.forward(forces);
        for i in (0..s.len()).rev() {
            let known: Real = (i + 1..s.len()).map(|j| self.factor[j][i] * s[j]).sum();
            s[i] = (s[i] - known) / self.factor[i][i];
        }
        s
    }

    /// `PᵀK u`.
    pub fn forces(&self, u: &[Real]) -> Vec<Real> {
        let rows = self.coupling.iter();
        rows.map(|row| row.iter().zip(u).map(|(k, u)| k * u).sum())
            .collect()
    }

    /// `PᵀK` on the unit displacement `j`.
    pub fn column(&self, j: usize) -> Vec<Real> {
        self.coupling.iter().map(|row| row[j]).collect()
    }

    /// `K − WᵀW` with `W = L⁻¹ PᵀK`, for the first `n` entries of the element.
    pub fn stiffness(&self, k: &DMat, n: usize) -> EResult<DMat> {
        let w: Vec<Vec<Real>> = (0..n).map(|j| self.forward(&self.column(j))).collect();
        symmetric(n, |i, j| {
            let taken: Real = w[i].iter().zip(&w[j]).map(|(a, b)| a * b).sum();
            k.values()[k.cols() * i + j] - taken
        })
    }
}

/// `Tᵀ M T`, exactly symmetric, from the columns of `T`.
pub fn projected(m: &DMat, columns: &[Vec<Real>]) -> EResult<DMat> {
    let times: Vec<Vec<Real>> = columns
        .iter()
        .map(|t| {
            let rows = m.values().chunks_exact(m.cols());
            rows.map(|row| row.iter().zip(t).map(|(a, b)| a * b).sum())
                .collect()
        })
        .collect();
    symmetric(columns.len(), |i, j| {
        columns[i].iter().zip(&times[j]).map(|(a, b)| a * b).sum()
    })
}

fn symmetric(n: usize, value: impl Fn(usize, usize) -> Real) -> EResult<DMat> {
    let mut out = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let v = finite(value(i, j), "Matrix with elastic ends")?;
            out[n * i + j] = v;
            out[n * j + i] = v;
        }
    }
    DMat::new(n, n, out)
}
