//! Steps of each control, made smaller when they fail.
use super::correct::{correct, Hold, Solved};
use super::critical::{locate, Critical, Step};
use super::{Newton, Point, Problem};
use crate::vector::dot;
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};
use engine_linalg::LinAlgBackend;

/// Halvings of a step before the path ends.
const MAX_HALVINGS: u32 = 10;
/// Least cosine between the tangents at both ends of a step along the arc.
const MIN_COSINE: Real = 0.8;

/// States in the order of the path.
#[derive(Clone, Debug)]
pub struct Path {
    /// From the start, already in equilibrium, to the last one reached.
    pub points: Vec<Point>,
    /// Limit and bifurcation points; only those of [`follow_arc`].
    pub critical: Vec<Critical>,
    /// Why the path ends before what was asked.
    pub stopped: Option<EngineError>,
}

/// Displacements that one unknown visits.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplacementTargets {
    /// The unknown.
    pub unknown: usize,
    /// Its displacements in order, m.
    pub targets: Vec<Real>,
}

/// Where an arc sets off.
#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    /// With the load factor increasing.
    Loading,
    /// With the load factor decreasing.
    Unloading,
    /// Along these displacements, of any norm: the [`Critical::mode`] at a bifurcation, or its
    /// opposite, to take the path that crosses there.
    Along(Vec<Real>),
}

/// Steps along the path.
#[derive(Clone, Debug, PartialEq)]
pub struct ArcLength {
    /// Where it sets off.
    pub start: Start,
    /// First step: norm of the increment of all the displacements, m.
    pub step: Real,
    /// Greatest step, m. Steps shrink where the path bends and grow back.
    pub max_step: Real,
    /// Number of steps.
    pub steps: usize,
    /// The path ends at the first point whose load factor is outside this range.
    pub load_range: [Real; 2],
}

fn check<P: Problem + ?Sized>(problem: &P, from: &[Real], options: &Newton) -> EResult<()> {
    options.check()?;
    if problem.order() == 0 {
        return Err(invalid("Equilibrium: nothing is free to move."));
    }
    if from.len() != problem.order() {
        return Err(invalid(format!(
            "Equilibrium: {} displacements were given to start and the problem has {}.",
            from.len(),
            problem.order()
        )));
    }
    for &value in from {
        finite(value, "Displacement to start (m)")?;
    }
    Ok(())
}

/// A failure that a smaller step may avoid.
pub(super) fn recoverable(error: &EngineError) -> bool {
    matches!(
        error.code,
        "ENG-E-0006" | "ENG-E-0007" | "ENG-E-0008" | "ENG-E-0010"
    )
}

/// Equilibrium for each load factor in order, from the shape `from`, which need not be in
/// equilibrium. Past a limit point it goes to another stable state, without a warning;
/// [`passes_critical`](super::passes_critical) tells it.
///
/// [`Path::points`] has one point per factor reached. The data of the problem are checked, but
/// a factor that fails only stops the path; it is an error if it is the first one.
pub fn follow_loads<P: Problem + ?Sized, B: LinAlgBackend>(
    problem: &P,
    backend: &mut B,
    from: &[Real],
    factors: &[Real],
    options: &Newton,
) -> EResult<Path> {
    check(problem, from, options)?;
    for &factor in factors {
        finite(factor, "Load factor")?;
    }
    let Some((&first, rest)) = factors.split_first() else {
        return Err(invalid("Equilibrium: give at least one load factor."));
    };
    let solve = |backend: &mut B, u: &[Real], factor| {
        let start = (u.to_vec(), factor);
        correct(problem, backend, start, &Hold::Load, options).map(|s| s.point)
    };
    let mut points = vec![solve(backend, from, first)?];
    let mut stopped = None;
    for &target in rest {
        let mut last = points[points.len() - 1].clone();
        let failure = halve(|part| {
            let factor = last.load_factor + part * (target - last.load_factor);
            last = solve(backend, &last.displacements, factor)?;
            Ok(())
        })?;
        if failure.is_some() {
            stopped = failure;
            break;
        }
        last.load_factor = target;
        points.push(last);
    }
    Ok(Path {
        points,
        critical: Vec::new(),
        stopped,
    })
}

