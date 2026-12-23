//! The edges of a panel keep the force and the moment of its load.
use engine_core::math;
use engine_loads::area::{shares, Share};

/// Resultant of the shares, and its moment about the origin per unit force along each axis.
fn resultant(corners: &[[f64; 3]], shares: &[Share]) -> (f64, [f64; 3]) {
    let (mut total, mut first) = (0.0, [0.0; 3]);
    for share in shares {
        let (a, b) = (
            corners[share.edge],
            corners[(share.edge + 1) % corners.len()],
        );
        let line: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let length = math::hypot(math::hypot(line[0], line[1]), line[2]);
        let [s0, s1] = share.range;
        let [p, q] = share.width;
        assert!(0.0 <= s0 && s0 < s1 && s1 <= length * (1.0 + 1e-12) && p >= 0.0 && q >= 0.0);
        let force = (p + q) / 2.0 * (s1 - s0);
        let center = s0 * force + (s1 - s0) * (s1 - s0) * (p + 2.0 * q) / 6.0;
        total += force;
        for axis in 0..3 {
            first[axis] += a[axis] * force + line[axis] / length * center;
        }
    }
    (total, first)
}

/// Area and first moments from triangles, independent of the edges.
fn exact(corners: &[[f64; 3]]) -> (f64, [f64; 3]) {
    let (mut total, mut first) = (0.0, [0.0; 3]);
    for i in 1..corners.len() - 1 {
        let [a, b, c] = [corners[0], corners[i], corners[i + 1]];
        let [u, v] = [b, c].map(|p| -> [f64; 3] { std::array::from_fn(|i| p[i] - a[i]) });
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let area = math::hypot(math::hypot(n[0], n[1]), n[2]) / 2.0;
        total += area;
        for axis in 0..3 {
            first[axis] += area * (a[axis] + b[axis] + c[axis]) / 3.0;
        }
    }
    (total, first)
}

fn check(corners: &[[f64; 3]], span: Option<[f64; 3]>) {
    let found = resultant(corners, &shares(corners, span).unwrap());
    let expected = exact(corners);
    assert!(
        (found.0 - expected.0).abs() < 1e-12 * expected.0,
        "{found:?}"
    );
    for (a, b) in found.1.iter().zip(expected.1) {
        assert!(
            (a - b).abs() < 1e-11 * expected.0,
            "{found:?} {expected:?} {span:?}"
        );
    }
}

/// On an inclined plane, so that no axis is special.
fn tilt([x, y]: [f64; 2]) -> [f64; 3] {
    [
        (2.0 * x - 2.0 * y) / 3.0 + 1.0,
        (x + 2.0 * y) / 3.0,
        (2.0 * x + y) / 3.0 - 4.0,
    ]
}

#[test]
fn one_way_keeps_force_and_moment_on_any_convex_panel() {
    let panels: [&[[f64; 2]]; 5] = [
        &[[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]],
        &[[0.0, 0.0], [5.0, 1.0], [2.0, 4.0]],
        &[[0.0, 0.0], [7.0, 0.5], [6.0, 5.0], [1.0, 3.0]],
        &[[0.0, 0.0], [4.0, -1.0], [6.0, 2.0], [3.0, 5.0], [-1.0, 3.0]],
        // Half a millimeter out of square.
        &[[0.0, 0.0], [6.0, 0.0005], [6.0, 4.0], [0.0, 4.0]],
    ];
    for panel in panels {
        let corners: Vec<_> = panel.iter().map(|p| tilt(*p)).collect();
        let back: Vec<_> = corners.iter().rev().copied().collect();
        for span in [[1.0, 0.0], [0.0, 1.0], [0.6, -0.8], [3.0, 1.0]] {
            let span: [f64; 3] = {
                let (a, o) = (tilt(span), tilt([0.0, 0.0]));
                std::array::from_fn(|i| a[i] - o[i])
            };
            check(&corners, Some(span));
            check(&back, Some(span));
        }
    }
}

#[test]
fn two_ways_gives_triangles_and_trapezoids() {
    let floor = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]].map(tilt);
    check(&floor, None);
    let found = shares(&floor, None).unwrap();
    let edge = |i| found.iter().filter(move |s| s.edge == i);
    let long: Vec<_> = edge(0).map(|s| (s.range, s.width)).collect();
    let expected = [
        ([0.0, 2.0], [0.0, 2.0]),
        ([2.0, 4.0], [2.0, 2.0]),
        ([4.0, 6.0], [2.0, 0.0]),
    ];
    assert_eq!(long.len(), 3);
    for ((range, width), (r, w)) in long.iter().zip(expected) {
        for i in 0..2 {
            assert!((range[i] - r[i]).abs() < 1e-12 && (width[i] - w[i]).abs() < 1e-12);
        }
    }
    assert_eq!(edge(1).count(), 2);
    let square = [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0]].map(tilt);
    check(&square, None);
}

#[test]
fn panels_without_a_clear_answer_are_rejected() {
    let flat = |points: &[[f64; 2]]| points.iter().map(|p| tilt(*p)).collect::<Vec<_>>();
    let square = [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0]];
    let mut warped = flat(&square);
    warped[2][2] += 0.1;
    let normal = {
        let [a, b, c] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].map(tilt);
        let [u, v]: [[f64; 3]; 2] = [b, c].map(|p| std::array::from_fn(|i| p[i] - a[i]));
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    for (corners, span) in [
        (warped, None),
        (flat(&square[..2]), Some([1.0, 0.0, 0.0])),
        (flat(&square), Some(normal)),
        (flat(&square), Some([0.0; 3])),
        // Crossed, reentrant, repeated, and not a rectangle in two ways.
        (
            flat(&[square[0], square[2], square[1], square[3]]),
            Some([1.0, 0.0, 0.0]),
        ),
        (
            flat(&[square[0], square[1], [1.0, 1.0], square[3]]),
            Some([1.0, 0.0, 0.0]),
        ),
        (
            flat(&[square[0], square[0], square[1], square[2]]),
            Some([1.0, 0.0, 0.0]),
        ),
        (
            flat(&[[0.0, 0.0], [3.0, 0.0], [4.0, 3.0], [1.0, 3.0]]),
            None,
        ),
    ] {
        assert_eq!(shares(&corners, span).unwrap_err().code, "ENG-E-0010");
    }
}
