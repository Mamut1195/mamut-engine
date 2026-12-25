//! Lowest modes of `Kφ=λMφ` from sparse factors, without the full spectrum.
//!
//! Own derivation, in `provenance/ENG-LA-008-DISPERSO.md`. With K positive definite, the
//! operator `K⁻¹M` is self-adjoint in the M inner product and its largest
//! eigenvalues are `1/λ`. The projection onto the Krylov space of a block of
//! starting vectors, kept fully M-orthonormal, gives them. A block is used because
//! a single vector cannot reach every copy of a repeated eigenvalue.
//!
//! M may have zero rows (massless DOFs): `K⁻¹M` recovers their static
//! displacement, so no condensation is needed.
//!
//! In buckling −Kg takes the place of M and may be singular or indefinite. The
//! operator is also self-adjoint in the K inner product, which needs nothing from
//! −Kg, and its positive eigenvalues are the positive load factors `1/λ`. A large
//! frame has many close factors; if the first space does not separate them, K is
//! replaced with `K + σKg`, still definite for σ below the first factor, which turns
//! `1/λ` into `1/(λ−σ)`.
//!
//! Equal stories give the mass problem the same trouble: the modes of their floors are
//! almost repeated, by the dozen. [`Slices`] keeps the modes already found, moves to
//! `(K − σM)⁻¹M` with σ at the first one that is missing, and looks for the nearest ones
//! M-orthogonal to those. The inertia of `K − σM` says how many there are below σ.
//!
//! The count of eigenvalues below a cut after the last requested mode comes from
//! the inertia of `K − σM` and must match. If equal modes follow the last one, a few more
//! are sought until there is a gap for the cut. Whatever cannot be guaranteed returns
//! `None`, and the caller uses the dense path with its diagnostics.
use crate::modes::{missing_modes, refine_load_factors, shifted};
use crate::reference::jacobi;
use crate::sparse_ldlt::{candidate, factorize, row, MAX_GROWTH};
use crate::{finite, DMat, LowestModes, ModeCount, SparseMatrix, SymFactorization, SymMatrix};
use engine_core::math;
use engine_core::{EResult, Real};

/// Growth accepted in the indefinite `K − σM`. Its solutions are refined, and the count of
/// modes is checked again with another matrix.
const SHIFTED_GROWTH: Real = 1e4;
/// Accepted `‖K⁻¹Mφ − θφ‖_M / θ` for each requested mode.
const TOLERANCE: Real = 1e-11;
/// The mode after the last one only locates the Sturm cut.
const NEXT_TOLERANCE: Real = 1e-6;

fn product(lower: &SparseMatrix, x: &[Real]) -> Vec<Real> {
    let mut y = vec![0.0; x.len()];
    for i in 0..x.len() {
        for (j, value) in row(lower, i) {
            y[i] += value * x[j];
            if i != j {
                y[j] += value * x[i];
            }
        }
    }
    y
}

fn dot(a: &[Real], b: &[Real]) -> Real {
    a.iter().zip(b).fold(0.0, |sum, (x, y)| sum + x * y)
}

/// Inner product in which the Krylov space is orthonormal.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Metric {
    /// M, which must be positive definite on its nonzero rows.
    Mass,
    /// K: M may be any symmetric matrix, and only its positive side is sought.
    Stiffness,
}

/// Indices of the nonzero rows, in ascending order.
pub(crate) fn nonzero_rows(m: &SparseMatrix) -> Vec<usize> {
    let mut present = vec![false; m.rows()];
    for i in 0..m.rows() {
        for (j, _) in row(m, i).filter(|e| e.1 != 0.0) {
            present[i] = true;
            present[j] = true;
        }
    }
    (0..m.rows()).filter(|&i| present[i]).collect()
}

