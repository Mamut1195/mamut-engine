//! Dense modes and completeness checking by inertia, without regularization.
use crate::sparse_ldlt::row;
use crate::{
    finite, invalid, size, DMat, LinAlgBackend, SparseMatrix, SymFactorization, SymMatrix,
};
use engine_core::{EResult, EngineError, Real};

/// How many modes to return.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeCount {
    /// These and no more: ENG-E-0007 if the last one has equals that are left out.
    Exactly(usize),
    /// These and the equals of the last one, within a relative 1e−7. Without them the
    /// response of a symmetric structure would lose part of its mass.
    WithEquals(usize),
}

impl ModeCount {
    /// Modes asked for, without the added ones.
    pub fn requested(self) -> usize {
        match self {
            Self::Exactly(count) | Self::WithEquals(count) => count,
        }
    }
}

/// Lowest modes of `Kφ=λMφ`, with positive definite mass.
#[derive(Clone, Debug, PartialEq)]
pub struct LowestModes {
    /// Ascending eigenvalues; numerically zero values are represented as zero.
    pub eigenvalues: Vec<Real>,
    /// Column eigenvectors, `φᵢᵀMφⱼ=δᵢⱼ`, positive dominant sign.
    pub vectors: DMat,
    /// Number of returned modes with numerically zero stiffness.
    ///
    /// These are rigid motions or possible mechanisms (ENG-E-0006 in a static
    /// analysis). K and M alone cannot distinguish them: the caller must review
    /// supports, connectivity, and releases. They are explicitly allowed for
    /// semidefinite K; they are neither regularized nor hidden by removing columns.
    pub rigid_mode_count: usize,
}

/// Counts eigenvalues strictly below `sigma` by LDLᵀ of `K−sigma M`.
///
/// M is validated as positive definite through the internal Cholesky. By congruence,
/// `K−σM` has as many negative signs as `L⁻¹KL⁻ᵀ−σI`. Negative scalar pivots
/// count one; for blocks `[[d,e],[e,g]]`, `det=dg−e²<0` counts one,
/// `det>0` and `tr=d+g<0` counts two; `det>0` and `tr>0` counts zero. A zero block
/// counts zero negatives (if det=0, the only nonzero sign is that of the trace).
///
/// Uses [`LinAlgBackend::symmetric_inertia`]; the reference excludes zero pivots
/// according to its numerical tolerance. Strict equality in the spectrum is understood
/// at that resolution; near a root, exact floating-point classification is not
/// guaranteed. sigma is not shifted to hide singularities.
/// ENG-E-0010 for orders/indefinite mass, ENG-E-0006 for singular mass,
/// ENG-E-0008 for nonfinite sigma/result and ENG-E-0013 if inertia is unavailable.
pub fn sturm_count<B: LinAlgBackend + ?Sized>(
    backend: &mut B,
    k: &SymMatrix,
    m: &SymMatrix,
    sigma: Real,
) -> EResult<usize> {
    size(k.order(), m.order())?;
    finite(&[sigma])?;
    crate::reference::cholesky(m)?;
    count_with_valid_mass(backend, k, m, sigma, &mut || Ok(()))
}

