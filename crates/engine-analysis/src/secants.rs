//! Corrections that learn from the last iterations.

use crate::dynamics::modes::dot;
use engine_core::Real;

/// Earlier iterations that improve a correction.
const DEPTH: usize = 4;

/// Changes in the last iterations of a step.
///
/// The tangent is symmetric, so it leaves out part of the change of a hinge with the axial force,
/// and alone it only nears the answer by a constant factor. What the unbalanced force did in the
/// last iterations tells the rest: Anderson's mixing, with the least squares in work.
#[derive(Default)]
pub(crate) struct Secants {
    /// Correction by the tangent, unbalanced force, and displacement that followed.
    last: Option<Change>,
    /// Differences between iterations of the first two, and the displacement between them.
    changes: Vec<Change>,
}

struct Change {
    correction: Vec<Real>,
    left: Vec<Real>,
    moved: Vec<Real>,
}

impl Secants {
    /// Correction that takes the last iterations into account.
    pub fn improve(&mut self, plain: &[Real], left: &[Real]) -> Vec<Real> {
        if let Some(last) = self.last.take() {
            let less = |a: &[Real], b: &[Real]| a.iter().zip(b).map(|(a, b)| a - b).collect();
            if self.changes.len() == DEPTH {
                self.changes.remove(0);
            }
            self.changes.push(Change {
                correction: less(plain, &last.correction),
                left: less(left, &last.left),
                moved: last.moved,
            });
        }
        self.last = Some(Change {
            correction: plain.to_vec(),
            left: left.to_vec(),
            moved: Vec::new(),
        });
        let mut out = plain.to_vec();
        for (part, change) in self.parts(plain, left).into_iter().zip(&self.changes) {
            let terms = change.correction.iter().zip(&change.moved);
            for (value, (a, b)) in out.iter_mut().zip(terms) {
                *value -= part * (a + b);
            }
        }
        out
    }

    /// Part of each change to take away; none if they do not tell.
    fn parts(&self, plain: &[Real], left: &[Real]) -> Vec<Real> {
        let n = self.changes.len();
        let work = |a: &Change, correction: &[Real], left: &[Real]| {
            0.5 * (dot(&a.correction, left) + dot(correction, &a.left))
        };
        let row = |a: &Change| {
            let others = self.changes.iter().map(|b| work(a, &b.correction, &b.left));
            others.chain([work(a, plain, left)]).collect::<Vec<_>>()
        };
        let mut rows: Vec<_> = self.changes.iter().map(row).collect();
        for k in 0..n {
            // Two changes along one line say the same.
            rows[k][k] *= 1.0 + 1e-10;
            let (above, below) = rows.split_at_mut(k + 1);
            let upper = &above[k];
            // Work that is not positive, or not a number, does not measure anything.
            if upper[k].partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                return Vec::new();
            }
            for row in below {
                let factor = row[k] / upper[k];
                for (value, u) in row[k..].iter_mut().zip(&upper[k..]) {
                    *value -= factor * u;
                }
            }
        }
        let mut parts = vec![0.0; n];
        for i in (0..n).rev() {
            let known: Real = (i + 1..n).map(|j| rows[i][j] * parts[j]).sum();
            parts[i] = (rows[i][n] - known) / rows[i][i];
        }
        if parts.iter().all(|p| p.abs() <= 10.0) {
            parts
        } else {
            Vec::new()
        }
    }

    /// Displacement that followed the last correction.
    pub fn moved(&mut self, displacement: Vec<Real>) {
        if let Some(last) = &mut self.last {
            last.moved = displacement;
        }
    }
}
