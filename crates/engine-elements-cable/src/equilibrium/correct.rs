//! One Newton solution, with the load factor held or on a plane.
use super::{Newton, Point, Problem};
use crate::vector::{dot, greatest};
use engine_core::{EResult, EngineError, Real};
use engine_linalg::{DMat, LinAlgBackend, SparseMatrix, SymFactorization, SymMatrix, Triplet};

/// Changes of length of one correction.
const MAX_CUTS: u32 = 12;

/// What a step imposes.
pub(super) enum Hold<'a> {
    Load,
    /// `normal · (u − from) = distance`.
    Plane {
        normal: &'a [Real],
        from: &'a [Real],
        distance: Real,
    },
}

/// Equilibrium and what the next step needs from it.
pub(super) struct Solved {
    pub point: Point,
    /// `K⁻¹ load`: change of the displacements per unit of load factor. `None` if singular.
    pub rate: Option<Vec<Real>>,
}

impl Solved {
    /// With the residuals of the iterations before.
    fn after(mut self, mut residuals: Vec<Real>) -> Self {
        residuals.append(&mut self.point.residuals);
        self.point.residuals = residuals;
        self
    }
}

/// Triangular factors of `K + shift I`.
pub(super) struct Factor {
    factors: Box<dyn SymFactorization>,
    pub negative: usize,
}

impl Factor {
    /// `None` if singular.
    pub fn new<B: LinAlgBackend>(
        backend: &mut B,
        tangent: &SymMatrix,
        shift: Real,
    ) -> EResult<Option<Self>> {
        let shifted;
        let matrix = if shift == 0.0 {
            tangent
        } else {
            shifted = add_diagonal(tangent, shift)?;
            &shifted
        };
        let factors = match backend.factorize(matrix) {
            Ok(factors) => factors,
            Err(error) if error.code == "ENG-E-0006" => return Ok(None),
            Err(error) => return Err(error),
        };
        let negative = match factors.info().inertia {
            Some((_, negative, _)) => negative,
            None => backend.symmetric_inertia(matrix)?.1,
        };
        Ok(Some(Self { factors, negative }))
    }

    pub fn solve<const N: usize>(&self, sides: [&[Real]; N]) -> EResult<[Vec<Real>; N]> {
        let n = sides.first().map_or(0, |s| s.len());
        let values = (0..n).flat_map(|i| sides.iter().map(move |s| s[i]));
        let mut x = DMat::new(n, N, values.collect())?;
        self.factors.solve_in_place(&mut x)?;
        Ok(std::array::from_fn(|c| {
            x.values().iter().skip(c).step_by(N).copied().collect()
        }))
    }
}

fn add_diagonal(tangent: &SymMatrix, shift: Real) -> EResult<SymMatrix> {
    let n = tangent.order();
    let mut entries = Vec::new();
    let mut push = |row, col, value| entries.push(Triplet { row, col, value });
    if let Some(lower) = tangent.lower() {
        for row in 0..n {
            for p in lower.row_offsets()[row]..lower.row_offsets()[row + 1] {
                push(row, lower.column_indices()[p], lower.values()[p]);
            }
        }
    } else {
        let dense = tangent.try_dense()?.values();
        for row in 0..n {
            for col in 0..=row {
                push(row, col, dense[row * n + col]);
            }
        }
    }
    for i in 0..n {
        push(i, i, shift);
    }
    SymMatrix::from_lower(SparseMatrix::from_triplets(n, n, &entries)?)
}

/// Greatest diagonal entry, the size of the stiffness.
pub(super) fn stiffness_size(tangent: &SymMatrix) -> EResult<Real> {
    let n = tangent.order();
    if let Some(lower) = tangent.lower() {
        let mut size: Real = 0.0;
        for row in 0..n {
            let last = lower.row_offsets()[row + 1];
            if last > lower.row_offsets()[row] && lower.column_indices()[last - 1] == row {
                size = size.max(lower.values()[last - 1].abs());
            }
        }
        return Ok(size);
    }
    let dense = tangent.try_dense()?.values();
    Ok((0..n).fold(0.0, |m, i| m.max(dense[i * n + i].abs())))
}

