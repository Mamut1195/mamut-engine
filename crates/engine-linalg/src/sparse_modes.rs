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
//! The count of eigenvalues below a cut after the last requested mode comes from
//! the inertia of `K − σM` and must match. Whatever cannot be guaranteed returns
//! `None`, and the caller uses the dense path with its diagnostics.
use crate::modes::{missing_modes, shifted};
use crate::reference::jacobi;
use crate::sparse_ldlt::{candidate, factorize, row, MAX_GROWTH};
use crate::{finite, DMat, LowestModes, SparseMatrix, SymFactorization, SymMatrix};
use engine_core::math;
use engine_core::{EResult, Real};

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

/// Indices of rows with mass, or `None` unless M is positive definite on them.
fn massive_rows(
    m: &SparseMatrix,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Option<Vec<usize>>> {
    let n = m.rows();
    let mut coupled = false;
    let mut present = vec![false; n];
    let mut diagonal = vec![0.0; n];
    for i in 0..n {
        for (j, value) in row(m, i).filter(|e| e.1 != 0.0) {
            present[i] = true;
            present[j] = true;
            if i == j {
                diagonal[i] = value;
            } else {
                coupled = true;
            }
        }
    }
    let massive: Vec<usize> = (0..n).filter(|&i| present[i]).collect();
    if massive.iter().any(|&i| diagonal[i] <= 0.0) {
        return Ok(None);
    }
    if coupled {
        let mut local = vec![0; n];
        for (at, &i) in massive.iter().enumerate() {
            local[i] = at;
        }
        let mut offsets = vec![0];
        let (mut columns, mut values) = (Vec::new(), Vec::new());
        for &i in &massive {
            for (j, value) in row(m, i).filter(|e| present[e.0]) {
                columns.push(local[j]);
                values.push(value);
            }
            offsets.push(columns.len());
        }
        let block = SparseMatrix::from_parts(massive.len(), offsets, columns, values);
        let definite = factorize(&block, MAX_GROWTH, check)?
            .is_ok_and(|f| f.info().inertia == Some((massive.len(), 0, 0)));
        if !definite {
            return Ok(None);
        }
    }
    Ok(Some(massive))
}

/// Ritz pairs in descending `θ`, with their vectors as rows.
struct Ritz {
    theta: Vec<Real>,
    vectors: Vec<Vec<Real>>,
}

/// Largest `wanted` eigenpairs of `K⁻¹M`; `None` if the space is exhausted first.
fn krylov(
    factor: &dyn SymFactorization,
    m: &SparseMatrix,
    count: usize,
    wanted: usize,
    block: usize,
    limit: usize,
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
    let mut basis: Vec<Vec<Real>> = Vec::new();
    let mut mass_basis: Vec<Vec<Real>> = Vec::new();
    // Column q of the projection: coefficients of K⁻¹M v_q on the basis.
    let mut projection: Vec<Vec<Real>> = Vec::new();
    let mut candidates = apply(&start, check)?;
    let mut expanded = 0;
    // The small eigenproblem is solved at a geometric sequence of sizes.
    let mut next_check = wanted + block;
    loop {
        let begin = basis.len();
        for (c, mut w) in candidates.into_iter().enumerate() {
            check()?;
            let original = math::sqrt(dot(&w, &product(m, &w)).max(0.0));
            let mut coefficients = vec![0.0; basis.len()];
            // Two passes keep orthogonality at rounding level.
            for _ in 0..2 {
                for (q, (v, mv)) in basis.iter().zip(&mass_basis).enumerate() {
                    let h = dot(&w, mv);
                    coefficients[q] += h;
                    for (x, y) in w.iter_mut().zip(v) {
                        *x -= h * y;
                    }
                }
            }
            let mass = product(m, &w);
            let norm = math::sqrt(dot(&w, &mass).max(0.0));
            if !norm.is_finite() {
                return Ok(None);
            }
            // A dependent direction adds nothing: the space is already invariant in it.
            if norm > 1e-12 * original {
                coefficients.push(norm);
                basis.push(w.iter().map(|x| x / norm).collect());
                mass_basis.push(mass.iter().map(|x| x / norm).collect());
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
            let converged = begin >= wanted
                && (0..wanted).all(|mode| {
                    let at = begin - 1 - mode;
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
                    let tolerance = if mode < count {
                        TOLERANCE
                    } else {
                        NEXT_TOLERANCE
                    };
                    theta[at] > 0.0 && math::sqrt(residual) <= tolerance * theta[at]
                });
            if converged {
                let vectors = (0..count)
                    .map(|mode| {
                        let at = begin - 1 - mode;
                        let mut x = vec![0.0; n];
                        for (q, v) in basis.iter().enumerate().take(begin) {
                            let factor = y.values()[q * begin + at];
                            for (out, value) in x.iter_mut().zip(v) {
                                *out += factor * value;
                            }
                        }
                        x
                    })
                    .collect();
                return Ok(Some(Ritz {
                    theta: theta.into_iter().rev().take(wanted).collect(),
                    vectors,
                }));
            }
        }
        if basis.len() == begin || basis.len() + block > limit {
            return Ok(None);
        }
        expanded = begin;
        projection.resize(basis.len(), Vec::new());
        candidates = apply(&mass_basis[begin..], check)?;
    }
}

/// Modes with `count` columns in the original DOF order, or `None` for the dense path.
pub(crate) fn lowest_modes(
    k: &SymMatrix,
    m: &SymMatrix,
    count: usize,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Option<LowestModes>> {
    let (Some(k), Some(m)) = (candidate(k), m.lower()) else {
        return Ok(None);
    };
    let n = k.rows();
    if count == 0 || m.rows() != n {
        return Ok(None);
    }
    let Some(massive) = massive_rows(m, check)? else {
        return Ok(None);
    };
    // The projection must stay well below the full space to be worthwhile.
    if massive.len() < 4 * (count + 1) {
        return Ok(None);
    }
    let Ok(factor) = factorize(k, MAX_GROWTH, check)? else {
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
    for (block, per_mode) in [(4, 10), (12, 60)] {
        let limit = massive.len().min(per_mode * (count + 1) + 8 * block);
        let Some(ritz) = krylov(&factor, m, count, count + 1, block, limit, check)? else {
            continue;
        };
        let mut vectors = DMat::zeros(n, count)?;
        // Largest φᵀ diag(K) φ: converts a relative error of K into one of λ.
        let mut sensitivity: Real = 0.0;
        for (col, x) in ritz.vectors.iter().enumerate() {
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
                vectors.values[i * count + col] = value;
                weighted += value * value * diagonal[i];
            }
            sensitivity = sensitivity.max(weighted);
        }
        finite(&vectors.values)?;
        let last = 1.0 / ritz.theta[count - 1];
        let next = 1.0 / ritz.theta[count];
        let separated = next > last * (1.0 + 2e-7);
        let cuts = if separated {
            [0.5, 0.35, 0.65, 0.2, 0.8].map(|f| last + f * (next - last))
        } else {
            [1.0, 2.0, 0.5, 1.5, 0.7].map(|f| last * (1.0 + 1e-7 * f))
        };
        let mut found = None;
        for sigma in cuts {
            // The computed inertia is exact for a matrix whose entries differ by
            // about n·ε·growth of the balanced ones. Accept the growth only while
            // that moves λ by less than a tenth of the distance to the cut.
            let distance = if separated {
                (sigma - last).min(next - sigma)
            } else {
                sigma - last
            };
            let limit = 0.1 * distance / (n as Real * Real::EPSILON * sensitivity);
            if let Ok(shift) = factorize(&shifted(k, m, sigma)?, limit, check)? {
                found = shift.info().inertia.map(|inertia| (sigma, inertia.1));
                break;
            }
        }
        let Some((sigma, found)) = found else {
            return Ok(None);
        };
        if found != count {
            if separated {
                // A repeated eigenvalue exceeded the block: widen it.
                continue;
            }
            return Err(missing_modes(sigma, found, count));
        }
        return Ok(Some(LowestModes {
            eigenvalues: ritz.theta[..count].iter().map(|t| 1.0 / t).collect(),
            vectors,
            rigid_mode_count: 0,
        }));
    }
    Ok(None)
}
