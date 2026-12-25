//! Integrals over polygons, whole or cut by a line.
use engine_core::Real;

pub(super) type Point = [Real; 2];

/// Solid piece of a profile, counterclockwise.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Region {
    pub points: Vec<Point>,
    /// Plate that it belongs to.
    pub plate: usize,
}

impl Region {
    pub fn new(mut points: Vec<Point>, plate: usize) -> Self {
        if integral(&points, 0, |_| [1.0])[0] < 0.0 {
            points.reverse();
        }
        Self { points, plate }
    }
}

pub(super) fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

pub(super) fn dot(a: Point, b: Point) -> Real {
    a[0] * b[0] + a[1] * b[1]
}

pub(super) fn cross(a: Point, b: Point) -> Real {
    a[0] * b[1] - a[1] * b[0]
}

/// Point at a share of the way from one to another.
pub(super) fn between(a: Point, b: Point, share: Real) -> Point {
    [a[0] + share * (b[0] - a[0]), a[1] + share * (b[1] - a[1])]
}

/// Integral of homogeneous polynomials of one degree, up to 3. Exact: each side and the origin
/// make a triangle, along whose rays the polynomial is a power.
pub(super) fn integral<const N: usize>(
    points: &[Point],
    degree: i32,
    f: impl Fn(Point) -> [Real; N],
) -> [Real; N] {
    const PLACE: Real = 0.211_324_865_405_187_13;
    let mut sum = [0.0; N];
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        let weight = cross(*a, *b) / Real::from(degree + 2) / 2.0;
        for share in [PLACE, 1.0 - PLACE] {
            for (sum, value) in sum.iter_mut().zip(f(between(*a, *b, share))) {
                *sum += weight * value;
            }
        }
    }
    sum
}

/// Part of a polygon where `a + b·p` is positive.
pub(super) fn positive_part(points: &[Point], a: Real, b: Point) -> Vec<Point> {
    let mut kept = Vec::with_capacity(points.len() + 2);
    for (p, q) in points.iter().zip(points.iter().cycle().skip(1)) {
        let (from, to) = (a + dot(b, *p), a + dot(b, *q));
        if from >= 0.0 {
            kept.push(*p);
        }
        if (from > 0.0 && to < 0.0) || (from < 0.0 && to > 0.0) {
            kept.push(between(*p, *q, from / (from - to)));
        }
    }
    kept
}