/// Factors of a tangent that may be singular, moved as little as rounding if it is.
pub(super) fn nearly_exact<B: LinAlgBackend>(
    backend: &mut B,
    tangent: &SymMatrix,
) -> EResult<Factor> {
    if let Some(factor) = Factor::new(backend, tangent, 0.0)? {
        return Ok(factor);
    }
    let size = stiffness_size(tangent)?;
    for shift in [1e-11, 1e-9, 1e-7] {
        if let Some(factor) = Factor::new(backend, tangent, shift * size)? {
            return Ok(factor);
        }
    }
    Err(EngineError::new(
        "ENG-E-0006",
        "Equilibrium: the structure has no stiffness; it is a mechanism without load to hold it.",
    ))
}

/// Factors of the tangent made positive definite, or an error if it is not and must be `exact`.
fn definite<B: LinAlgBackend>(
    backend: &mut B,
    tangent: &SymMatrix,
    exact: bool,
) -> EResult<Factor> {
    if let Some(factor) = Factor::new(backend, tangent, 0.0)? {
        if factor.negative == 0 {
            return Ok(factor);
        }
    }
    if exact {
        return Err(not_converged(0));
    }
    let size = stiffness_size(tangent)?;
    let mut shift = if size > 0.0 { 1e-3 * size } else { 1.0 };
    for _ in 0..12 {
        if let Some(factor) = Factor::new(backend, tangent, shift)? {
            if factor.negative == 0 {
                return Ok(factor);
            }
        }
        shift *= 5.0;
    }
    Err(EngineError::new(
        "ENG-E-0006",
        "Equilibrium: the tangent cannot be made positive definite.",
    ))
}

pub(super) fn not_converged(iterations: u32) -> EngineError {
    EngineError::new(
        "ENG-E-0007",
        format!("Equilibrium: none was found in {iterations} iterations; use smaller steps."),
    )
}

/// How far the corrections are trusted.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// Complete corrections while the tangent is positive definite. It gets through the turns
    /// of stiff parts, whose stretch grows and is then removed.
    Complete,
    /// Descent of the energy with a tangent made positive definite.
    Descent,
    /// The exact tangent, whatever its sign.
    Exact,
}

/// Steps of the first descent; each one after it has twice as many.
const DESCENT: u32 = 4;
/// Complete corrections tried after a descent.
const COMPLETE: u32 = 25;

/// Where an iteration ends.
enum Reached {
    Equilibrium(Solved),
    /// Displacements and load factor after all the steps, and the residuals on the way.
    Shape((Vec<Real>, Real), Vec<Real>),
}

/// Newton from `start`, a guess that need not satisfy what is held.
pub(super) fn correct<P: Problem + ?Sized, B: LinAlgBackend>(
    problem: &P,
    backend: &mut B,
    start: (Vec<Real>, Real),
    hold: &Hold<'_>,
    options: &Newton,
) -> EResult<Solved> {
    let most = options.max_iterations;
    if matches!(hold, Hold::Plane { .. }) {
        return match iterate(problem, backend, start, hold, options, (Way::Exact, most))? {
            Reached::Equilibrium(solved) => Ok(solved),
            Reached::Shape(..) => Err(not_converged(most)),
        };
    }
    // An error here is a tangent that is not positive definite, or a shape too far away.
    let first = (Way::Complete, most);
    if let Ok(Reached::Equilibrium(solved)) =
        iterate(problem, backend, start.clone(), hold, options, first)
    {
        return Ok(solved);
    }
    // The descent leads to where complete corrections work; alone, it advances little when stiff
    // parts turn.
    let (mut at, mut residuals) = (start, Vec::new());
    let (mut left, mut part) = (most, DESCENT);
    while left > 0 {
        let steps = part.min(left);
        match iterate(problem, backend, at, hold, options, (Way::Descent, steps))? {
            Reached::Equilibrium(solved) => return Ok(solved.after(residuals)),
            Reached::Shape(shape, own) => {
                at = shape;
                residuals.extend(own);
            }
        }
        left -= steps;
        part *= 2;
        let next = (Way::Complete, COMPLETE.min(most));
        if let Ok(Reached::Equilibrium(solved)) =
            iterate(problem, backend, at.clone(), hold, options, next)
        {
            return Ok(solved.after(residuals));
        }
    }
    Err(not_converged(most))
}

