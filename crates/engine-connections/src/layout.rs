//! Sizes of a layout of bolts and welds: how near and how far they are from one another and from the
//! edges. What a code asks of them belongs to the caller.
use crate::model::{Axes, Point};
use crate::polygon::touch;
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};

/// Bolts, or points of welds, at most.
const MOST: usize = 5000;
/// Offset, over the size of the layout, up to which two bolts are in the same row.
const SAME: Real = 1e-9;

/// Side of a plate, or piece of a weld, between two points, m.
pub type Segment = [Point; 2];

/// A distance, and between which two things it is, by their places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    /// m.
    pub value: Real,
    /// Places of both.
    pub between: [usize; 2],
}

fn near(value: Real, a: usize, b: usize) -> Size {
    Size {
        value,
        between: [a.min(b), a.max(b)],
    }
}

fn length([a, b]: Segment) -> Real {
    math::hypot(b[0] - a[0], b[1] - a[1])
}

fn check(points: &[Point]) -> EResult<()> {
    for value in points.iter().flatten() {
        finite(*value, "point of a layout (m)")?;
    }
    if points.len() > MOST {
        return Err(invalid(format!(
            "A layout takes up to {MOST} bolts, and as many points of welds; divide it."
        )));
    }
    Ok(())
}

/// Distance between the two nearest bolts; `None` with fewer than two.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for too many bolts.
pub fn spacing(bolts: &[Point]) -> EResult<Option<Size>> {
    check(bolts)?;
    let mut order: Vec<usize> = (0..bolts.len()).collect();
    order.sort_by(|a, b| bolts[*a][0].total_cmp(&bolts[*b][0]).then(a.cmp(b)));
    let mut least: Option<Size> = None;
    for (k, i) in order.iter().enumerate() {
        for j in &order[k + 1..] {
            // Those that follow are farther along x.
            if least.is_some_and(|l| bolts[*j][0] - bolts[*i][0] >= l.value) {
                break;
            }
            let own = length([bolts[*i], bolts[*j]]);
            if least.is_none_or(|l| own < l.value) {
                least = Some(near(own, *i, *j));
            }
        }
    }
    Ok(least)
}

/// The least and the largest distance between neighbors of a row, for rows at an angle from x, rad;
/// `None` when no two bolts share a row.
///
/// # Errors
/// As [`spacing`].
pub fn row_gaps(bolts: &[Point], angle: Real) -> EResult<Option<[Size; 2]>> {
    check(bolts)?;
    let axes = Axes {
        origin: [0.0; 2],
        angle: -finite(angle, "angle of the rows (rad)")?,
    };
    let turned: Vec<Point> = bolts.iter().map(|p| axes.point(*p)).collect();
    let most = turned
        .iter()
        .flatten()
        .fold(0.0, |m: Real, v| m.max(v.abs()));
    let mut order: Vec<usize> = (0..bolts.len()).collect();
    order.sort_by(|a, b| turned[*a][1].total_cmp(&turned[*b][1]).then(a.cmp(b)));
    let mut found: Option<[Size; 2]> = None;
    let mut rest = order.as_mut_slice();
    while !rest.is_empty() {
        let first = turned[rest[0]][1];
        let count = rest
            .iter()
            .take_while(|i| turned[**i][1] - first <= SAME * most);
        let count = count.count();
        let (row, after) = rest.split_at_mut(count);
        row.sort_by(|a, b| turned[*a][0].total_cmp(&turned[*b][0]).then(a.cmp(b)));
        for pair in row.windows(2) {
            let own = near(turned[pair[1]][0] - turned[pair[0]][0], pair[0], pair[1]);
            let [least, most] = found.get_or_insert([own; 2]);
            if own.value < least.value {
                *least = own;
            }
            if own.value > most.value {
                *most = own;
            }
        }
        rest = after;
    }
    Ok(found)
}

fn from_point([x, y]: Point, [a, b]: Segment) -> Real {
    let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    let square = dx * dx + dy * dy;
    let along = if square > 0.0 {
        (((x - a[0]) * dx + (y - a[1]) * dy) / square).clamp(0.0, 1.0)
    } else {
        0.0
    };
    math::hypot(x - a[0] - along * dx, y - a[1] - along * dy)
}

/// From an edge to its nearest bolt, and the place of the bolt; `None` without bolts.
///
/// # Errors
/// As [`spacing`].
pub fn edge_distance(bolts: &[Point], edge: Segment) -> EResult<Option<(Real, usize)>> {
    check(bolts)?;
    check(&edge)?;
    let all = bolts.iter().enumerate();
    let all = all.map(|(i, p)| (from_point(*p, edge), i));
    Ok(all.min_by(|a, b| a.0.total_cmp(&b.0)))
}

fn between(a: Segment, b: Segment) -> Real {
    if touch((a[0], a[1]), (b[0], b[1])) {
        return 0.0;
    }
    let ends = a.map(|p| from_point(p, b));
    let others = b.map(|p| from_point(p, a));
    ends.into_iter()
        .chain(others)
        .fold(Real::INFINITY, Real::min)
}

/// Length of a weld along its points, m.
pub fn weld_length(path: &[Point]) -> Real {
    path.windows(2).map(|w| length([w[0], w[1]])).sum()
}

/// Clear distance between the lines of the two nearest welds, each one a path of points; `None`
/// with fewer than two.
///
/// # Errors
/// As [`spacing`], with the points of all the welds.
pub fn weld_spacing(welds: &[Vec<Point>]) -> EResult<Option<Size>> {
    let points: Vec<Point> = welds.iter().flatten().copied().collect();
    check(&points)?;
    let mut least: Option<Size> = None;
    for (i, one) in welds.iter().enumerate() {
        for (j, other) in welds.iter().enumerate().skip(i + 1) {
            for a in one.windows(2) {
                for b in other.windows(2) {
                    let own = between([a[0], a[1]], [b[0], b[1]]);
                    if least.is_none_or(|l| own < l.value) {
                        least = Some(near(own, i, j));
                    }
                }
            }
        }
    }
    Ok(least)
}

/// From an edge to the line of its nearest weld, and the place of the weld; `None` without welds.
///
/// # Errors
/// As [`weld_spacing`].
pub fn weld_edge_distance(welds: &[Vec<Point>], edge: Segment) -> EResult<Option<(Real, usize)>> {
    let points: Vec<Point> = welds.iter().flatten().copied().collect();
    check(&points)?;
    check(&edge)?;
    let of = |path: &Vec<Point>| {
        let pieces = path.windows(2).map(|w| between([w[0], w[1]], edge));
        pieces.fold(Real::INFINITY, Real::min)
    };
    let all = welds.iter().enumerate().map(|(i, w)| (of(w), i));
    Ok(all.min_by(|a, b| a.0.total_cmp(&b.0)))
}
