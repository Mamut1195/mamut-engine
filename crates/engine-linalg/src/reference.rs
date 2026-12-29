//! Internal procedures derived from elimination, congruences, and rotations.
use crate::*;
use engine_core::math;

/// Order up to which the dense path takes over from the sparse one in a few seconds. It
/// grows with the cube: a structure of 6000 DOFs took minutes to say that it is unstable.
const DENSE_FALLBACK_ORDER: usize = 2048;
/// Growth accepted beyond that order. Only an indefinite matrix grows. The factors are those
/// of a matrix within about 1e-10 of the given one, which keeps its inertia.
const LARGE_ORDER_GROWTH: Real = 1e6;

fn accepted_growth(a: &SymMatrix) -> Real {
    if a.order() > DENSE_FALLBACK_ORDER {
        LARGE_ORDER_GROWTH
    } else {
        sparse_ldlt::MAX_GROWTH
    }
}

/// Default backend: sparse for frame-sized systems, dense for small ones.
///
/// From 96 rows it factors with a sparse LDLᵀ in minimum-degree order and
/// finds the lowest modes by block Krylov iteration with a Sturm count. Below
/// that size, or when the sparse route cannot certify its result, it uses dense
/// LDLᵀ with symmetric 1×1/2×2 pivots and Jacobi with Cholesky mass reduction:
/// O(n²) memory and O(n³) elimination work.
/// V1 is sequential: `i,j,k` products, reductions by increasing index, and
/// back substitution by decreasing row. No explicit SIMD or CPU-based
/// selection; tie-breaking and portable scope are in docs/DETERMINISM.md.
#[derive(Default, Debug)]
pub struct ReferenceBackend;