/// Moves to a target in parts: each call advances that part of what is left. Returns the error
/// if the parts become too small.
fn halve(mut advance: impl FnMut(Real) -> EResult<()>) -> EResult<Option<EngineError>> {
    let (mut left, mut size, mut halvings) = (1.0, 1.0, 0);
    while left > 0.0 {
        match advance(size / left) {
            // Powers of two subtract exactly.
            Ok(()) => {
                left -= size;
                // Doubles only where the longer part still ends exactly at the target.
                if halvings > 0 && left % (2.0 * size) == 0.0 {
                    size *= 2.0;
                    halvings -= 1;
                }
            }
            Err(error) if !recoverable(&error) => return Err(error),
            Err(error) if halvings == MAX_HALVINGS => return Ok(Some(error)),
            Err(_) => {
                size *= 0.5;
                halvings += 1;
            }
        }
    }
    Ok(None)
}

/// Equilibrium at each displacement of one unknown, with the load factor that holds it.
///
/// Starts from the equilibrium at `load_factor` near the shape `from`; that is the first point.
/// `ENG-E-0010` for an unknown that does not exist or an empty list.
pub fn follow_displacement<P: Problem + ?Sized, B: LinAlgBackend>(
    problem: &P,
    backend: &mut B,
    (from, load_factor): (&[Real], Real),
    control: &DisplacementTargets,
    options: &Newton,
) -> EResult<Path> {
    check(problem, from, options)?;
    finite(load_factor, "Load factor")?;
    if control.unknown >= problem.order() || control.targets.is_empty() {
        return Err(invalid(
            "Displacement control: give an unknown of the problem and at least one displacement.",
        ));
    }
    for &target in &control.targets {
        finite(target, "Controlled displacement (m)")?;
    }
    let mut normal = vec![0.0; problem.order()];
    normal[control.unknown] = 1.0;
    let mut points = vec![settle(problem, backend, from, load_factor, options)?.point];
    let mut stopped = None;
    for &target in &control.targets {
        let mut last = points[points.len() - 1].clone();
        let failure = halve(|part| {
            let hold = Hold::Plane {
                normal: &normal,
                from: &last.displacements,
                distance: part * (target - last.displacements[control.unknown]),
            };
            let start = (last.displacements.clone(), last.load_factor);
            last = correct(problem, backend, start, &hold, options)?.point;
            Ok(())
        })?;
        if failure.is_some() {
            stopped = failure;
            break;
        }
        points.push(last);
    }
    Ok(Path {
        points,
        critical: Vec::new(),
        stopped,
    })
}

