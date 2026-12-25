//! Linearized equations of one bar, already scaled.
//!
//! In first order each section only meets the others through the actions of the bar, so its three
//! strains go out first, in blocks. Otherwise, and where a section has no stiffness of its own,
//! all the equations go together with partial pivoting.
use super::solve::ACTIONS;
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

type Block = [[Real; 3]; 3];
/// Actions that meet the strains of a section: N and two moments per plane.
const MET: usize = 5;
/// Least determinant of a section over the cube of its greatest stiffness.
const LEAST_BLOCK: Real = 1e-9;

#[derive(Clone)]
pub(super) struct Equations {
    n: usize,
    /// Whether each section meets the others only through the actions.
    apart: bool,
    /// Inverses of the sections, and the equations of the rest without them.
    blocks: Option<(Vec<Block>, Box<Equations>)>,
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
    pub fn new(n: usize, apart: bool) -> Self {
        Self {
            n,
            apart,
            blocks: None,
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
        if self.apart {
            if let Some(inverses) = self.inverses() {
                let mut rest = self.without_sections(&inverses);
                rest.factorize()?;
                self.blocks = Some((inverses, Box::new(rest)));
                return Ok(());
            }
        }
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
        if let Some((inverses, rest)) = &self.blocks {
            return self.solve_apart(inverses, rest, right);
        }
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

    fn value(&self, row: usize, column: usize) -> Real {
        self.matrix[row * self.n + column]
    }

    /// Inverse of the stiffness of each section; `None` if one has almost none.
    fn inverses(&self) -> Option<Vec<Block>> {
        let sections = (0..ACTIONS / 3).map(|section| {
            let e = 3 * section;
            let b: Block =
                std::array::from_fn(|i| std::array::from_fn(|j| self.value(e + i, e + j)));
            let minor = |i: usize, j: usize| {
                let (r, s) = ((i + 1) % 3, (i + 2) % 3);
                let (c, d) = ((j + 1) % 3, (j + 2) % 3);
                b[r][c] * b[s][d] - b[r][d] * b[s][c]
            };
            let determinant: Real = (0..3).map(|j| b[0][j] * minor(0, j)).sum();
            let most = b
                .as_flattened()
                .iter()
                .fold(0.0, |m: Real, v| m.max(v.abs()));
            (determinant.abs() > LEAST_BLOCK * most * most * most).then(|| {
                std::array::from_fn(|i| std::array::from_fn(|j| minor(j, i) / determinant))
            })
        });
        sections.collect()
    }

    /// Equations of the actions and the joints once the strains are written with them.
    fn without_sections(&self, inverses: &[Block]) -> Self {
        let m = self.n - ACTIONS;
        let mut rest = Self::new(m, false);
        for i in 0..m {
            let start = (ACTIONS + i) * self.n + ACTIONS;
            rest.matrix[i * m..(i + 1) * m].copy_from_slice(&self.matrix[start..start + m]);
        }
        for (section, inverse) in inverses.iter().enumerate() {
            let e = 3 * section;
            for column in 0..MET {
                let right = [0, 1, 2].map(|i| self.value(e + i, ACTIONS + column));
                let strain = times(inverse, right);
                for row in 0..MET {
                    let met = (0..3).map(|i| self.value(ACTIONS + row, e + i) * strain[i]);
                    rest.matrix[row * m + column] -= met.sum::<Real>();
                }
            }
        }
        rest
    }

    fn solve_apart(&self, inverses: &[Block], rest: &Self, right: &[Real]) -> Vec<Real> {
        let mut x = vec![0.0; self.n];
        let mut left = right[ACTIONS..].to_vec();
        for (section, inverse) in inverses.iter().enumerate() {
            let e = 3 * section;
            let strain = times(inverse, [right[e], right[e + 1], right[e + 2]]);
            for (row, value) in left.iter_mut().enumerate().take(MET) {
                let met = (0..3).map(|i| self.value(ACTIONS + row, e + i) * strain[i]);
                *value -= met.sum::<Real>();
            }
        }
        x[ACTIONS..].copy_from_slice(&rest.solve(&left));
        for (section, inverse) in inverses.iter().enumerate() {
            let e = 3 * section;
            let own = [0, 1, 2].map(|i| {
                let met = (0..MET).map(|a| self.value(e + i, ACTIONS + a) * x[ACTIONS + a]);
                right[e + i] - met.sum::<Real>()
            });
            x[e..e + 3].copy_from_slice(&times(inverse, own));
        }
        x
    }
}

fn times(matrix: &Block, v: [Real; 3]) -> [Real; 3] {
    matrix.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}
