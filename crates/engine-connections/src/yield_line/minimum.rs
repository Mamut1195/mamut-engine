//! Dimensions that give the least of a function.
use crate::{finite, invalid};
use engine_core::{EResult, Real};

/// Points per dimension of the first grid.
const GRID: usize = 7;
/// Points of that grid at most.
const MOST: usize = 20_000;
/// Grid points from which the search goes down.
const STARTS: usize = 4;

/// Least value of `f` inside some bounds, and where it is.
///
/// A grid finds the best starts. From them, steps along each dimension shrink until they are
/// lost in rounding. It can miss a narrow minimum, and with yield lines the result is always
/// above the true one, never below. An error of `f` discards the point.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for no dimensions, more than five, or bounds out of order, and
/// the last error of `f` when it fails everywhere.
pub fn least(
    bounds: &[[Real; 2]],
    mut f: impl FnMut(&[Real]) -> EResult<Real>,
) -> EResult<(Vec<Real>, Real)> {
    if bounds.is_empty() || GRID.pow(bounds.len() as u32) > MOST {
        return Err(invalid("The search takes from one to five dimensions."));
    }
    for [low, high] in bounds {
        finite(*low, "lower bound")?;
        if finite(*high, "upper bound")? <= *low {
            return Err(invalid("Each upper bound must be above its lower bound."));
        }
    }
    let mut starts = Vec::new();
    let mut failure = None;
    for index in 0..GRID.pow(bounds.len() as u32) {
        let mut rest = index;
        let point: Vec<Real> = bounds
            .iter()
            .map(|[low, high]| {
                let i = rest % GRID;
                rest /= GRID;
                low + (high - low) * (i as Real + 0.5) / GRID as Real
            })
            .collect();
        match f(&point) {
            Ok(value) if value.is_finite() => starts.push((value, point)),
            Ok(_) => {}
            Err(error) => failure = Some(error),
        }
    }
    starts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best: Option<(Vec<Real>, Real)> = None;
    for (value, point) in starts.into_iter().take(STARTS) {
        let found = descend(bounds, &mut f, point, value);
        if best.as_ref().is_none_or(|b| found.1 < b.1) {
            best = Some(found);
        }
    }
    best.ok_or_else(|| failure.unwrap_or_else(|| invalid("The function has no finite value.")))
}

fn descend(
    bounds: &[[Real; 2]],
    f: &mut impl FnMut(&[Real]) -> EResult<Real>,
    mut point: Vec<Real>,
    mut value: Real,
) -> (Vec<Real>, Real) {
    let mut share = 0.5 / GRID as Real;
    while share > 1e-9 {
        let before = point.clone();
        let mut moved = false;
        for (i, [low, high]) in bounds.iter().enumerate() {
            for side in [-1.0, 1.0] {
                let old = point[i];
                point[i] = (old + side * share * (high - low)).clamp(*low, *high);
                match f(&point) {
                    Ok(v) if v < value => {
                        value = v;
                        moved = true;
                        break;
                    }
                    _ => point[i] = old,
                }
            }
        }
        if !moved {
            share /= 2.0;
            continue;
        }
        // The same move again, which follows valleys that no dimension is aligned with.
        let ahead: Vec<Real> = (0..point.len())
            .map(|i| (2.0 * point[i] - before[i]).clamp(bounds[i][0], bounds[i][1]))
            .collect();
        if let Ok(v) = f(&ahead) {
            if v < value {
                (point, value) = (ahead, v);
            }
        }
    }
    (point, value)
}