fn count_with_valid_mass<B: LinAlgBackend + ?Sized>(
    backend: &mut B,
    k: &SymMatrix,
    m: &SymMatrix,
    sigma: Real,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<usize> {
    check()?;
    let n = k.order();
    let (kd, md) = (k.try_dense()?, m.try_dense()?);
    let mut shifted = DMat::zeros(n, n)?;
    for ((entry, &ki), &mi) in shifted.values.iter_mut().zip(kd.values()).zip(md.values()) {
        // Explicit FMA: a single rounding reduces cancellation near an
        // eigenvalue. mul_add semantics are required whether implemented in hardware or
        // software; exception documented in docs/DETERMINISM.md.
        *entry = (-sigma).mul_add(mi, ki);
    }
    finite(&shifted.values)?;
    let (positive, negative, null) =
        backend.symmetric_inertia_with_check(&SymMatrix::new(shifted)?, check)?;
    if positive
        .checked_add(negative)
        .and_then(|v| v.checked_add(null))
        != Some(n)
    {
        return Err(incomplete(
            "Backend returned inertia incompatible with the order.",
        ));
    }
    Ok(negative)
}

/// Lower triangle of `K − σM` over the union of both patterns.
pub(crate) fn shifted(k: &SparseMatrix, m: &SparseMatrix, sigma: Real) -> EResult<SparseMatrix> {
    let n = k.rows();
    let mut offsets = vec![0];
    let (mut columns, mut values) = (Vec::new(), Vec::new());
    for i in 0..n {
        let (mut a, mut b) = (row(k, i).peekable(), row(m, i).peekable());
        loop {
            let col = match (a.peek(), b.peek()) {
                (Some(x), Some(y)) => x.0.min(y.0),
                (Some(x), None) | (None, Some(x)) => x.0,
                (None, None) => break,
            };
            let ki = a.next_if(|x| x.0 == col).map_or(0.0, |x| x.1);
            let mi = b.next_if(|x| x.0 == col).map_or(0.0, |x| x.1);
            columns.push(col);
            // Same explicit FMA as in `count_with_valid_mass`.
            values.push((-sigma).mul_add(mi, ki));
        }
        offsets.push(columns.len());
    }
    finite(&values)?;
    Ok(SparseMatrix::from_parts(n, offsets, columns, values))
}

pub(crate) fn missing_modes(sigma: Real, found: usize, count: usize) -> EngineError {
    incomplete(&format!(
        "MISSING MODES / multiplicity cutoff: Sturm(σ={sigma})={found}, requested/returned modes={count}. Request the complete group or check backend convergence."
    ))
}

fn incomplete(message: &str) -> EngineError {
    EngineError::new("ENG-E-0007", message)
}

/// Returns exactly `count` lowest modes, mass-normalized.
///
/// Dense path for small models: computes the spectrum with
/// [`LinAlgBackend::generalized_eigen`] (Cholesky/Jacobi in the reference),
/// selects columns, and checks inertia with the same backend. O(n²) memory,
/// without a sparse solver or connection to MemoryBudget.
///
/// The check requires `Sturm(σ)==count`, with `σ=λ_count(1+1e−7)`. For zero
/// or very small values, `σ≥λ_count+16·tol_cero` is also imposed, where
/// `tol_cero=128 ε max(n,1) max|λ|`. If all of K is zero, σ=1e−7.
/// The floor avoids evaluating exactly at a rigid root; it does not modify K or M.
///
/// ENG-E-0007 indicates missing/excess modes, an incomplete spectrum, or a cut
/// within a multiplicity (includes clusters within tolerance).
/// The entire group must be requested; fewer are never returned silently.
/// Values λ<−tol_cero yield ENG-E-0010 with a diagnostic of indefinite stiffness or
/// instability; |λ|≤tol_cero are identified as zero-stiffness modes.
/// This is not a physical tolerance: very ill-conditioned spectra may require
/// another backend. Singular mass: ENG-E-0006; indefinite mass: ENG-E-0010.
/// `count>n` or different orders: ENG-E-0010. `count=0` returns n×0 and neither
/// factorizes nor requires positive M, although it validates compatible orders.
pub fn lowest_modes<B: LinAlgBackend + ?Sized>(
    backend: &mut B,
    k: &SymMatrix,
    m: &SymMatrix,
    count: usize,
) -> EResult<LowestModes> {
    lowest_modes_with_check(backend, k, m, ModeCount::Exactly(count), &mut || Ok(()))
}

pub(crate) fn lowest_modes_with_check<B: LinAlgBackend + ?Sized>(
    backend: &mut B,
    k: &SymMatrix,
    m: &SymMatrix,
    wanted: ModeCount,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<LowestModes> {
    check()?;
    let mut count = wanted.requested();
    let n = k.order();
    size(n, m.order())?;
    if count > n {
        return Err(
            invalid(&format!("Modes: count={count} exceeds order n={n}."))
                .with("limit", "mode_count")
                .with("requested_modes", count)
                .with("available_modes", n),
        );
    }
    if count == 0 {
        return Ok(LowestModes {
            eigenvalues: Vec::new(),
            vectors: DMat::zeros(n, 0)?,
            rigid_mode_count: 0,
        });
    }
    crate::reference::cholesky_with_check(m, check)?;
    let all = backend.generalized_eigen_with_check(k, m, check)?;
    if all.eigenvalues.len() != n || all.vectors.rows() != n || all.vectors.cols() != n {
        return Err(incomplete(
            "MISSING MODES: backend did not return the complete dense spectrum.",
        ));
    }
    finite(&all.eigenvalues)?;
    if all.eigenvalues.windows(2).any(|pair| pair[0] > pair[1]) {
        return Err(incomplete("Modes: backend returned unordered eigenvalues."));
    }
    let scale = all.eigenvalues.iter().fold(0.0_f64, |s, v| s.max(v.abs()));
    let zero_tol = 128.0 * Real::EPSILON * (n as Real) * scale;
    if let Some(&value) = all.eigenvalues.iter().find(|&&v| v < -zero_tol) {
        return Err(invalid(&format!(
            "Modes: negative λ {value}; indefinite K, possible instability. This is not a rigid mode (tolerance {zero_tol})."
        )));
    }
    loop {
        let last = all.eigenvalues[count - 1].max(0.0);
        let sigma = if scale == 0.0 {
            1e-7
        } else {
            (last * (1.0 + 1e-7)).max(last + 16.0 * zero_tol)
        };
        finite(&[sigma, zero_tol])?;
        let found = count_with_valid_mass(backend, k, m, sigma, check)?;
        if found == count {
            break;
        }
        // The spectrum itself must have the equals that the inertia counts.
        let equals = found > count && all.eigenvalues.get(found - 1).is_some_and(|&v| v < sigma);
        if !(equals && matches!(wanted, ModeCount::WithEquals(_))) {
            return Err(missing_modes(sigma, found, count));
        }
        count = found;
    }
    // Reapplies the backend normalization contract before selecting.
    let all = crate::reference::normalize_modes_with_check(all.eigenvalues, all.vectors, m, check)?;
    let mut eigenvalues = crate::alloc_vec(count, 0.0)?;
    let mut vectors = DMat::zeros(n, count)?;
    let mut rigid_mode_count = 0;
    for (col, eigenvalue) in eigenvalues.iter_mut().enumerate() {
        check()?;
        if all.eigenvalues[col].abs() <= zero_tol {
            rigid_mode_count += 1;
        } else {
            *eigenvalue = all.eigenvalues[col];
        }
        for row in 0..n {
            vectors.values[row * count + col] = all.vectors.values()[row * n + col];
        }
    }
    Ok(LowestModes {
        eigenvalues,
        vectors,
        rigid_mode_count,
    })
}

/// Dense path of [`LinAlgBackend::lowest_load_factors_with_check`].
///
/// Solves `Bφ=μKφ`, whose metric K is the definite matrix, and keeps `λ=1/μ` for
/// the largest μ. A direction without geometric stiffness gives μ=0, not an error.
pub(crate) fn lowest_load_factors<B: LinAlgBackend + ?Sized>(
    backend: &mut B,
    k: &SymMatrix,
    b: &SymMatrix,
    count: usize,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Option<LowestModes>> {
    check()?;
    let n = k.order();
    size(n, b.order())?;
    match backend.symmetric_inertia_with_check(k, check) {
        Ok(inertia) if inertia == (n, 0, 0) => {}
        Ok(_) => return Ok(None),
        Err(error) if error.code == "ENG-E-0006" => return Ok(None),
        Err(error) => return Err(error),
    }
    let all = backend.generalized_eigen_with_check(b, k, check)?;
    if all.eigenvalues.len() != n || all.vectors.rows() != n || all.vectors.cols() != n {
        return Err(incomplete(
            "MISSING MODES: backend did not return the complete dense spectrum.",
        ));
    }
    let scale = all.eigenvalues.iter().fold(0.0_f64, |s, v| s.max(v.abs()));
    let zero_tol = 128.0 * Real::EPSILON * (n as Real) * scale;
    let positive = all.eigenvalues.iter().filter(|&&v| v > zero_tol).count();
    if positive < count {
        return Err(invalid(&format!(
            "Load factors: {count} requested, but only {positive} are positive."
        ))
        .with("limit", "buckling_factors")
        .with("requested_modes", count)
        .with("positive_factors", positive));
    }
    // The factors equal to the last one, and one more when it exists, place the Sturm cut
    // away from the group.
    let value = |mode: usize| all.eigenvalues[n - 1 - mode];
    let mut taken = positive.min(count + 1);
    while count > 0 && taken < positive && value(taken - 1) > value(count - 1) * (1.0 - 1e-6) {
        taken += 1;
    }
    let mut start = DMat::zeros(n, taken)?;
    for row in 0..n {
        for mode in 0..taken {
            start.values[row * taken + mode] = all.vectors.values()[row * n + n - 1 - mode];
        }
    }
    let factor = backend.factorize_with_check(k, check)?;
    let (mut eigenvalues, shapes) = refine_load_factors(factor.as_ref(), b, start, check)?;
    if count > 0 {
        let gap = |at: &usize| eigenvalues[*at] > eigenvalues[*at - 1] * (1.0 + 2e-7);
        let end = (count..taken).find(gap).unwrap_or(taken);
        let last = eigenvalues[end - 1];
        let sigma = match eigenvalues.get(end) {
            Some(&next) => last + 0.5 * (next - last),
            None => 2.0 * last,
        };
        let found = count_with_valid_mass(backend, k, b, sigma, check)?;
        if found != end {
            return Err(missing_modes(sigma, found, end));
        }
    }
    eigenvalues.truncate(count);
    let mut vectors = DMat::zeros(n, count)?;
    for row in 0..n {
        let from = row * taken;
        vectors.values[row * count..(row + 1) * count]
            .copy_from_slice(&shapes.values()[from..from + count]);
    }
    Ok(Some(LowestModes {
        eigenvalues,
        vectors,
        rigid_mode_count: 0,
    }))
}

/// Two steps of subspace iteration with `K⁻¹B` on approximate shapes, as columns.
///
/// The K inner product cancels large terms, so it loses the digits that separate K
/// from its softest mode. Here K only enters through its solve, and each value is a
/// quotient in B, `(Bφ)ᵀK⁻¹(Bφ)/φᵀBφ`, whose error is quadratic in that of φ.
/// Returns ascending `λ` and shapes with `φᵢᵀBφⱼ=δᵢⱼ`, whose dominant component
/// among the nonzero rows of B is positive, the last one on ties.
pub(crate) fn refine_load_factors(
    factor: &dyn SymFactorization,
    b: &SymMatrix,
    mut shapes: DMat,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<(Vec<Real>, DMat)> {
    let (n, count) = (shapes.rows(), shapes.cols());
    let mut eigenvalues = crate::alloc_vec(count, 0.0)?;
    if count == 0 {
        return Ok((eigenvalues, shapes));
    }
    // Lower triangle of the projection aᵀc, mirrored.
    let project = |a: &DMat, c: &DMat| -> EResult<SymMatrix> {
        let mut out = DMat::zeros(count, count)?;
        for i in 0..count {
            for j in 0..=i {
                let sum = (0..n).fold(0.0, |sum, row| {
                    sum + a.values()[row * count + i] * c.values()[row * count + j]
                });
                out.values[i * count + j] = sum;
                out.values[j * count + i] = sum;
            }
        }
        finite(&out.values)?;
        SymMatrix::new(out)
    };
    for _ in 0..2 {
        check()?;
        let loads = columns_product(b, &shapes)?;
        let solved = factor.solve_with_check(&loads, check)?;
        let small = crate::ReferenceBackend.generalized_eigen_with_check(
            &project(&loads, &solved)?,
            &project(&loads, &shapes)?,
            check,
        )?;
        for row in 0..n {
            for mode in 0..count {
                let at = count - 1 - mode;
                shapes.values[row * count + mode] = (0..count).fold(0.0, |sum, j| {
                    sum + solved.values()[row * count + j] * small.vectors.values()[j * count + at]
                });
            }
        }
        for (mode, value) in eigenvalues.iter_mut().enumerate() {
            *value = 1.0 / small.eigenvalues[count - 1 - mode];
        }
    }
    finite(&eigenvalues)?;
    let loads = columns_product(b, &shapes)?;
    let loaded = match b.lower() {
        Some(lower) => crate::sparse_modes::nonzero_rows(lower),
        None => (0..n).collect(),
    };
    for mode in 0..count {
        let at = |row: usize| row * count + mode;
        let norm = (0..n).fold(0.0, |sum, row| {
            sum + shapes.values[at(row)] * loads.values()[at(row)]
        });
        let dominant = loaded.iter().fold(0.0_f64, |best, &row| {
            let value = shapes.values[at(row)];
            if value.abs() >= best.abs() {
                value
            } else {
                best
            }
        });
        let root = engine_core::math::sqrt(norm);
        let divisor = if dominant < 0.0 { -root } else { root };
        for row in 0..n {
            shapes.values[at(row)] /= divisor;
        }
    }
    finite(&shapes.values)?;
    Ok((eigenvalues, shapes))
}

fn columns_product(b: &SymMatrix, x: &DMat) -> EResult<DMat> {
    let (n, count) = (x.rows(), x.cols());
    let mut out = DMat::zeros(n, count)?;
    let mut add = |i: usize, j: usize, value: Real| {
        for c in 0..count {
            out.values[i * count + c] += value * x.values()[j * count + c];
        }
    };
    match b.lower() {
        Some(lower) => {
            for i in 0..n {
                for (j, value) in row(lower, i) {
                    add(i, j, value);
                    if i != j {
                        add(j, i, value);
                    }
                }
            }
        }
        None => {
            let values = b.try_dense()?.values();
            for i in 0..n {
                for j in 0..n {
                    add(i, j, values[i * n + j]);
                }
            }
        }
    }
    finite(&out.values)?;
    Ok(out)
}
