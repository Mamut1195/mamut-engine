//! Division of an area into cells with their exact area and centroid.

use crate::{finite, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};
use std::f64::consts::TAU;

/// Most cells that one area may give.
const MAX_CELLS: usize = 100_000;

/// Piece of an area: what it measures and where its centroid is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    /// Area, m².
    pub area: Real,
    /// Centroid `[y, z]`, m.
    pub center: [Real; 2],
}

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

/// Cells of a polygon with holes, cut by a grid of `counts` columns along y and rows along z
/// over its bounding box.
///
/// Every cell keeps the exact area and centroid of the part of the polygon inside it, so the
/// area and the static moments of the whole are exact with any grid, and the inertia only
/// lacks that of each cell about its own centroid. The outline may be concave and go either
/// way round; its sides must not cross, and the holes must be inside it.
///
/// # Errors
/// `ENG-E-0010` for fewer than three corners, no area, holes larger than the outline, or a
/// grid without cells or with more than 100 000; `ENG-E-0008` for values that are not finite.
///
/// ```
/// use engine_laws::section::polygon;
/// // An L of 0.6 × 0.6 m and 0.2 m of thickness.
/// let l = [[0.0, 0.0], [0.6, 0.0], [0.6, 0.2], [0.2, 0.2], [0.2, 0.6], [0.0, 0.6]];
/// let cells = polygon(&l, &[], [7, 7])?;
/// let area: f64 = cells.iter().map(|c| c.area).sum();
/// assert!((area - 0.2).abs() < 1e-15);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
pub fn polygon(
    outline: &[[Real; 2]],
    holes: &[Vec<[Real; 2]>],
    counts: [usize; 2],
) -> EResult<Vec<Cell>> {
    for path in std::iter::once(outline).chain(holes.iter().map(Vec::as_slice)) {
        for value in path.as_flattened() {
            finite(*value, "Corner (m)")?;
        }
        if path.len() < 3 || moments(path)[0] == 0.0 {
            return Err(invalid(
                "Section polygon: every path needs three corners or more and some area.",
            ));
        }
    }
    let cells = counts[0].saturating_mul(counts[1]);
    if cells == 0 || cells > MAX_CELLS {
        return Err(invalid(
            "Section polygon: the grid needs from 1 to 100000 cells.",
        ));
    }
    let bound = |axis: usize, pick: fn(Real, Real) -> Real| {
        let values = outline.iter().map(|p| p[axis]);
        values.reduce(pick).unwrap_or_default()
    };
    let low = [bound(0, Real::min), bound(1, Real::min)];
    let high = [bound(0, Real::max), bound(1, Real::max)];
    let line = |axis: usize, i: usize| {
        let part = i as Real / counts[axis] as Real;
        low[axis] * (1.0 - part) + high[axis] * part
    };
    let whole = moments(outline)[0].abs();
    let mut out = Vec::new();
    for column in 0..counts[0] {
        let sides = [line(0, column), line(0, column + 1)];
        let slice = |path: &[[Real; 2]]| cut(&cut(path, 0, sides[0], 1.0), 0, sides[1], -1.0);
        let strip = slice(outline);
        let empty: Vec<_> = holes.iter().map(|hole| slice(hole)).collect();
        for row in 0..counts[1] {
            let ends = [line(1, row), line(1, row + 1)];
            let part = |strip: &[[Real; 2]], path: &[[Real; 2]]| {
                let cell = cut(&cut(strip, 1, ends[0], 1.0), 1, ends[1], -1.0);
                // Counterclockwise or not, an outline adds area and a hole takes it away.
                moments(&cell).map(|m| m * moments(path)[0].signum())
            };
            let mut sum = part(&strip, outline);
            for (strip, hole) in empty.iter().zip(holes) {
                for (sum, value) in sum.iter_mut().zip(part(strip, hole)) {
                    *sum -= value;
                }
            }
            // Slivers left by the rounding of the cuts.
            if sum[0] > 1e-12 * whole {
                out.push(Cell {
                    area: sum[0],
                    center: [sum[1] / sum[0], sum[2] / sum[0]],
                });
            }
        }
    }
    let hollow: Real = holes.iter().map(|hole| moments(hole)[0].abs()).sum();
    let found: Real = out.iter().map(|cell| cell.area).sum();
    if out.is_empty() || (found - (whole - hollow)).abs() > 1e-9 * whole {
        return Err(invalid(
            "Section polygon: the holes must be inside the outline, apart from each other, and leave some area.",
        ));
    }
    Ok(out)
}

