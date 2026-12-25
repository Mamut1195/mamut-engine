//! Quadrature of an element, whole or only where it presses the ground.
//!
//! The pressed part is cut out exactly, so its area, force, and stiffness change smoothly
//! with the displacements and do not depend on where the quadrature points fall.
use crate::geometry::Geometry;
use crate::triangle::Plane;
use engine_core::Real;

/// Shapes, their x and y derivatives, and area of one point. Triangles leave the fourth out.
pub(super) struct Point {
    pub n: [Real; 4],
    pub dx: [[Real; 4]; 2],
    pub area: Real,
}

/// Gauss rules on `[-1, 1]`: with 3 points exact up to degree 5, and with 7 up to 13.
const GAUSS_3: [(Real, Real); 3] = [
    (-0.774_596_669_241_483_4, 5.0 / 9.0),
    (0.0, 8.0 / 9.0),
    (0.774_596_669_241_483_4, 5.0 / 9.0),
];
const GAUSS_7: [(Real, Real); 7] = [
    (-0.949_107_912_342_758_5, 0.129_484_966_168_869_7),
    (-0.741_531_185_599_394_4, 0.279_705_391_489_276_7),
    (-0.405_845_151_377_397_2, 0.381_830_050_505_118_9),
    (0.0, 0.417_959_183_673_469_4),
    (0.405_845_151_377_397_2, 0.381_830_050_505_118_9),
    (0.741_531_185_599_394_4, 0.279_705_391_489_276_7),
    (0.949_107_912_342_758_5, 0.129_484_966_168_869_7),
];
/// 6 points of a triangle, exact up to degree 4: weight, and the shapes in turns.
const TRIANGLE: [(Real, [Real; 2]); 2] = [
    (
        0.223_381_589_678_011_47,
        [0.445_948_490_915_964_9, 0.108_103_018_168_070_23],
    ),
    (
        0.109_951_743_655_321_87,
        [0.091_576_213_509_770_74, 0.816_847_572_980_458_5],
    ),
];

fn quad_point(g: &Geometry, natural: [Real; 2], weight: Real) -> Point {
    let p = g.point(natural);
    Point {
        n: p.n,
        dx: p.dx,
        area: p.area * weight,
    }
}

/// The whole quadrilateral: exact for the product of four bilinear functions.
pub(super) fn quad(g: &Geometry) -> Vec<Point> {
    let mut points = Vec::with_capacity(9);
    for (r, a) in GAUSS_3 {
        for (s, b) in GAUSS_3 {
            points.push(quad_point(g, [r, s], a * b));
        }
    }
    points
}

/// The part of a quadrilateral where the bilinear field with these nodal values is positive.
///
/// On each line across the element the field is linear, so its pressed part is one segment,
/// integrated exactly. The ends of the segment are ratios of linear functions along the
/// other direction, which is cut where they enter or leave the element.
pub(super) fn pressed_quad(g: &Geometry, depth: [Real; 4]) -> Vec<Point> {
    let [a, b, c, d] = depth;
    // Across is the direction in which the field changes most, so that the ends are smooth.
    let across_s = (c + d - a - b).abs() >= (b + c - a - d).abs();
    // Values at the ends of the two sides that run along the other direction.
    let [low, high] = if across_s {
        [[a, b], [d, c]]
    } else {
        [[a, d], [b, c]]
    };
    let mut cuts = vec![-1.0, 1.0];
    for [start, end] in [low, high] {
        if (start > 0.0) != (end > 0.0) {
            cuts.push(-1.0 + 2.0 * start / (start - end));
        }
    }
    cuts.sort_by(Real::total_cmp);
    let mut points = Vec::with_capacity(63);
    for pair in cuts.windows(2) {
        let half = (pair[1] - pair[0]) / 2.0;
        if half <= 0.0 {
            continue;
        }
        for (x, weight) in GAUSS_7 {
            let along = pair[0] + half * (1.0 + x);
            let at =
                |[start, end]: [Real; 2]| (1.0 - along) / 2.0 * start + (1.0 + along) / 2.0 * end;
            let (first, last) = (at(low), at(high));
            let [from, to] = match (first > 0.0, last > 0.0) {
                (true, true) => [-1.0, 1.0],
                (true, false) => [-1.0, -1.0 + 2.0 * first / (first - last)],
                (false, true) => [-1.0 + 2.0 * first / (first - last), 1.0],
                (false, false) => continue,
            };
            let wide = (to - from) / 2.0;
            for (y, other) in GAUSS_3 {
                let across = from + wide * (1.0 + y);
                let natural = if across_s {
                    [along, across]
                } else {
                    [across, along]
                };
                points.push(quad_point(g, natural, half * weight * wide * other));
            }
        }
    }
    points
}

/// The part of a triangle where the linear field with these nodal values is not negative:
/// exact for the product of four linear functions.
pub(super) fn pressed_triangle(plane: &Plane, depth: [Real; 3]) -> Vec<Point> {
    let gradients = plane.gradients();
    let dx: [[Real; 4]; 2] = std::array::from_fn(|axis| {
        std::array::from_fn(|i| gradients.get(i).map_or(0.0, |g| g[axis]))
    });
    let mut points = Vec::with_capacity(12);
    for part in plane.parts_below(depth) {
        let area = plane.area_of(&part);
        for (weight, [two, one]) in TRIANGLE {
            for corner in 0..3 {
                let share = |c: usize| if c == corner { one } else { two };
                points.push(Point {
                    n: std::array::from_fn(|i| {
                        if i == 3 {
                            return 0.0;
                        }
                        (0..3).map(|c| share(c) * part[c][i]).sum()
                    }),
                    dx,
                    area: weight * area,
                });
            }
        }
    }
    points
}
