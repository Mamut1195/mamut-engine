//! Lowest load factor of `K − λ S`, both symmetric and banded.
//!
//! `S` may have either sign, as with moments, so the search counts how many factors lie below
//! a trial one (the negative pivots of `K − λ S`) and cannot miss the lowest.
use crate::invalid;
use engine_core::math;
use engine_core::{EResult, Real};

/// Stiffness and load matrices; only the lower half of the band is stored.
#[derive(Clone, Debug)]
pub(super) struct Pencil {
    order: usize,
    /// Columns before the diagonal.
    band: usize,
    stiffness: Vec<Real>,
    load: Vec<Real>,
}

/// Triangular factors of a trial matrix.
struct Factor {
    values: Vec<Real>,
    negative: usize,
    /// Smallest pivot over the diagonal of the stiffness.
    weakest: Real,
}

impl Pencil {
    pub fn new(order: usize, band: usize) -> Self {
        let band = band.min(order.saturating_sub(1));
        Self {
            order,
            band,
            stiffness: vec![0.0; order * (band + 1)],
            load: vec![0.0; order * (band + 1)],
        }
    }

    fn at(&self, i: usize, j: usize) -> usize {
        i * (self.band + 1) + self.band + j - i
    }

    /// Adds an entry; the caller visits both halves, and the upper one is dropped.
    pub fn add_stiffness(&mut self, i: usize, j: usize, value: Real) {
        if j <= i {
            let at = self.at(i, j);
            self.stiffness[at] += value;
        }
    }

    /// As [`Self::add_stiffness`], for the matrix that the load factor multiplies.
    pub fn add_load(&mut self, i: usize, j: usize, value: Real) {
        if j <= i {
            let at = self.at(i, j);
            self.load[at] += value;
        }
    }

    fn factor(&self, trial: Real) -> Factor {
        let mut a: Vec<_> = self
            .stiffness
            .iter()
            .zip(&self.load)
            .map(|(k, s)| k - trial * s)
            .collect();
        let (mut negative, mut weakest) = (0, Real::INFINITY);
        for i in 0..self.order {
            let first = i.saturating_sub(self.band);
            // Row of L D first, then of L.
            for j in first..i {
                let mut value = a[self.at(i, j)];
                for k in first.max(j.saturating_sub(self.band))..j {
                    value -= a[self.at(i, k)] * a[self.at(j, k)];
                }
                let at = self.at(i, j);
                a[at] = value;
            }
            let diagonal = self.at(i, i);
            let mut pivot = a[diagonal];
            for j in first..i {
                let (at, d) = (self.at(i, j), a[self.at(j, j)]);
                let scaled = a[at] / d;
                pivot -= scaled * a[at];
                a[at] = scaled;
            }
            let size = self.stiffness[diagonal].abs().max(Real::MIN_POSITIVE);
            if pivot == 0.0 {
                pivot = Real::EPSILON * size;
            }
            a[diagonal] = pivot;
            weakest = weakest.min(pivot / size);
            negative += usize::from(pivot < 0.0);
        }
        Factor {
            values: a,
            negative,
            weakest,
        }
    }

    fn solve(&self, factor: &Factor, x: &mut [Real]) {
        let a = &factor.values;
        for i in 0..self.order {
            for j in i.saturating_sub(self.band)..i {
                x[i] -= a[self.at(i, j)] * x[j];
            }
        }
        for i in 0..self.order {
            x[i] /= a[self.at(i, i)];
        }
        for i in (0..self.order).rev() {
            for j in i.saturating_sub(self.band)..i {
                x[j] -= a[self.at(i, j)] * x[i];
            }
        }
    }

    /// Solution of `K x = right`.
    pub fn solve_stiffness(&self, mut right: Vec<Real>) -> Vec<Real> {
        self.solve(&self.factor(0.0), &mut right);
        right
    }

    fn loaded(&self, x: &[Real]) -> Vec<Real> {
        let mut out = vec![0.0; self.order];
        for i in 0..self.order {
            for j in i.saturating_sub(self.band)..=i {
                let value = self.load[self.at(i, j)];
                out[i] += value * x[j];
                if j < i {
                    out[j] += value * x[i];
                }
            }
        }
        out
    }

    /// A factor that cannot be below the lowest: that of the best pair of unknowns with the
    /// rest held. `None` when the load destabilizes nothing.
    fn upper_bound(&self) -> Option<Real> {
        let (mut best, mut size): (Real, Real) = (0.0, 0.0);
        for i in 0..self.order {
            let (kii, sii) = (self.stiffness[self.at(i, i)], self.load[self.at(i, i)]);
            best = best.max(sii / kii);
            size = size.max((sii / kii).abs());
            for j in i.saturating_sub(self.band)..i {
                let (kjj, sjj) = (self.stiffness[self.at(j, j)], self.load[self.at(j, j)]);
                let (kij, sij) = (self.stiffness[self.at(i, j)], self.load[self.at(i, j)]);
                size = size.max(sij.abs() / math::sqrt(kii * kjj));
                let a = kii * kjj - kij * kij;
                let b = sii * kjj + sjj * kii - 2.0 * sij * kij;
                let c = sii * sjj - sij * sij;
                if a > 1e-12 * kii * kjj {
                    let root = math::sqrt((b * b - 4.0 * a * c).max(0.0));
                    best = best.max((b + root) / (2.0 * a));
                }
            }
        }
        (best > 1e-9 * size).then(|| 1.0 / best)
    }

    /// Lowest positive factor and its shape. `None` when no positive factor buckles.
    ///
    /// # Errors
    /// `ENG-E-0010` with `loose` when the stiffness alone does not hold every unknown.
    pub fn lowest(&self, loose: &str) -> EResult<Option<(Real, Vec<Real>)>> {
        // A sum catches any value that is not finite.
        let sum: Real = self
            .stiffness
            .iter()
            .chain(&self.load)
            .map(|v| v.abs())
            .sum();
        crate::finite(sum, "stiffness of the buckling problem")?;
        let start = self.factor(0.0);
        if self.order == 0 || start.negative > 0 || start.weakest < 1e-13 {
            return Err(invalid(loose));
        }
        let Some(mut high) = self.upper_bound() else {
            return Ok(None);
        };
        high *= 1.0 + 1e-9;
        let mut low = high / 2.0;
        while self.factor(low).negative > 0 {
            high = low;
            low /= 2.0;
        }
        while high - low > 1e-4 * high {
            let middle = low + (high - low) / 2.0;
            if self.factor(middle).negative > 0 {
                high = middle;
            } else {
                low = middle;
            }
        }
        // Inverse iteration from just below, where the lowest factor dominates.
        let near = self.factor(low);
        let mut x: Vec<_> = (0..self.order)
            .map(|i| 1.0 + 0.37 * ((i * 7 + 3) % 11) as Real)
            .collect();
        let mut found = high;
        for _ in 0..40 {
            let before = self.loaded(&x);
            x.copy_from_slice(&before);
            self.solve(&near, &mut x);
            let after = self.loaded(&x);
            let pair = |a: &[Real], b: &[Real]| a.iter().zip(b).map(|(a, b)| a * b).sum::<Real>();
            let next = low + pair(&x, &before) / pair(&x, &after);
            let largest = x.iter().fold(0.0, |m: Real, v| m.max(v.abs()));
            for value in &mut x {
                *value /= largest;
            }
            let done = (next - found).abs() <= 1e-13 * next.abs();
            found = next;
            if done {
                break;
            }
        }
        Ok(Some((found.clamp(low, high), x)))
    }
}