/// Cells of a circle of `radius`, in `rings` of equal thickness and `sectors` equal angles.
/// Errors as in [`ring`].
pub fn circle(center: [Real; 2], radius: Real, rings: usize, sectors: usize) -> EResult<Vec<Cell>> {
    ring(center, [0.0, radius], rings, sectors)
}

/// Cells of a ring between two radii, in `rings` of equal thickness and `sectors` equal angles
/// from +y. Each cell has its exact area and centroid.
///
/// # Errors
/// `ENG-E-0010` for radii out of order, fewer than three sectors, no rings, or more than
/// 100 000 cells; `ENG-E-0008` for values that are not finite.
pub fn ring(
    center: [Real; 2],
    [inner, outer]: [Real; 2],
    rings: usize,
    sectors: usize,
) -> EResult<Vec<Cell>> {
    for value in [center[0], center[1], inner] {
        finite(value, "Circle (m)")?;
    }
    positive(outer, "Outer radius (m)")?;
    if inner < 0.0 || inner >= outer {
        return Err(invalid(
            "Section ring: the inner radius goes from 0 to less than the outer one.",
        ));
    }
    let count = rings.saturating_mul(sectors);
    if rings == 0 || sectors < 3 || count > MAX_CELLS {
        return Err(invalid(
            "Section ring: it needs one ring and three sectors or more, and up to 100000 cells.",
        ));
    }
    let half = TAU / sectors as Real / 2.0;
    let mut out = Vec::with_capacity(count);
    for i in 0..rings {
        let radius = |i: usize| inner + (outer - inner) * (i as Real / rings as Real);
        let (a, b) = (radius(i), radius(i + 1));
        let area = half * (b * b - a * a);
        let arm = 2.0 / 3.0 * (math::sin(half) / half) * (b * b * b - a * a * a) / (b * b - a * a);
        for j in 0..sectors {
            let angle = (2 * j + 1) as Real * half;
            out.push(Cell {
                area,
                center: [
                    center[0] + arm * math::cos(angle),
                    center[1] + arm * math::sin(angle),
                ],
            });
        }
    }
    Ok(out)
}

/// Part of a path where `side · (p[axis] − at) ≥ 0`. A concave path may return along the cut,
/// where it encloses nothing.
fn cut(path: &[[Real; 2]], axis: usize, at: Real, side: Real) -> Vec<[Real; 2]> {
    let mut out = Vec::with_capacity(path.len() + 4);
    let mut from = match path.last() {
        Some(last) => *last,
        None => return out,
    };
    for &to in path {
        let (a, b) = (side * (from[axis] - at), side * (to[axis] - at));
        if (a < 0.0) != (b < 0.0) {
            let part = a / (a - b);
            let mut point = [0, 1].map(|k| from[k] + part * (to[k] - from[k]));
            point[axis] = at;
            out.push(point);
        }
        if b >= 0.0 {
            out.push(to);
        }
        from = to;
    }
    out
}

/// Signed area and its first moments about both axes.
fn moments(path: &[[Real; 2]]) -> [Real; 3] {
    let Some(&base) = path.first() else {
        return [0.0; 3];
    };
    // From one corner, so that a section far from the axis loses no digits.
    let mut sum = [0.0; 3];
    for pair in path.windows(2) {
        let [a, b] = [0, 1].map(|i| [pair[i][0] - base[0], pair[i][1] - base[1]]);
        let twice = a[0] * b[1] - a[1] * b[0];
        sum[0] += twice / 2.0;
        sum[1] += twice * (a[0] + b[0]) / 6.0;
        sum[2] += twice * (a[1] + b[1]) / 6.0;
    }
    [sum[0], sum[1] + sum[0] * base[0], sum[2] + sum[0] * base[1]]
}