/// Follows the path by its arc length, through limit points of load and of displacement, and
/// locates the critical points on the way.
///
/// Starts from the equilibrium at `load_factor` near the shape `from`; that is the first point.
/// Keep the steps small against the shape of the path: with long ones it may continue on
/// another path that passes nearby. `ENG-E-0010` for steps that are not positive.
pub fn follow_arc<P: Problem + ?Sized, B: LinAlgBackend>(
    problem: &P,
    backend: &mut B,
    (from, load_factor): (&[Real], Real),
    arc: &ArcLength,
    options: &Newton,
) -> EResult<Path> {
    check(problem, from, options)?;
    finite(load_factor, "Load factor")?;
    positive(arc.step, "Step along the path (m)")?;
    positive(arc.max_step, "Greatest step along the path (m)")?;
    if arc.load_range.iter().any(|v| v.is_nan()) || arc.load_range[0] >= arc.load_range[1] {
        return Err(invalid(
            "Arc length: the range of load factors must go from less to more.",
        ));
    }
    let mut at = settle(problem, backend, from, load_factor, options)?;
    let mut crossing = false;
    let mut tangent = match &arc.start {
        Start::Along(direction) => {
            check(problem, direction, options)?;
            crossing = true;
            unit(direction, 1.0)
        }
        start => {
            let sign = if *start == Start::Loading { 1.0 } else { -1.0 };
            at.rate.as_ref().and_then(|rate| unit(rate, sign))
        }
    }
    .ok_or_else(|| {
        EngineError::new(
            "ENG-E-0006",
            "Arc length: the start has no direction; the variable load moves nothing, or the \
             tangent is singular and needs a direction to set off along.",
        )
    })?;
    let mut path = Path {
        points: vec![at.point.clone()],
        critical: Vec::new(),
        stopped: None,
    };
    let least = arc.step.min(arc.max_step) * math::powi(0.5, MAX_HALVINGS as i32);
    let mut length = arc.step.min(arc.max_step);
    while path.points.len() <= arc.steps {
        // On a path that crosses, the load does not change at first.
        let load_rate = match (&at.rate, crossing) {
            (Some(rate), false) => load_rate(rate, &tangent),
            _ => 0.0,
        };
        let guess = at.point.displacements.iter().zip(&tangent);
        let guess = guess.map(|(u, t)| u + length * t).collect();
        let hold = Hold::Plane {
            normal: &tangent,
            from: &at.point.displacements,
            distance: length,
        };
        let start = (guess, at.point.load_factor + length * load_rate);
        let solved = correct(problem, backend, start, &hold, options).and_then(|next| {
            let ahead = direction(&next, &at.point, &tangent);
            // A path that crosses may bend at once.
            if !crossing && dot(&ahead, &tangent) < MIN_COSINE {
                return Err(EngineError::new(
                    "ENG-E-0007",
                    "Arc length: the path bends too much for this step.",
                ));
            }
            Ok((next, ahead))
        });
        let (next, ahead) = match solved {
            Ok(found) => found,
            Err(error) if !recoverable(&error) => return Err(error),
            Err(error) if length <= least => {
                path.stopped = Some(error);
                break;
            }
            Err(_) => {
                length *= 0.5;
                continue;
            }
        };
        if !crossing && next.point.negative != at.point.negative {
            let step = Step {
                from: &at.point,
                tangent: &tangent,
                length,
                load_rate,
            };
            path.critical
                .extend(locate(problem, backend, &step, &next, options)?);
        }
        // About four corrections per step.
        let used = next.point.residuals.len().max(2) as Real - 1.0;
        length = (length * math::sqrt(4.0 / used).clamp(0.5, 1.5)).min(arc.max_step);
        crossing = false;
        tangent = ahead;
        path.points.push(next.point.clone());
        at = next;
        let [low, high] = arc.load_range;
        if !(low..=high).contains(&at.point.load_factor) {
            break;
        }
    }
    Ok(path)
}

/// Equilibrium at a load factor. A start that already is in equilibrium stays there even if it
/// is unstable, as a point of another path; load control would leave it.
fn settle<P: Problem + ?Sized, B: LinAlgBackend>(
    problem: &P,
    backend: &mut B,
    from: &[Real],
    load_factor: Real,
    options: &Newton,
) -> EResult<Solved> {
    let at = problem.evaluate(from, load_factor)?;
    let small = crate::vector::greatest(&at.residual) <= 1e-6 * at.scale;
    let options = Newton {
        tolerance: if small {
            options.tolerance.max(1e-6)
        } else {
            options.tolerance
        },
        ..*options
    };
    correct(
        problem,
        backend,
        (from.to_vec(), load_factor),
        &Hold::Load,
        &options,
    )
}

fn unit(values: &[Real], sign: Real) -> Option<Vec<Real>> {
    let size = crate::vector::greatest(values);
    if size == 0.0 || !size.is_finite() {
        return None;
    }
    let scaled: Vec<Real> = values.iter().map(|v| v / size).collect();
    let norm = sign * math::sqrt(dot(&scaled, &scaled));
    Some(scaled.into_iter().map(|v| v / norm).collect())
}

/// Change of the load factor per unit of path along a unit tangent.
fn load_rate(rate: &[Real], tangent: &[Real]) -> Real {
    let along = dot(rate, tangent);
    if along == 0.0 {
        0.0
    } else {
        1.0 / along
    }
}

/// Unit tangent of the path at a new point, in the sense of the last one.
fn direction(next: &Solved, last: &Point, tangent: &[Real]) -> Vec<Real> {
    if let Some(rate) = &next.rate {
        let sign = if dot(rate, tangent) < 0.0 { -1.0 } else { 1.0 };
        if let Some(ahead) = unit(rate, sign) {
            return ahead;
        }
    }
    // Singular tangent: the chord of the step.
    let chord: Vec<Real> = (next.point.displacements.iter())
        .zip(&last.displacements)
        .map(|(a, b)| a - b)
        .collect();
    unit(&chord, 1.0).unwrap_or_else(|| tangent.to_vec())
}
