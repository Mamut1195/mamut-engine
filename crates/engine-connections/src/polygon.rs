//! Integrals and lines over simple polygons.
use crate::model::Point;
use engine_core::Real;

pub(crate) fn sides(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    let next = points.iter().cycle().skip(1);
    points.iter().copied().zip(next.copied())
}

/// Twice the signed area of the triangle a, b, c.
fn turn(a: Point, b: Point, c: Point) -> Real {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Signed area; positive counterclockwise.
pub(crate) fn area(points: &[Point]) -> Real {
    sides(points)
        .map(|(a, b)| turn(points[0], a, b))
        .sum::<Real>()
        / 2.0
}

/// Whether the outline has no area, repeats a corner, folds back, or crosses itself.
pub(crate) fn sides_cross(points: &[Point]) -> bool {
    let size = points
        .iter()
        .flat_map(|p| [p[0] - points[0][0], p[1] - points[0][1]])
        .fold(0.0, |m: Real, v| m.max(v.abs()));
    if area(points).abs() <= 1e-12 * size * size {
        return true;
    }
    let all: Vec<_> = sides(points).collect();
    let n = all.len();
    (0..n).any(|i| {
        let (a, b) = all[i];
        let (_, c) = all[(i + 1) % n];
        let ahead = (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]);
        if a == b || (turn(a, b, c) == 0.0 && ahead < 0.0) {
            return true;
        }
        (i + 2..n).any(|j| !(i == 0 && j == n - 1) && touch(all[i], all[j]))
    })
}

pub(crate) fn touch((a, b): (Point, Point), (c, d): (Point, Point)) -> bool {
    let near = |i: usize| a[i].min(b[i]) <= c[i].max(d[i]) && c[i].min(d[i]) <= a[i].max(b[i]);
    near(0)
        && near(1)
        && turn(a, b, c) * turn(a, b, d) <= 0.0
        && turn(c, d, a) * turn(c, d, b) <= 0.0
}

pub(crate) fn contains(points: &[Point], p: Point) -> bool {
    let mut odd = false;
    for (a, b) in sides(points) {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            odd = !odd;
        }
    }
    odd
}

/// Distance from an inner point to the first side met along a unit direction.
pub(crate) fn exit(points: &[Point], from: Point, [dx, dy]: Point) -> Real {
    // Coordinates along the direction and to its left.
    let view = |p: Point| {
        let [x, y] = [p[0] - from[0], p[1] - from[1]];
        [x * dx + y * dy, y * dx - x * dy]
    };
    let mut nearest = Real::INFINITY;
    for (a, b) in sides(points) {
        let ([ua, va], [ub, vb]) = (view(a), view(b));
        if (va >= 0.0) != (vb >= 0.0) {
            let along = ua + va / (va - vb) * (ub - ua);
            if along >= 0.0 {
                nearest = nearest.min(along);
            }
        }
    }
    nearest
}

/// Value of `f0 + f1 x + f2 y`.
pub(crate) fn linear(f: [Real; 3], [x, y]: Point) -> Real {
    f[0] + f[1] * x + f[2] * y
}

/// Part of a polygon where a linear function is not negative. A concave polygon may leave
/// pieces joined along the cut, which add nothing to integrals.
pub(crate) fn clip(points: &[Point], f: [Real; 3]) -> Vec<Point> {
    let mut kept = Vec::with_capacity(points.len() + 2);
    for (a, b) in sides(points) {
        let (fa, fb) = (linear(f, a), linear(f, b));
        if fa >= 0.0 {
            kept.push(a);
        }
        if (fa > 0.0 && fb < 0.0) || (fa < 0.0 && fb > 0.0) {
            let share = fa / (fa - fb);
            kept.push([0, 1].map(|i| a[i] + share * (b[i] - a[i])));
        }
    }
    kept
}

/// Integrals over the part of a polygon where `f` is not negative.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pressed {
    /// `∫ f (1, x, y) dA`.
    pub load: [Real; 3],
    /// `∫ (1, x, y)ᵀ (1, x, y) dA`.
    pub moments: [[Real; 3]; 3],
}

pub(crate) fn pressed(points: &[Point], f: [Real; 3]) -> Pressed {
    let part = clip(points, f);
    let mut sum = Pressed::default();
    for (a, b) in sides(&part) {
        let c = part[0];
        // The mean of the three middles of the sides is exact for quadratic functions.
        let weight = turn(c, a, b) / 6.0;
        for [p, q] in [[a, b], [b, c], [c, a]] {
            let middle = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
            let value = linear(f, middle);
            let basis = [1.0, middle[0], middle[1]];
            for i in 0..3 {
                sum.load[i] += weight * value * basis[i];
                for j in 0..3 {
                    sum.moments[i][j] += weight * basis[i] * basis[j];
                }
            }
        }
    }
    sum
}

/// Length of the line `f = 0` inside a polygon.
pub(crate) fn chord(points: &[Point], f: [Real; 3]) -> Real {
    let slope = engine_core::math::hypot(f[1], f[2]);
    let mut cuts: Vec<Real> = sides(points)
        .filter_map(|(a, b)| {
            let (fa, fb) = (linear(f, a), linear(f, b));
            ((fa >= 0.0) != (fb >= 0.0)).then(|| {
                let share = fa / (fa - fb);
                let [x, y] = [0, 1].map(|i| a[i] + share * (b[i] - a[i]));
                (y * f[1] - x * f[2]) / slope
            })
        })
        .collect();
    cuts.sort_by(Real::total_cmp);
    cuts.chunks_exact(2).map(|c| c[1] - c[0]).sum()
}
