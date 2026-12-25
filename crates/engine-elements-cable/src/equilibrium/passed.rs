//! Whether load control left the path between two of its points.
use super::path::recoverable;
use super::{follow_arc, ArcLength, Newton, Point, Problem, Start};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_linalg::LinAlgBackend;

/// Steps along the arc for the distance between the two points.
const PARTS: Real = 8.0;
/// Steps before it gives up.
const MAX_STEPS: usize = 200;

/// Whether a limit or a bifurcation point lies on the path from `from` before the load factor of
/// `to`, two equilibria that [`follow_loads`](super::follow_loads) gives in a row. If so, the
/// structure jumps, or may leave the path, on its way to `to`.
///
/// It follows the arc from `from`, so it costs tens of solutions. `None` if the arc does not
/// reach that load factor. As in [`follow_arc`], two eigenvalues that cross zero in opposite
/// senses within one step are not noticed.
pub fn passes_critical<P: Problem + ?Sized, B: LinAlgBackend>(
    problem: &P,
    backend: &mut B,
    from: &Point,
    to: &Point,
    options: &Newton,
) -> EResult<Option<bool>> {
    let moved = from.displacements.iter().zip(&to.displacements);
    let moved: Real = moved.map(|(a, b)| (b - a) * (b - a)).sum();
    let target = to.load_factor;
    if moved == 0.0 || target == from.load_factor {
        return Ok(Some(false));
    }
    let rises = target > from.load_factor;
    let step = math::sqrt(moved) / PARTS;
    let arc = ArcLength {
        start: if rises {
            Start::Loading
        } else {
            Start::Unloading
        },
        step,
        max_step: step,
        steps: MAX_STEPS,
        load_range: if rises {
            [Real::NEG_INFINITY, target]
        } else {
            [target, Real::INFINITY]
        },
    };
    let start = (from.displacements.as_slice(), from.load_factor);
    let path = match follow_arc(problem, backend, start, &arc, options) {
        Ok(path) => path,
        Err(error) if recoverable(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    let reached = |factor: Real| {
        if rises {
            factor >= target
        } else {
            factor <= target
        }
    };
    if let Some(first) = path.critical.first() {
        // The last step may find one after the target.
        return Ok(Some(!reached(first.point.load_factor)));
    }
    let last = path.points.last().map(|p| p.load_factor);
    Ok(last.is_some_and(reached).then_some(false))
}