impl LinAlgBackend for ReferenceBackend {
    fn name(&self) -> &'static str {
        "reference.dense"
    }
    fn matmul(&mut self, a: &DMat, b: &DMat) -> EResult<DMat> {
        self.matmul_with_check(a, b, &mut || Ok(()))
    }
    fn matmul_with_check(
        &mut self,
        a: &DMat,
        b: &DMat,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<DMat> {
        check()?;
        size(a.cols(), b.rows())?;
        let mut c = DMat::zeros(a.rows(), b.cols())?;
        for i in 0..a.rows() {
            check()?;
            // Row-wise traversal: each c_ij still accumulates in increasing k from +0.
            let width = b.cols();
            let row = &mut c.values[i * width..(i + 1) * width];
            for k in 0..a.cols() {
                let factor = a.values()[i * a.cols() + k];
                for (out, &v) in row.iter_mut().zip(&b.values()[k * width..(k + 1) * width]) {
                    *out += factor * v;
                }
            }
        }
        finite(&c.values)?;
        Ok(c)
    }
    fn transpose(&mut self, a: &DMat) -> EResult<DMat> {
        DMat::new(
            a.cols(),
            a.rows(),
            (0..a.cols())
                .flat_map(|j| (0..a.rows()).map(move |i| a.values()[i * a.cols() + j]))
                .collect(),
        )
    }
    fn solve_dense(&mut self, a: &DMat, b: &DMat) -> EResult<DMat> {
        self.solve_dense_with_check(a, b, &mut || Ok(()))
    }
    fn solve_dense_with_check(
        &mut self,
        a: &DMat,
        b: &DMat,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<DMat> {
        check()?;
        size(a.rows(), a.cols())?;
        size(b.rows(), a.rows())?;
        let n = a.rows();
        if n == 0 {
            // No unknowns: the solution is B (empty) regardless of the number of
            // columns; avoids allocating vectors per column (panic with huge cols).
            return Ok(b.clone());
        }
        let scale = magnitude(a.values());
        let mut u: Vec<_> = a.values().iter().map(|v| v / scale).collect();
        let mut x = b.clone();
        let cols = b.cols();
        // Independent scaling per RHS: dividing by A's scale may overflow
        // even if the solution is finite (J4 ENG-LA-007, medium).
        let rhs_scales: Vec<Real> = (0..cols)
            .map(|c| magnitude_iter((0..n).map(|i| b.values()[i * cols + c])))
            .collect();
        for i in 0..n {
            for (c, &rs) in rhs_scales.iter().enumerate() {
                x.values[i * cols + c] /= rs;
            }
        }
        for k in 0..n {
            check()?;
            let pivot = (k..n)
                .max_by(|&i, &j| u[i * n + k].abs().total_cmp(&u[j * n + k].abs()))
                .ok_or_else(|| invalid("Reference solve: no pivot candidate."))?;
            if u[pivot * n + k].abs() <= cutoff(n) {
                return Err(singular("Reference dense solve", k));
            }
            for j in 0..n {
                u.swap(k * n + j, pivot * n + j);
            }
            for j in 0..b.cols() {
                x.values.swap(k * b.cols() + j, pivot * b.cols() + j);
            }
            for i in k + 1..n {
                let ratio = u[i * n + k] / u[k * n + k];
                for j in k + 1..n {
                    u[i * n + j] -= ratio * u[k * n + j];
                }
                for j in 0..b.cols() {
                    x.values[i * b.cols() + j] -= ratio * x.values[k * b.cols() + j];
                }
            }
        }
        for i in (0..n).rev() {
            check()?;
            for j in 0..b.cols() {
                for k in i + 1..n {
                    x.values[i * b.cols() + j] -= u[i * n + k] * x.values[k * b.cols() + j];
                }
                x.values[i * b.cols() + j] /= u[i * n + i];
            }
        }
        for i in 0..n {
            for (c, &rs) in rhs_scales.iter().enumerate() {
                x.values[i * cols + c] = rescale(x.values[i * cols + c], rs, scale);
            }
        }
        finite(&x.values)?;
        Ok(x)
    }
    fn factorize(&mut self, a: &SymMatrix) -> EResult<Box<dyn SymFactorization>> {
        self.factorize_with_check(a, &mut || Ok(()))
    }
    fn factorize_with_check(
        &mut self,
        a: &SymMatrix,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Box<dyn SymFactorization>> {
        self.factorize_planned(a, &mut FactorPlan::default(), check)
    }
    fn factorize_planned(
        &mut self,
        a: &SymMatrix,
        plan: &mut FactorPlan,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Box<dyn SymFactorization>> {
        if let Some(lower) = sparse_ldlt::candidate(a) {
            match sparse_ldlt::factorize(lower, plan, accepted_growth(a), check)? {
                Ok(factor) => return Ok(Box::new(factor)),
                // The dense path refines this diagnosis; beyond its limit, a zero
                // pivot is still the useful answer: it names the DOF.
                Err(Some(dof)) if a.order() > DENSE_FALLBACK_ORDER => {
                    return Err(singular("Reference sparse LDLᵀ", dof));
                }
                // A positive definite matrix neither grows nor has a null pivot.
                Err(_) if a.order() > crate::matrix::MAX_DENSE_VIEW_ORDER => {
                    return Err(EngineError::new(
                        "ENG-E-0006",
                        format!(
                            "The stiffness, of order {}, is not positive definite: the structure is unstable, or close to it.",
                            a.order()
                        ),
                    ));
                }
                Err(_) => {}
            }
        }
        Ok(Box::new(Ldlt::build_with_check(a, false, check)?))
    }
    fn symmetric_inertia(&mut self, a: &SymMatrix) -> EResult<(usize, usize, usize)> {
        self.symmetric_inertia_with_check(a, &mut || Ok(()))
    }
    fn symmetric_inertia_with_check(
        &mut self,
        a: &SymMatrix,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<(usize, usize, usize)> {
        if let Some(lower) = sparse_ldlt::candidate(a) {
            if let Some(inertia) = sparse_ldlt::factorize(
                lower,
                &mut FactorPlan::default(),
                accepted_growth(a),
                check,
            )?
            .ok()
            .and_then(|f| f.info().inertia)
            {
                return Ok(inertia);
            }
        }
        Ldlt::build_with_check(a, true, check)?
            .info
            .inertia
            .ok_or_else(|| unsupported("Reference LDLᵀ: inertia is unavailable."))
    }
    fn generalized_eigen(&mut self, k: &SymMatrix, m: &SymMatrix) -> EResult<GeneralizedEigen> {
        self.generalized_eigen_with_check(k, m, &mut || Ok(()))
    }
    fn generalized_eigen_with_check(
        &mut self,
        k: &SymMatrix,
        m: &SymMatrix,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<GeneralizedEigen> {
        check()?;
        size(k.order(), m.order())?;
        let l = cholesky_with_check(m, check)?;
        let inverse = self.solve_dense_with_check(&l, &identity(m.order())?, check)?;
        let left = self.matmul_with_check(&inverse, k.try_dense()?, check)?;
        let inverse_t = self.transpose(&inverse)?;
        let mut reduced = self.matmul_with_check(&left, &inverse_t, check)?;
        // A single half determines the symmetric congruence despite rounding.
        for i in 0..m.order() {
            for j in 0..i {
                reduced.values[j * m.order() + i] = reduced.values[i * m.order() + j];
            }
        }
        let (eigenvalues, q) = jacobi(&SymMatrix::new(reduced)?, check)?;
        let vectors = self.matmul_with_check(&inverse_t, &q, check)?;
        normalize_modes_with_check(eigenvalues, vectors, m, check)
    }
    fn sparse_lowest_modes_with_check(
        &mut self,
        k: &SymMatrix,
        m: &SymMatrix,
        count: ModeCount,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Option<LowestModes>> {
        sparse_modes::lowest_modes(k, m, count, sparse_modes::Metric::Mass, check)
    }
    fn lowest_load_factors_with_check(
        &mut self,
        k: &SymMatrix,
        b: &SymMatrix,
        count: usize,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Option<LowestModes>> {
        let metric = sparse_modes::Metric::Stiffness;
        match sparse_modes::lowest_modes(k, b, ModeCount::Exactly(count), metric, check)? {
            Some(modes) => Ok(Some(modes)),
            None => crate::modes::lowest_load_factors(self, k, b, count, check),
        }
    }
}

pub(crate) fn identity(n: usize) -> EResult<DMat> {
    let mut a = DMat::zeros(n, n)?;
    for i in 0..n {
        a.values[i * n + i] = 1.0;
    }
    Ok(a)
}
pub(crate) fn magnitude_iter(values: impl Iterator<Item = Real>) -> Real {
    let scale = values.fold(0.0_f64, |a, v| a.max(v.abs()));
    if scale == 0.0 {
        1.0
    } else {
        scale
    }
}
/// Returns `v * num / den`, avoiding avoidable intermediate overflow;
/// if the real result is unrepresentable, it remains infinite and `finite`
/// reports it as ENG-E-0008.
fn rescale(v: Real, num: Real, den: Real) -> Real {
    let exact_zero = v == 0.0 || num == 0.0;
    let good = |x: Real| x.is_finite() && (exact_zero || x.abs() >= Real::MIN_POSITIVE);
    // Three evaluation orders: each avoids a different intermediate overflow or
    // underflow; the first normal and finite one is chosen.
    let candidates = [(v * num) / den, (v / den) * num, v * (num / den)];
    for c in candidates {
        if good(c) {
            return c;
        }
    }
    if candidates[0].is_finite() {
        candidates[0]
    } else {
        candidates[1]
    }
}
pub(crate) fn magnitude(values: &[Real]) -> Real {
    let scale = values.iter().fold(0.0_f64, |a, v| a.max(v.abs()));
    if scale == 0.0 {
        1.0
    } else {
        scale
    }
}
/// Iterative symmetric diagonal balancing (Ruiz-type) `B = S A S`: starts from
/// `s_i = 1` and repeats `s_i ← s_i / √(máx_j |s_i a_ij s_j|)` (zero rows: 1) until
/// all rows of B have maximum ≈ 1 (±1 %) or 40 passes. Makes
/// diagonal and nearly diagonal matrices with very differently scaled DOFs
/// (diag(1e6, 1e-9) → identity) and the `D A D` rescaling of moderately scaled
/// coupled matrices receive the same classification. Does NOT guarantee exact invariance
/// under diagonal rescaling in coupled matrices with extreme ranges (T5, J4 r3).
fn equilibration(values: &[Real], n: usize) -> Vec<Real> {
    let mut s = vec![1.0; n];
    for _ in 0..40 {
        let mut worst: Real = 0.0;
        let rows: Vec<Real> = (0..n)
            .map(|i| {
                let m = (0..n).fold(0.0_f64, |m, j| {
                    m.max(((values[i * n + j] * s[i]) * s[j]).abs())
                });
                worst = worst.max((m - 1.0).abs());
                m
            })
            .collect();
        if worst <= 0.01 {
            break;
        }
        for (si, &m) in s.iter_mut().zip(&rows) {
            if m > 0.0 && m.is_finite() {
                *si /= math::sqrt(m);
            }
        }
    }
    s
}
/// Undoes balancing and normalizations: `x = s · (y · rs / scale)` avoiding
/// intermediate overflows and underflows (several evaluation orders are tried).
pub(crate) fn scale_back(y: Real, equil: Real, rs: Real, scale: Real) -> Real {
    let exact_zero = y == 0.0;
    let good = |x: Real| x.is_finite() && (exact_zero || x.abs() >= Real::MIN_POSITIVE);
    let candidates = [
        rescale(y * equil, rs, scale),
        rescale(y, rs, scale) * equil,
        rescale(y, equil, scale) * rs,
        rescale(y, rs, scale / equil),
    ];
    for c in candidates {
        if good(c) {
            return c;
        }
    }
    if candidates[0].is_finite() {
        candidates[0]
    } else {
        candidates[1]
    }
}
pub(crate) fn cutoff(n: usize) -> Real {
    64.0 * f64::EPSILON * (n.max(1) as Real)
}

struct Ldlt {
    n: usize,
    l: Vec<Real>,
    d: Vec<Real>,
    off: Vec<Real>,
    blocks: Vec<usize>,
    permutation: Vec<usize>,
    /// Diagonal balancing `s` (B = S A S) before factorization.
    equil: Vec<Real>,
    scale: Real,
    info: FactorInfo,
}
// The factor is returned in a Box: its header also occupies heap, even for n=0.
pub(crate) const FACTOR_HEADER_BYTES: usize = std::mem::size_of::<Ldlt>();

impl Ldlt {
    // `allow_null` is only used for inertia; never to provide a solvable factor.
    fn build_with_check(
        matrix: &SymMatrix,
        allow_null: bool,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        check()?;
        let n = matrix.order();
        let values = matrix.try_dense()?.values();
        let equil = equilibration(values, n);
        let mut a: Vec<Real> = (0..n * n)
            .map(|k| values[k] * equil[k / n] * equil[k % n])
            .collect();
        let scale = magnitude(&a);
        a.iter_mut().for_each(|v| *v /= scale);
        let mut f = Self {
            equil,
            n,
            l: identity(n)?.values,
            d: vec![0.0; n],
            off: vec![0.0; n],
            // There are at most n 1×1 pivots; avoid growth and excess capacity.
            blocks: Vec::with_capacity(n),
            permutation: (0..n).collect(),
            scale,
            info: FactorInfo {
                inertia: Some((0, 0, 0)),
                min_pivot_ratio: None,
                singular_dofs: vec![],
            },
        };
        let mut smallest = f64::INFINITY;
        let mut largest = 0.0_f64;
        let mut k = 0;
        // A pivot may consume two columns: threshold 15 ensures that no more
        // than 16 columns pass between checks.
        let mut next_check = 15;
        while k < n {
            if k >= next_check {
                check()?;
                next_check = k + 15;
            }
            let diag = (k..n)
                .max_by(|&i, &j| a[i * n + i].abs().total_cmp(&a[j * n + j].abs()))
                .ok_or_else(|| invalid("LDLᵀ: empty active block."))?;
            let mut pair = (k, k);
            let mut offmax = 0.0;
            for i in k..n {
                for (j, v) in a[i * n + k..i * n + i].iter().enumerate() {
                    if v.abs() > offmax {
                        offmax = v.abs();
                        pair = (k + j, i);
                    }
                }
            }
            if allow_null && a[diag * n + diag].abs().max(offmax) <= cutoff(n) {
                let inertia = f.info.inertia.as_mut().ok_or_else(|| {
                    EngineError::new("ENG-E-0012", "LDLᵀ: missing inertia accumulator.")
                })?;
                inertia.2 += n - k;
                smallest = 0.0;
                break;
            }
            let block = if a[diag * n + diag].abs() >= 0.5 * offmax {
                1
            } else {
                2
            };
            if block == 1 {
                f.swap(&mut a, k, diag, k);
                let d = a[k * n + k];
                if d.abs() <= cutoff(n) {
                    // The entire remaining block is numerically zero: the offending DOF
                    // has the smallest original index, independent of pivoting
                    // order (deterministic under DOF permutation).
                    let culprit = f.permutation[k..]
                        .iter()
                        .copied()
                        .min()
                        .ok_or_else(|| invalid("LDLᵀ: empty active permutation."))?;
                    return Err(singular("Reference LDLᵀ", culprit));
                }
                f.d[k] = d;
                f.count(d, &mut smallest, &mut largest)?;
                for i in k + 1..n {
                    f.l[i * n + k] = a[i * n + k] / d;
                }
            } else {
                f.swap(&mut a, k, pair.0, k);
                f.swap(&mut a, k + 1, pair.1, k);
                let (d, e, g) = (a[k * n + k], a[(k + 1) * n + k], a[(k + 1) * n + k + 1]);
                let det = d * g - e * e;
                if det.abs() <= cutoff(n) * offmax {
                    // Smallest original index of the pair, independent of pivoting order.
                    let culprit = f.permutation[k].min(f.permutation[k + 1]);
                    return Err(singular("Reference LDLᵀ block", culprit));
                }
                f.d[k] = d;
                f.d[k + 1] = g;
                f.off[k] = e;
                let half = (d + g) * 0.5;
                let radius = math::hypot((d - g) * 0.5, e);
                // Product of eigenvalues = det. Choosing the one with greatest
                // magnitude first avoids cancellation in half ± radius for the small one.
                // LDLᵀ congruence preserves the sign counts of A.
                let large = half + radius.copysign(half);
                f.count(large, &mut smallest, &mut largest)?;
                f.count(det / large, &mut smallest, &mut largest)?;
                for i in k + 2..n {
                    let (v, w) = (a[i * n + k], a[i * n + k + 1]);
                    f.l[i * n + k] = (v * g - w * e) / det;
                    f.l[i * n + k + 1] = (w * d - v * e) / det;
                }
            }
            // Only the lower triangle is updated, one contiguous row at a time.
            // The pivot columns are copied so that the inner loop has unit stride.
            let start = k + block;
            let first: Vec<Real> = (start..n).map(|j| f.l[j * n + k]).collect();
            if block == 1 {
                for (r, i) in (start..n).enumerate() {
                    let scaled = first[r] * f.d[k];
                    let row = &mut a[i * n + start..=i * n + i];
                    for (v, &lj) in row.iter_mut().zip(&first) {
                        *v -= scaled * lj;
                    }
                    finite(row)?;
                }
            } else {
                let second: Vec<Real> = (start..n).map(|j| f.l[j * n + k + 1]).collect();
                let (d0, e, d1) = (f.d[k], f.off[k], f.d[k + 1]);
                for (r, i) in (start..n).enumerate() {
                    let (li, mi) = (first[r], second[r]);
                    let row = &mut a[i * n + start..=i * n + i];
                    for ((v, &lj), &mj) in row.iter_mut().zip(&first).zip(&second) {
                        *v -= li * d0 * lj + (e * (li * mj + mi * lj) + mi * d1 * mj);
                    }
                    finite(row)?;
                }
            }
            f.blocks.push(block);
            k += block;
        }
        if n > 0 {
            f.info.min_pivot_ratio = Some(if largest == 0.0 {
                0.0
            } else {
                smallest / largest
            });
        }
        Ok(f)
    }
    /// Symmetric exchange of rows/columns `i ≤ j`, with `done` columns eliminated.
    fn swap(&mut self, a: &mut [Real], i: usize, j: usize, done: usize) {
        let n = self.n;
        if done == 0 {
            // Balancing may leave the halves one ulp apart, and nothing has been
            // updated yet: exchange both so that the lower half stays the one read.
            for col in 0..n {
                a.swap(i * n + col, j * n + col);
            }
            for row in 0..n {
                a.swap(row * n + i, row * n + j);
            }
        } else if i != j {
            // Afterwards only the lower triangle of the active block is live.
            for col in done..i {
                a.swap(i * n + col, j * n + col);
            }
            a.swap(i * n + i, j * n + j);
            for t in i + 1..j {
                a.swap(t * n + i, j * n + t);
            }
            for t in j + 1..n {
                a.swap(t * n + i, t * n + j);
            }
        }
        for col in 0..done {
            self.l.swap(i * self.n + col, j * self.n + col);
        }
        self.permutation.swap(i, j);
    }
    fn count(&mut self, value: Real, min: &mut Real, max: &mut Real) -> EResult<()> {
        finite(&[value])?;
        let inertia =
            self.info.inertia.as_mut().ok_or_else(|| {
                EngineError::new("ENG-E-0012", "LDLᵀ: missing inertia accumulator.")
            })?;
        if value > 0.0 {
            inertia.0 += 1;
        } else if value < 0.0 {
            inertia.1 += 1;
        } else {
            inertia.2 += 1;
        }
        *min = min.min(value.abs());
        *max = max.max(value.abs());
        Ok(())
    }
}
impl SymFactorization for Ldlt {
    fn uses_2x2_pivots(&self) -> Option<bool> {
        Some(self.blocks.contains(&2))
    }
    fn info(&self) -> &FactorInfo {
        &self.info
    }
    fn solve_in_place(&self, b: &mut DMat) -> EResult<()> {
        self.solve_in_place_with_check(b, &mut || Ok(()))
    }
    fn solve_in_place_with_check(
        &self,
        b: &mut DMat,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<()> {
        check()?;
        size(b.rows(), self.n)?;
        if self.n == 0 {
            // Without unknowns there is nothing to solve: avoids traversing `cols`
            // columns (with B 0×usize::MAX the loop did not terminate).
            return Ok(());
        }
        let mut x = b.clone();
        for rhs in 0..b.cols() {
            check()?;
            // The RHS scale is that of b (unbalanced): b·s may overflow
            // even if the solution is finite (J4 r3).
            let rhs_scale = magnitude_iter((0..self.n).map(|i| b.values()[i * b.cols() + rhs]));
            let mut y: Vec<_> = self
                .permutation
                .iter()
                .map(|&i| (b.values()[i * b.cols() + rhs] / rhs_scale) * self.equil[i])
                .collect();
            for i in 0..self.n {
                check()?;
                for j in 0..i {
                    y[i] -= self.l[i * self.n + j] * y[j];
                }
            }
            let mut k = 0;
            for &block in &self.blocks {
                if block == 1 {
                    y[k] /= self.d[k];
                } else {
                    // Block normalized by its largest entry: avoids tiny
                    // products that underflow (J4 ENG-LA-007, medium).
                    let m = self.d[k]
                        .abs()
                        .max(self.d[k + 1].abs())
                        .max(self.off[k].abs());
                    let (d0, d1, e) = (self.d[k] / m, self.d[k + 1] / m, self.off[k] / m);
                    let det = d0 * d1 - e * e;
                    let (v, w) = (y[k] / m, y[k + 1] / m);
                    y[k] = (d1 * v - e * w) / det;
                    y[k + 1] = (d0 * w - e * v) / det;
                }
                k += block;
            }
            for i in (0..self.n).rev() {
                check()?;
                for j in i + 1..self.n {
                    y[i] -= self.l[j * self.n + i] * y[j];
                }
            }
            for (i, &v) in y.iter().enumerate() {
                let orig = self.permutation[i];
                x.values[orig * b.cols() + rhs] =
                    scale_back(v, self.equil[orig], rhs_scale, self.scale);
            }
        }
        finite(&x.values)?;
        *b = x;
        Ok(())
    }
}

pub(crate) fn cholesky(m: &SymMatrix) -> EResult<DMat> {
    cholesky_with_check(m, &mut || Ok(()))
}

pub(crate) fn cholesky_with_check(
    m: &SymMatrix,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<DMat> {
    check()?;
    let n = m.order();
    let values = m.try_dense()?.values();
    let mut l = DMat::zeros(n, n)?;
    let equil = equilibration(values, n);
    let balanced: Vec<Real> = (0..n * n)
        .map(|k| values[k] * equil[k / n] * equil[k % n])
        .collect();
    let scale = magnitude(&balanced);
    for i in 0..n {
        check()?;
        for j in 0..=i {
            let mut value = balanced[i * n + j] / scale;
            for k in 0..j {
                value -= l.values[i * n + k] * l.values[j * n + k];
            }
            if i == j {
                if value.abs() <= cutoff(n) || value < 0.0 {
                    // A zero Cholesky pivot may also belong to an
                    // invertible indefinite mass; LDLᵀ distinguishes the two cases.
                    return match Ldlt::build_with_check(m, false, check) {
                        Err(error) => Err(error),
                        Ok(factor)
                            if factor
                                .info
                                .inertia
                                .is_some_and(|(_, negative, _)| negative == 0) =>
                        {
                            Err(singular("Mass Cholesky: numerically insufficient pivot", i))
                        }
                        Ok(_) => Err(invalid(&format!(
                            "Mass Cholesky: mass is not positive definite, DOF {i}."
                        ))),
                    };
                }
                l.values[i * n + j] = math::sqrt(value);
            } else {
                l.values[i * n + j] = value / l.values[j * n + j];
            }
        }
    }
    // M = S⁻¹ B S⁻¹ with B = L_B L_Bᵀ ⇒ L = S⁻¹ L_B (rows), plus the global scale.
    for (i, &e) in equil.iter().enumerate() {
        for j in 0..n {
            l.values[i * n + j] = l.values[i * n + j] * math::sqrt(scale) / e;
        }
    }
    finite(&l.values)?;
    Ok(l)
}

pub(crate) fn jacobi(
    matrix: &SymMatrix,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<(Vec<Real>, DMat)> {
    let n = matrix.order();
    let values = matrix.try_dense()?.values();
    let scale = magnitude(values);
    let mut a: Vec<_> = values.iter().map(|v| v / scale).collect();
    let mut q = identity(n)?;
    let iterations = 100usize
        .checked_mul(n)
        .and_then(|v| v.checked_mul(n))
        .ok_or_else(|| invalid("Jacobi iteration count overflow."))?;
    let mut converged = n < 2;
    // First strict maximum of each lower row. A rotation only touches rows and
    // columns p and r, so the global search costs O(n) and picks the same pivot
    // as a full scan.
    let row_max = |a: &[Real], i: usize| {
        let mut best = (0.0, 0);
        for (j, v) in a[i * n..i * n + i].iter().enumerate() {
            if v.abs() > best.0 {
                best = (v.abs(), j);
            }
        }
        best
    };
    let mut best: Vec<(Real, usize)> = (0..n).map(|i| row_max(&a, i)).collect();
    for _ in 0..iterations {
        check()?;
        let mut p = 0;
        let mut r = 0;
        let mut max = 0.0;
        for (i, &(value, j)) in best.iter().enumerate() {
            if value > max {
                max = value;
                p = j;
                r = i;
            }
        }
        if max <= 4.0 * f64::EPSILON * (n.max(1) as Real) {
            converged = true;
            break;
        }
        let tau = (a[r * n + r] - a[p * n + p]) / (2.0 * a[p * n + r]);
        let t = if tau >= 0.0 { 1.0 } else { -1.0 } / (tau.abs() + math::hypot(tau, 1.0));
        let c = 1.0 / math::sqrt(1.0 + t * t);
        let s = t * c;
        let ap = a[p * n + p];
        let ar = a[r * n + r];
        let off = a[p * n + r];
        a[p * n + p] = ap - t * off;
        a[r * n + r] = ar + t * off;
        a[p * n + r] = 0.0;
        a[r * n + p] = 0.0;
        for i in 0..n {
            if i != p && i != r {
                let (v, w) = (a[i * n + p], a[i * n + r]);
                a[i * n + p] = c * v - s * w;
                a[p * n + i] = a[i * n + p];
                a[i * n + r] = s * v + c * w;
                a[r * n + i] = a[i * n + r];
            }
            let (v, w) = (q.values[i * n + p], q.values[i * n + r]);
            q.values[i * n + p] = c * v - s * w;
            q.values[i * n + r] = s * v + c * w;
        }
        // Rows before p do not store columns p or r (p < r).
        for i in p..n {
            let stored = best[i].1;
            if i == p || i == r || stored == p || (stored == r && i > r) {
                best[i] = row_max(&a, i);
                continue;
            }
            for col in [p, r] {
                let value = a[i * n + col].abs();
                // A tie keeps the lowest column, as the full scan does.
                if col < i && (value > best[i].0 || (value == best[i].0 && col < best[i].1)) {
                    best[i] = (value, col);
                }
            }
        }
    }
    if !converged {
        return Err(EngineError::new(
            "ENG-E-0007",
            "Reference Jacobi: rotation limit exhausted.",
        ));
    }
    let mut order: Vec<_> = (0..n).collect();
    order.sort_by(|&i, &j| a[i * n + i].total_cmp(&a[j * n + j]));
    let values = order.iter().map(|&i| a[i * n + i] * scale).collect();
    let sorted = DMat::new(
        n,
        n,
        (0..n)
            .flat_map(|i| {
                order.iter().map({
                    let q = &q;
                    move |&j| q.values[i * n + j]
                })
            })
            .collect(),
    )?;
    Ok((values, sorted))
}

pub(crate) fn normalize_modes_with_check(
    eigenvalues: Vec<Real>,
    mut vectors: DMat,
    m: &SymMatrix,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<GeneralizedEigen> {
    finite(&eigenvalues)?;
    let n = m.order();
    let mass = m.try_dense()?.values();
    for col in 0..n {
        check()?;
        let mut norm = 0.0;
        for i in 0..n {
            for j in 0..n {
                norm += vectors.values[i * n + col] * mass[i * n + j] * vectors.values[j * n + col];
            }
        }
        if norm <= 0.0 || !norm.is_finite() {
            return Err(EngineError::new(
                "ENG-E-0008",
                "Modal normalization: invalid mass norm.",
            ));
        }
        let pivot = (0..n)
            .max_by(|&i, &j| {
                vectors.values[i * n + col]
                    .abs()
                    .total_cmp(&vectors.values[j * n + col].abs())
            })
            .ok_or_else(|| invalid("Modal normalization: empty vector."))?;
        let divisor = math::sqrt(norm)
            * if vectors.values[pivot * n + col] < 0.0 {
                -1.0
            } else {
                1.0
            };
        for row in 0..n {
            vectors.values[row * n + col] /= divisor;
        }
    }
    finite(&vectors.values)?;
    Ok(GeneralizedEigen {
        eigenvalues,
        vectors,
    })
}

#[cfg(test)]
mod rescale_tests {
    use super::rescale;
    #[test]
    fn avoids_intermediate_underflow_and_overflow() {
        // v·num = 1e-400 underflows even though the real result (1e-100) is normal.
        let r = rescale(1e-200, 1e-200, 1e-300);
        assert!((r / 1e-100 - 1.0).abs() < 1e-12, "{r}");
        // v·num = 1e400 overflows even though the real result (1e100) is normal.
        let r = rescale(1e200, 1e200, 1e300);
        assert!((r / 1e100 - 1.0).abs() < 1e-12, "{r}");
        // Ordinary case and exact zeros.
        assert_eq!(rescale(3.0, 4.0, 2.0), 6.0);
        assert_eq!(rescale(0.0, 4.0, 2.0), 0.0);
        // Unrepresentable result: remains infinite (the caller returns ENG-E-0008).
        assert!(!rescale(1e300, 1e300, 1e-300).is_finite());
    }
}
