//! Limit and bifurcation points within one step of the path.
use super::correct::{correct, nearly_exact, stiffness_size, Hold, Solved};
use super::{Newton, Point, Problem};
use crate::vector::dot;
use engine_core::math;
use engine_core::{EResult, Real};
use engine_linalg::LinAlgBackend;

/// Length of path, over that of the step, in which a critical point is enclosed.
const ENCLOSED: Real = 1e-10;

/// What happens at a critical point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CriticalKind {
    /// The load factor turns: under dead load the structure jumps.
    Limit,
    /// Another path crosses this one, on which the load factor goes on.
    Bifurcation,
}

/// State whose tangent is singular.
#[derive(Clone, Debug, PartialEq)]
pub struct Critical {
    /// What it is.
    pub kind: CriticalKind,
    /// The state.
    pub point: Point,
    /// Displacements that need no force there, of unit norm. The sign is arbitrary. With
    /// several eigenvalues at once, one of their modes.
    pub mode: Vec<Real>,
    /// Eigenvalues that change sign there.
    pub multiplicity: usize,
}

/// Step whose critical points are sought: from a point, along its tangent.
pub(super) struct Step<'a> {
    pub from: &'a Point,
    pub tangent: &'a [Real],
    pub length: Real,
    /// Change of the load factor per unit of path at the start.
    pub load_rate: Real,
}

/// Place within the step.
#[derive(Clone)]
struct Mark {
    length: Real,
    point: Point,
    /// Whether the load factor increases along the path.
    rises: bool,
    /// Eigenvalue of least magnitude, and its mode.
    value: Real,
    mode: Vec<Real>,
}

/// Finds them all, in order.
pub(super) fn locate<P: Problem + ?Sized, B: LinAlgBackend>(
    problem: &P,
    backend: &mut B,
    step: &Step<'_>,
    end: &Solved,
    options: &Newton,
) -> EResult<Vec<Critical>> {
    let first = mark(
        problem,
        backend,
        step,
        0.0,
        step.from.clone(),
        step.load_rate > 0.0,
    )?;
    let last = mark(
        problem,
        backend,
        step,
        step.length,
        end.point.clone(),
        rises(end, step.tangent).unwrap_or(first.rises),
    )?;
    let mut found = Vec::new();
    let mut pending = vec![(first, last)];
    // The nearest interval is on top, so that they come out in order.
    while let Some((mut low, mut high)) = pending.pop() {
        let mut turn = false;
        loop {
            let change = low.point.negative.abs_diff(high.point.negative);
            if change == 0 {
                break;
            }
            let width = high.length - low.length;
            let size = stiffness_size(
                &problem
                    .evaluate(&high.point.displacements, high.point.load_factor)?
                    .tangent,
            )?;
            let near = if low.value.abs() < high.value.abs() {
                &low
            } else {
                &high
            };
            if width <= ENCLOSED * step.length || (change == 1 && near.value.abs() <= 1e-13 * size)
            {
                found.push(critical(near, change, low.rises != high.rises));
                break;
            }
            // Secant of the eigenvalue that crosses, and every other time the middle.
            turn = !turn;
            let mut length = low.length + width / 2.0;
            if turn && change == 1 && low.value * high.value < 0.0 {
                let part = low.value / (low.value - high.value);
                length = low.length + width * part.clamp(1e-3, 0.999);
            }
            // The end keeps its place in the path if the point between cannot be solved.
            let Some(between) = solve(problem, backend, step, length, options, &low, &high)? else {
                found.push(critical(near, change, low.rises != high.rises));
                break;
            };
            if between.point.zero > 0 {
                found.push(critical(&between, change, low.rises != high.rises));
                break;
            }
            let below = low.point.negative != between.point.negative;
            let above = high.point.negative != between.point.negative;
            if below && above {
                pending.push((between.clone(), high));
                high = between;
            } else if below {
                high = between;
            } else {
                low = between;
            }
        }
    }
    Ok(found)
}

fn critical(mark: &Mark, multiplicity: usize, turns: bool) -> Critical {
    Critical {
        kind: if turns {
            CriticalKind::Limit
        } else {
            CriticalKind::Bifurcation
        },
        point: mark.point.clone(),
        mode: mark.mode.clone(),
        multiplicity,
    }
}

fn rises(solved: &Solved, tangent: &[Real]) -> Option<bool> {
    solved.rate.as_ref().map(|rate| dot(rate, tangent) > 0.0)
}

fn solve<P: Problem + ?Sized, B: LinAlgBackend>(
    problem: &P,
    backend: &mut B,
    step: &Step<'_>,
    length: Real,
    options: &Newton,
    low: &Mark,
    high: &Mark,
) -> EResult<Option<Mark>> {
    let part = (length - low.length) / (high.length - low.length);
    let blend = |a: Real, b: Real| a + part * (b - a);
    let guess = low.point.displacements.iter();
    let guess = guess
        .zip(&high.point.displacements)
        .map(|(a, b)| blend(*a, *b))
        .collect();
    let factor = blend(low.point.load_factor, high.point.load_factor);
    let hold = Hold::Plane {
        normal: step.tangent,
        from: &step.from.displacements,
        distance: length,
    };
    let Ok(solved) = correct(problem, backend, (guess, factor), &hold, options) else {
        return Ok(None);
    };
    let up = rises(&solved, step.tangent).unwrap_or(low.rises);
    mark(problem, backend, step, length, solved.point, up).map(Some)
}

/// Adds the eigenvalue nearest to zero, by inverse iteration.
fn mark<P: Problem + ?Sized, B: LinAlgBackend>(
    problem: &P,
    backend: &mut B,
    step: &Step<'_>,
    length: Real,
    point: Point,
    rises: bool,
) -> EResult<Mark> {
    let at = problem.evaluate(&point.displacements, point.load_factor)?;
    let factor = nearly_exact(backend, &at.tangent)?;
    // A start without symmetry, so that no mode is missing from it.
    let mut mode: Vec<Real> = (0..step.tangent.len())
        .map(|i| 1.0 + math::sin(1.0 + 2.3 * i as Real))
        .collect();
    normalize(&mut mode);
    let mut value: Real = 0.0;
    for _ in 0..60 {
        let [mut next] = factor.solve([&mode])?;
        let inverse = dot(&next, &mode);
        normalize(&mut next);
        let before = value;
        value = 1.0 / inverse;
        mode = next;
        if (value - before).abs() <= 1e-10 * value.abs() {
            break;
        }
    }
    Ok(Mark {
        length,
        point,
        rises,
        value,
        mode,
    })
}

fn normalize(values: &mut [Real]) {
    let greatest = crate::vector::greatest(values);
    if greatest > 0.0 {
        values.iter_mut().for_each(|v| *v /= greatest);
        let size = math::sqrt(dot(values, values));
        values.iter_mut().for_each(|v| *v /= size);
    }
}