/// `true` if M is positive definite on its nonzero rows `massive`.
fn definite(
    m: &SparseMatrix,
    massive: &[usize],
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<bool> {
    let n = m.rows();
    let mut coupled = false;
    let mut diagonal = vec![0.0; n];
    for (i, entry) in diagonal.iter_mut().enumerate() {
        for (j, value) in row(m, i).filter(|e| e.1 != 0.0) {
            if i == j {
                *entry = value;
            } else {
                coupled = true;
            }
        }
    }
    if massive.iter().any(|&i| diagonal[i] <= 0.0) {
        return Ok(false);
    }
    if coupled {
        let mut local = vec![None; n];
        for (at, &i) in massive.iter().enumerate() {
            local[i] = Some(at);
        }
        let mut offsets = vec![0];
        let (mut columns, mut values) = (Vec::new(), Vec::new());
        for &i in massive {
            for (j, value) in row(m, i) {
                if let Some(at) = local[j] {
                    columns.push(at);
                    values.push(value);
                }
            }
            offsets.push(columns.len());
        }
        let block = SparseMatrix::from_parts(massive.len(), offsets, columns, values);
        return Ok(
            factorize(&block, &mut crate::FactorPlan::default(), MAX_GROWTH, check)?
                .is_ok_and(|f| f.info().inertia == Some((massive.len(), 0, 0))),
        );
    }
    Ok(true)
}

/// Ritz pairs of a Krylov space, in ascending `θ`.
struct Ritz {
    theta: Vec<Real>,
    /// `‖Aφ − θφ‖` of each pair.
    residuals: Vec<Real>,
    basis: Vec<Vec<Real>>,
    /// Coefficients on the basis, one pair per column.
    coefficients: DMat,
}

impl Ritz {
    fn converged(&self, at: usize, tolerance: Real) -> bool {
        self.residuals[at] <= tolerance * self.theta[at].abs()
    }

    fn vector(&self, at: usize) -> Vec<Real> {
        let mut x = vec![0.0; self.basis[0].len()];
        for (q, v) in self.basis.iter().enumerate().take(self.theta.len()) {
            let factor = self.coefficients.values()[q * self.theta.len() + at];
            for (out, value) in x.iter_mut().zip(v) {
                *out += factor * value;
            }
        }
        x
    }

    /// Whether the `count` pairs of largest `θ`, and roughly the next one, have converged.
    fn has_largest(&self, count: usize) -> bool {
        let size = self.theta.len();
        size > count
            && (0..=count).all(|mode| {
                let at = size - 1 - mode;
                let tolerance = if mode < count {
                    TOLERANCE
                } else {
                    NEXT_TOLERANCE
                };
                self.theta[at] > 0.0 && self.converged(at, tolerance)
            })
    }
}

/// Eigenpairs of `K⁻¹M` until `done`, or the last ones computed before `limit`; none if they
/// are not finite. The basis is orthonormal in `metric`, or in M if absent, and M-orthogonal
/// to `locked`: vectors and their products with M.
#[allow(clippy::too_many_arguments)] // One internal caller; the limits are plain numbers.
fn krylov(
    factor: &dyn SymFactorization,
    m: &SparseMatrix,
    metric: Option<&SparseMatrix>,
    locked: &[(Vec<Real>, Vec<Real>)],
    first_check: usize,
    block: usize,
    limit: usize,
    done: &dyn Fn(&Ritz) -> bool,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Option<Ritz>> {
    let n = m.rows();
    let apply = |mass: &[Vec<Real>], check: &mut dyn FnMut() -> EResult<()>| {
        let cols = mass.len();
        let mut rhs = vec![0.0; n * cols];
        for (c, v) in mass.iter().enumerate() {
            for (i, &value) in v.iter().enumerate() {
                rhs[i * cols + c] = value;
            }
        }
        let x = factor.solve_with_check(&DMat::new(n, cols, rhs)?, check)?;
        EResult::Ok(
            (0..cols)
                .map(|c| (0..n).map(|i| x.values()[i * cols + c]).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
        )
    };
    // Fixed quasi-random start: fractional parts of multiples of the golden ratio.
    const GOLDEN: Real = 0.618_033_988_749_894_9;
    let start: Vec<Vec<Real>> = (0..block)
        .map(|c| {
            let v: Vec<Real> = (0..n)
                .map(|i| ((i + 1) as Real * (2 * c + 1) as Real * GOLDEN).fract() - 0.3)
                .collect();
            product(m, &v)
        })
        .collect();
    let inner = metric.unwrap_or(m);
    let mut basis: Vec<Vec<Real>> = Vec::new();
    // Metric times each basis vector.
    let mut dual: Vec<Vec<Real>> = Vec::new();
    // Column q of the projection: coefficients of K⁻¹M v_q on the basis.
    let mut projection: Vec<Vec<Real>> = Vec::new();
    let mut candidates = apply(&start, check)?;
    let mut expanded = 0;
    // The small eigenproblem is solved at a geometric sequence of sizes.
    let mut next_check = first_check;
    let mut last = None;
    loop {
        let begin = basis.len();
        for (c, mut w) in candidates.into_iter().enumerate() {
            check()?;
            let original = math::sqrt(dot(&w, &product(inner, &w)).max(0.0));
            let mut coefficients = vec![0.0; basis.len()];
            // Two passes keep orthogonality at rounding level.
            for _ in 0..2 {
                for (v, mv) in locked {
                    let h = dot(&w, mv);
                    for (x, y) in w.iter_mut().zip(v) {
                        *x -= h * y;
                    }
                }
                for (q, (v, mv)) in basis.iter().zip(&dual).enumerate() {
                    let h = dot(&w, mv);
                    coefficients[q] += h;
                    for (x, y) in w.iter_mut().zip(v) {
                        *x -= h * y;
                    }
                }
            }
            let image = product(inner, &w);
            let norm = math::sqrt(dot(&w, &image).max(0.0));
            if !norm.is_finite() {
                return Ok(last);
            }
            // A dependent direction adds nothing: the space is already invariant in it.
            if norm > 1e-12 * original {
                coefficients.push(norm);
                basis.push(w.iter().map(|x| x / norm).collect());
                dual.push(image.iter().map(|x| x / norm).collect());
            }
            if begin > 0 {
                projection[expanded + c] = coefficients;
            }
        }
        // Basis vectors before `begin` have been expanded; the rest only couple.
        if begin >= next_check || basis.len() == begin {
            next_check = begin + begin / 4;
            let mut t = vec![0.0; begin * begin];
            for (q, column) in projection.iter().enumerate().take(begin) {
                for (i, &value) in column.iter().enumerate().take(begin).skip(q) {
                    t[i * begin + q] = value;
                    t[q * begin + i] = value;
                }
            }
            let (theta, y) = jacobi(&SymMatrix::new(DMat::new(begin, begin, t)?)?, check)?;
            let residuals = (0..begin)
                .map(|at| {
                    let mut residual = 0.0;
                    for p in begin..basis.len() {
                        let mut r = 0.0;
                        for (q, column) in projection.iter().enumerate().take(begin) {
                            if let Some(&value) = column.get(p) {
                                r += value * y.values()[q * begin + at];
                            }
                        }
                        residual += r * r;
                    }
                    math::sqrt(residual)
                })
                .collect();
            let mut ritz = Ritz {
                theta,
                residuals,
                basis: Vec::new(),
                coefficients: y,
            };
            if done(&ritz) || basis.len() == begin || basis.len() + block > limit {
                ritz.basis = basis;
                return Ok(Some(ritz));
            }
            last = Some(ritz);
        }
        if basis.len() == begin || basis.len() + block > limit {
            return Ok(last.map(|mut ritz| {
                ritz.basis = basis;
                ritz
            }));
        }
        expanded = begin;
        projection.resize(basis.len(), Vec::new());
        candidates = if metric.is_some() {
            let mass: Vec<_> = basis[begin..].iter().map(|v| product(m, v)).collect();
            apply(&mass, check)?
        } else {
            apply(&dual[begin..], check)?
        };
    }
}

/// Modes found around several shifts, for groups that one Krylov space cannot separate.
struct Slices<'a> {
    k: &'a SparseMatrix,
    m: &'a SparseMatrix,
    /// Eigenvalues found, and their unit vectors with their products with M.
    values: Vec<Real>,
    locked: Vec<(Vec<Real>, Vec<Real>)>,
}

impl Slices<'_> {
    /// Keeps the converged pairs of a space about `sigma`, and returns the eigenvalue
    /// estimates of the others.
    fn keep(&mut self, ritz: &Ritz, sigma: Real) -> Vec<Real> {
        let mut pending = Vec::new();
        for (at, &theta) in ritz.theta.iter().enumerate() {
            let value = sigma + 1.0 / theta;
            if !value.is_finite() || value <= 0.0 {
                continue;
            }
            if ritz.converged(at, TOLERANCE) {
                let x = ritz.vector(at);
                let image = product(self.m, &x);
                self.values.push(value);
                self.locked.push((x, image));
            } else {
                pending.push(value);
            }
        }
        pending
    }

    /// Eigenvalues found below `sigma`.
    fn below(&self, sigma: Real) -> usize {
        self.values.iter().filter(|&&v| v < sigma).count()
    }

    /// Goes on until the lowest `wanted` modes are found, from the space without a shift.
    /// `false` if it cannot.
    fn complete(
        &mut self,
        first: &Ritz,
        wanted: usize,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<bool> {
        let mut pending = self.keep(first, 0.0);
        for _ in 0..wanted.max(8) {
            // The lowest estimate that is not a mode yet: there is one at or below it.
            let Some(target) = pending.iter().copied().reduce(Real::min) else {
                return Ok(false);
            };
            let mut found = None;
            // A little aside, so that σ is not an eigenvalue.
            for fraction in [1e-3, 2e-3, 5e-3, 1e-2, 2e-2] {
                let sigma = target * (1.0 + fraction);
                let matrix = shifted(self.k, self.m, sigma)?;
                if let Ok(factor) = factorize(
                    &matrix,
                    &mut crate::FactorPlan::default(),
                    SHIFTED_GROWTH,
                    check,
                )? {
                    if let Some((_, below, 0)) = factor.info().inertia {
                        found = Some((sigma, factor, below));
                        break;
                    }
                }
            }
            let Some((sigma, factor, below)) = found else {
                return Ok(false);
            };
            // Those missing below σ and, if they are not enough, the nearest above.
            let missing = below.saturating_sub(self.below(sigma));
            let above = wanted.saturating_sub(below).min(24);
            let done = |ritz: &Ritz| {
                let converged = |side: Real| {
                    let pairs = ritz.theta.iter().enumerate();
                    pairs
                        .filter(|(at, t)| *t * side > 0.0 && ritz.converged(*at, TOLERANCE))
                        .count()
                };
                converged(-1.0) >= missing && converged(1.0) >= above
            };
            let size = 6 * (missing + above) + 96;
            let ritz = krylov(
                &factor,
                self.m,
                None,
                &self.locked,
                missing + above + 4,
                4,
                size,
                &done,
                check,
            )?;
            let Some(ritz) = ritz else {
                return Ok(false);
            };
            let left = self.keep(&ritz, sigma);
            if self.below(sigma) == below {
                if below >= wanted {
                    return Ok(true);
                }
                // Above σ, a mode found counts only if none before it is pending.
                pending = left.into_iter().filter(|&v| v > sigma).collect();
                let reached = pending.iter().copied().fold(Real::INFINITY, Real::min);
                if self.below(reached) >= wanted {
                    return Ok(true);
                }
            } else {
                pending = left;
            }
        }
        Ok(false)
    }

    /// The lowest `count` vectors and one eigenvalue more, in ascending order.
    fn lowest(self, count: usize) -> (Vec<Real>, Vec<Vec<Real>>) {
        let mut modes: Vec<_> = self.values.into_iter().zip(self.locked).collect();
        modes.sort_by(|a, b| a.0.total_cmp(&b.0));
        modes.truncate(count + 1);
        let values = modes.iter().map(|m| m.0).collect();
        let vectors = modes.into_iter().take(count).map(|(_, (x, _))| x);
        (values, vectors.collect())
    }
}

/// Modes with one column each in the original DOF order, or `None` for the dense path.
pub(crate) fn lowest_modes(
    k: &SymMatrix,
    m: &SymMatrix,
    wanted: ModeCount,
    metric: Metric,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Option<LowestModes>> {
    let count = wanted.requested();
    let product_matrix = m;
    let (Some(k), Some(m)) = (candidate(k), m.lower()) else {
        return Ok(None);
    };
    let n = k.rows();
    if count == 0 || m.rows() != n {
        return Ok(None);
    }
    let massive = nonzero_rows(m);
    if metric == Metric::Mass && !definite(m, &massive, check)? {
        return Ok(None);
    }
    let Ok(factor) = factorize(k, &mut crate::FactorPlan::default(), MAX_GROWTH, check)? else {
        return Ok(None);
    };
    if factor.info().inertia != Some((n, 0, 0)) {
        return Ok(None);
    }
    let mut diagonal = vec![0.0; n];
    for (i, value) in diagonal.iter_mut().enumerate() {
        *value = row(k, i).find(|e| e.0 == i).map_or(0.0, |e| e.1);
    }
    // Wide structures have many close modes and need a larger space. The second
    // attempt allows it: it is still far cheaper than the full spectrum.
    let attempts: &[(usize, usize)] = match metric {
        Metric::Mass => &[(4, 10), (12, 60)],
        Metric::Stiffness => &[(4, 10), (4, 40), (12, 60)],
    };
    let mut factor = factor;
    // Shift σ and `K − σM`, whose factor is `factor`.
    let mut moved: Option<(Real, SparseMatrix)> = None;
    // Modes sought: more than `count` if the last one belongs to a group of equal ones.
    let mut sought = count;
    let mut attempt = 0;
    while let Some(&(block, per_mode)) = attempts.get(attempt) {
        attempt += 1;
        // The projection must stay well below the full space to be worthwhile.
        if massive.len() < 4 * (sought + 1) {
            return Ok(None);
        }
        let limit = massive.len().min(per_mode * (sought + 1) + 8 * block);
        let (shift, matrix) = moved.as_ref().map_or((0.0, k), |(shift, m)| (*shift, m));
        let found = krylov(
            &factor,
            m,
            (metric == Metric::Stiffness).then_some(matrix),
            &[],
            sought + 1 + block,
            block,
            limit,
            &|ritz| ritz.has_largest(sought),
            check,
        )?;
        let Some(ritz) = found else {
            continue;
        };
        let (mut factors, mut vectors);
        if ritz.has_largest(sought) {
            let largest = (ritz.theta.len() - 1 - sought..ritz.theta.len()).rev();
            factors = largest
                .clone()
                .map(|at| shift + 1.0 / ritz.theta[at])
                .collect::<Vec<_>>();
            vectors = largest
                .take(sought)
                .map(|at| ritz.vector(at))
                .collect::<Vec<_>>();
        } else if metric == Metric::Mass {
            let mut slices = Slices {
                k,
                m,
                values: Vec::new(),
                locked: Vec::new(),
            };
            if !slices.complete(&ritz, sought + 1, check)? {
                continue;
            }
            (factors, vectors) = slices.lowest(sought);
        } else {
            let largest = ritz.theta.last().copied().filter(|&t| t > 0.0);
            if let (None, Some(theta)) = (&moved, largest) {
                // A Ritz value never exceeds the largest 1/λ, so 1/θ is not below
                // the first factor: the inertia decides whether σ is.
                for fraction in [0.9, 0.7, 0.4] {
                    let sigma = fraction / theta;
                    let matrix = shifted(k, m, sigma)?;
                    if let Ok(f) = factorize(
                        &matrix,
                        &mut crate::FactorPlan::default(),
                        MAX_GROWTH,
                        check,
                    )? {
                        if f.info().inertia == Some((n, 0, 0)) {
                            factor = f;
                            moved = Some((sigma, matrix));
                            break;
                        }
                    }
                }
            }
            continue;
        }
        if metric == Metric::Stiffness {
            let mut start = DMat::zeros(n, sought)?;
            for (col, x) in vectors.iter().enumerate() {
                for (i, &value) in x.iter().enumerate() {
                    start.values[i * sought + col] = value;
                }
            }
            let (values, shapes) = refine_load_factors(&factor, product_matrix, start, check)?;
            for (col, value) in values.iter().enumerate() {
                factors[col] = shift + value;
                for (i, x) in vectors[col].iter_mut().enumerate() {
                    *x = shapes.values()[i * sought + col];
                }
            }
        }
        // Modes returned: the requested ones and, if wanted, the equals of the last one.
        let mut kept = count;
        if let ModeCount::WithEquals(_) = wanted {
            while kept < sought && factors[kept] < factors[kept - 1] * (1.0 + 1e-7) {
                kept += 1;
            }
        }
        let mut shapes = DMat::zeros(n, kept)?;
        // Largest φᵀ diag(K) φ: converts a relative error of K into one of λ.
        let mut sensitivity: Real = 0.0;
        for (col, x) in vectors.iter().enumerate() {
            let norm = math::sqrt(dot(x, &product(m, x)));
            // Same sign rule as the dense path: dominant massive component, last on ties.
            let dominant =
                massive.iter().fold(
                    0.0_f64,
                    |best, &i| if x[i].abs() >= best.abs() { x[i] } else { best },
                );
            let divisor = if dominant < 0.0 { -norm } else { norm };
            let mut weighted = 0.0;
            for (i, value) in x.iter().enumerate() {
                let value = value / divisor;
                if col < kept {
                    shapes.values[i * kept + col] = value;
                }
                weighted += value * value * diagonal[i];
            }
            sensitivity = sensitivity.max(weighted);
        }
        finite(&shapes.values)?;
        // The widest gap after those modes: a cut between equal ones proves nothing.
        let gap = |at: &usize| factors[*at] / factors[*at - 1];
        let end = (kept..=sought).fold(
            kept,
            |best, at| {
                if gap(&at) > gap(&best) {
                    at
                } else {
                    best
                }
            },
        );
        let (last, next) = (factors[end - 1], factors[end]);
        let mut found = None;
        let separated = next > last * (1.0 + 2e-7);
        if separated {
            for fraction in [0.5, 0.35, 0.65, 0.2, 0.8] {
                let sigma = last + fraction * (next - last);
                // The computed inertia is exact for a matrix whose entries differ by
                // about n·ε·growth of the balanced ones. Accept the growth only while
                // that moves λ by less than a tenth of the distance to the cut.
                let distance = (sigma - last).min(next - sigma);
                let limit = 0.1 * distance / (n as Real * Real::EPSILON * sensitivity);
                if let Ok(shift) = factorize(
                    &shifted(k, m, sigma)?,
                    &mut crate::FactorPlan::default(),
                    limit,
                    check,
                )? {
                    found = shift.info().inertia.map(|inertia| inertia.1);
                    break;
                }
            }
        }
        let Some(found) = found else {
            // More modes do not help a matrix whose growth rejects every cut.
            if separated && sought >= count + 28 {
                return Ok(None);
            }
            sought = count + 2 * (sought - count) + 4;
            attempt = 0;
            continue;
        };
        if found != end {
            // A repeated eigenvalue exceeded the block: widen it.
            continue;
        }
        // A mode of vibration without its equals would lose part of the mass. A load
        // factor is right by itself, whether or not others repeat it.
        let sigma = factors[kept - 1] * (1.0 + 1e-7);
        let equal = factors[..end].iter().filter(|&&v| v < sigma).count();
        if metric == Metric::Mass && equal > kept {
            return Err(missing_modes(sigma, equal, kept));
        }
        return Ok(Some(LowestModes {
            eigenvalues: factors[..kept].to_vec(),
            vectors: shapes,
            rigid_mode_count: 0,
        }));
    }
    Ok(None)
}