fn iterate<P: Problem + ?Sized, B: LinAlgBackend>(
    problem: &P,
    backend: &mut B,
    start: (Vec<Real>, Real),
    hold: &Hold<'_>,
    options: &Newton,
    (way, most): (Way, u32),
) -> EResult<Reached> {
    let (mut u, mut factor) = start;
    let mut at = problem.evaluate(&u, factor)?;
    let mut residuals = Vec::new();
    for iteration in 0..=most {
        let size = if at.scale > 0.0 { at.scale } else { 1.0 };
        let relative = greatest(&at.residual) / size;
        residuals.push(relative);
        let gap = match hold {
            Hold::Load => 0.0,
            Hold::Plane {
                normal,
                from,
                distance,
            } => {
                let moved: Real = (0..u.len()).map(|i| normal[i] * (u[i] - from[i])).sum();
                distance - moved
            }
        };
        let near = match hold {
            Hold::Load => true,
            Hold::Plane { distance, .. } => gap.abs() <= 1e-9 * distance.abs() + 1e-14,
        };
        if relative <= options.tolerance && near {
            let solved = finish(backend, &at, u, factor, residuals)?;
            return Ok(Reached::Equilibrium(solved));
        }
        if iteration == most {
            break;
        }

        let (direction, change) = match hold {
            Hold::Load => {
                let factors = definite(backend, &at.tangent, way == Way::Complete)?;
                let [direction] = factors.solve([&at.residual])?;
                (direction, 0.0)
            }
            Hold::Plane { normal, .. } => {
                let factors = nearly_exact(backend, &at.tangent)?;
                let [mut direction, by_load] = factors.solve([&at.residual, &at.load])?;
                let change = (gap - dot(normal, &direction)) / dot(normal, &by_load);
                if !change.is_finite() {
                    return Err(EngineError::new(
                        "ENG-E-0006",
                        "Equilibrium: the variable load does not move the controlled displacement.",
                    ));
                }
                for (d, l) in direction.iter_mut().zip(&by_load) {
                    *d += change * l;
                }
                (direction, change)
            }
        };

        // Work of the unbalanced forces on the correction. It falls from `begin` to zero where
        // the energy along the correction is least.
        let begin = dot(&direction, &at.residual).abs();
        let before = greatest(&at.residual);
        let (from, start) = (u.clone(), factor);
        let (mut part, mut low, mut high) = (1.0, (0.0, begin), None);
        for cut in 0..=MAX_CUTS {
            for ((u, from), d) in u.iter_mut().zip(&from).zip(&direction) {
                *u = from + part * d;
            }
            factor = start + part * change;
            let last = cut == MAX_CUTS;
            match problem.evaluate(&u, factor) {
                Ok(next) => at = next,
                Err(error) if last || way == Way::Complete => return Err(error),
                Err(_) => {
                    part *= 0.25;
                    continue;
                }
            }
            let after = dot(&direction, &at.residual);
            let small = greatest(&at.residual) <= options.tolerance * at.scale;
            let enough = match hold {
                Hold::Load => {
                    after.abs() <= 0.1 * begin || (part == 1.0 && after.abs() <= 0.9 * begin)
                }
                // Out of the path of least energy only a correction that grows is cut.
                Hold::Plane { .. } => {
                    part < 0.1 || iteration == 0 || greatest(&at.residual) <= 2.0 * before
                }
            };
            if way == Way::Complete || enough || small || last {
                break;
            }
            if matches!(hold, Hold::Plane { .. }) {
                part *= 0.5;
                continue;
            }
            if after < 0.0 {
                high = Some((part, after));
            } else {
                low = (part, after);
            }
            part = match high {
                Some((end, against)) => {
                    low.0 + (end - low.0) * (low.1 / (low.1 - against)).clamp(0.1, 0.9)
                }
                None => 2.0 * part,
            };
        }
    }
    // The next iteration evaluates this shape again.
    residuals.pop();
    Ok(Reached::Shape((u, factor), residuals))
}

fn finish<B: LinAlgBackend>(
    backend: &mut B,
    at: &super::Evaluation,
    displacements: Vec<Real>,
    load_factor: Real,
    residuals: Vec<Real>,
) -> EResult<Solved> {
    let (negative, zero, rate) = match Factor::new(backend, &at.tangent, 0.0)? {
        Some(factor) => {
            let [rate] = factor.solve([&at.load])?;
            (factor.negative, 0, Some(rate))
        }
        None => {
            let (_, negative, zero) = backend.symmetric_inertia(&at.tangent)?;
            (negative, zero, None)
        }
    };
    Ok(Solved {
        point: Point {
            load_factor,
            displacements,
            residuals,
            negative,
            zero,
        },
        rate,
    })
}
