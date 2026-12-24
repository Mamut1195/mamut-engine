//! Rigid footing: contact pressure, cut integrals, effective area, and stability, against
//! closed forms derived by hand, equilibrium checked by integration written here, and limits.
use engine_core::math;
use engine_geo::footing::*;

type Rect = [f64; 4]; // x0, x1, y0, y1

fn close(actual: f64, expected: f64, tolerance: f64) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= tolerance * scale,
        "{actual} vs {expected}"
    );
}

fn pressed(plan: &Plan, load: Load) -> Pressure {
    match plan.contact(load).unwrap() {
        Contact::Pressed(p) => p,
        other => panic!("no equilibrium: {other:?}"),
    }
}

/// Load of `n` acting at `point`, with its moments given about `about`.
fn load_at(n: f64, point: [f64; 2], about: [f64; 2]) -> Load {
    Load {
        n,
        mx: -n * (point[1] - about[1]),
        my: n * (point[0] - about[0]),
        about,
    }
}

/// `∫ max(0, a + c·y) dy` and `∫ y·max(0, a + c·y) dy` over `[y0, y1]`, in closed form.
fn slice(a: f64, c: f64, y0: f64, y1: f64) -> [f64; 2] {
    let (lo, hi) = if c > 0.0 {
        (y0.max(-a / c), y1)
    } else if c < 0.0 {
        (y0, y1.min(-a / c))
    } else if a > 0.0 {
        (y0, y1)
    } else {
        return [0.0, 0.0];
    };
    if hi <= lo {
        return [0.0, 0.0];
    }
    // Width times the value at the middle, which does not cancel when a and c are large.
    let (w, m) = (hi - lo, (hi + lo) / 2.0);
    let force = w * (a + c * m);
    [force, m * force + c * w * w * w / 12.0]
}

/// `∫p, ∫p·x, ∫p·y` of `p = max(0, plane)` over an axis-aligned rectangle, exact: between the
/// kinks the integrands are polynomials of degree ≤ 4 in x, which 3-point Gauss integrates.
fn rect_integrals(p: Plane, [x0, x1, y0, y1]: Rect) -> [f64; 3] {
    let mut breaks = vec![x0, x1];
    if p.b != 0.0 {
        for y in [y0, y1] {
            let x = -(p.a + p.c * y) / p.b;
            if x > x0 && x < x1 {
                breaks.push(x);
            }
        }
    }
    breaks.sort_by(f64::total_cmp);
    let g = math::sqrt(0.6);
    let (nodes, weights) = ([-g, 0.0, g], [5.0 / 9.0, 8.0 / 9.0, 5.0 / 9.0]);
    let mut out = [0.0; 3];
    for w in breaks.windows(2) {
        let (mid, half) = ((w[0] + w[1]) / 2.0, (w[1] - w[0]) / 2.0);
        for (t, wt) in nodes.iter().zip(weights) {
            let x = mid + half * t;
            let [f, fy] = slice(p.a + p.b * x, p.c, y0, y1);
            out[0] += wt * half * f;
            out[1] += wt * half * f * x;
            out[2] += wt * half * fy;
        }
    }
    out
}

/// Largest of the force residual over N and the moment residuals over N·size.
fn imbalance(p: Plane, parts: &[Rect], load: Load, size: f64) -> f64 {
    let mut total = [0.0; 3];
    for r in parts {
        let i = rect_integrals(p, *r);
        for k in 0..3 {
            total[k] += i[k];
        }
    }
    // Moment of the ground pressure about `about` equals minus the load's moment.
    let [ox, oy] = load.about;
    let fx = total[1] - ox * total[0]; // ∫ p (x − ox)
    let fy = total[2] - oy * total[0];
    let n = load.n;
    [
        (total[0] - n).abs() / n,
        (fx - load.my).abs() / (n * size),
        (fy + load.mx).abs() / (n * size),
    ]
    .into_iter()
    .fold(0.0, f64::max)
}

const L_SHAPE: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [3.0, 0.0],
    [3.0, 1.0],
    [1.2, 1.0],
    [1.2, 2.5],
    [0.0, 2.5],
];
const L_PARTS: [Rect; 2] = [[0.0, 3.0, 0.0, 1.0], [0.0, 1.2, 1.0, 2.5]];

fn in_l(x: f64, y: f64) -> bool {
    (0.0..=3.0).contains(&x) && (0.0..=1.0).contains(&y)
        || (0.0..=1.2).contains(&x) && (1.0..=2.5).contains(&y)
}

#[test]
fn concentric_load_gives_uniform_pressure() {
    let plan = Plan::rectangle(2.0, 3.0, [0.5, -0.3], 0.0).unwrap();
    let p = pressed(&plan, load_at(900e3, [0.5, -0.3], [0.0, 0.0]));
    close(p.max, 150e3, 1e-12);
    close(p.at([1.4, 1.1]), 150e3, 1e-12);
    close(p.at([-0.4, -1.7]), 150e3, 1e-12);
    assert_eq!(p.contact_fraction, 1.0);
    close(p.contact_area, 6.0, 1e-14);
    close(p.resultant[0], 0.5, 1e-15);
}

#[test]
fn eccentricity_inside_the_kern_in_both_axes() {
    // B = 2 along x, L = 3 along y. q = N/A + N·ex·x/Iy + N·ey·y/Ix.
    let plan = Plan::rectangle(2.0, 3.0, [0.0, 0.0], 0.0).unwrap();
    let (n, ex, ey) = (600e3, 0.15, -0.2); // 6·0.15/2 + 6·0.2/3 = 0.85 < 1
    let p = pressed(&plan, load_at(n, [ex, ey], [0.3, 0.7]));
    let (iy, ix) = (3.0 * 8.0 / 12.0, 2.0 * 27.0 / 12.0);
    let q = |x: f64, y: f64| n / 6.0 + n * ex * x / iy + n * ey * y / ix;
    for [x, y] in [
        [1.0, 1.5],
        [-1.0, 1.5],
        [1.0, -1.5],
        [-1.0, -1.5],
        [0.3, 0.2],
    ] {
        close(p.at([x, y]), q(x, y), 1e-12);
    }
    close(p.max, q(1.0, -1.5), 1e-12);
    assert_eq!(plan.vertices()[p.max_vertex], [1.0, -1.5]);
    assert_eq!(p.max_point, [1.0, -1.5]);
    assert_eq!(p.contact_fraction, 1.0);
}

#[test]
fn eccentricity_on_the_kern_and_just_outside() {
    let (b, l, n) = (2.4, 1.5, 500e3);
    let plan = Plan::rectangle(b, l, [0.0, 0.0], 0.0).unwrap();
    // On the kern: e = B/6, a triangle from 2N/A to zero over the whole width.
    let p = pressed(&plan, load_at(n, [b / 6.0, 0.0], [0.0, 0.0]));
    close(p.max, 2.0 * n / (b * l), 1e-12);
    assert!(p.at([-b / 2.0, 0.3]) < 1e-12 * p.max);
    close(p.contact_fraction, 1.0, 1e-12);
    // Just outside: e = B/6·1.001, the block of one-way uplift.
    let e = b / 6.0 * 1.001;
    let p = pressed(&plan, load_at(n, [-e, 0.0], [0.0, 0.0]));
    close(p.max, 2.0 * n / (3.0 * l * (b / 2.0 - e)), 1e-12);
    close(p.contact_area, 3.0 * (b / 2.0 - e) * l, 1e-12);
    assert!(p.contact_fraction < 1.0);
    // Just inside: full contact, the linear formula.
    let e = b / 6.0 * 0.999;
    let p = pressed(&plan, load_at(n, [e, 0.0], [0.0, 0.0]));
    assert_eq!(p.contact_fraction, 1.0);
    close(p.max, n / (b * l) * (1.0 + 6.0 * e / b), 1e-12);
}

#[test]
fn one_way_uplift_matches_the_triangular_block() {
    // q = 2N / (3 L (B/2 − e)) over a length 3 (B/2 − e), for e > B/6.
    let (b, l, n) = (3.0, 2.0, 750e3);
    let plan = Plan::rectangle(b, l, [1.0, 2.0], 0.0).unwrap();
    for e in [0.6, 0.9, 1.2, 1.45] {
        // Along +x with My, then along −y with Mx (now B is the side l).
        let p = pressed(&plan, load_at(n, [1.0 + e, 2.0], [1.0, 2.0]));
        let c = 3.0 * (b / 2.0 - e);
        close(p.max, 2.0 * n / (3.0 * l * (b / 2.0 - e)), 1e-11);
        close(p.contact_area, c * l, 1e-11);
        assert!(p.at([1.0 + b / 2.0 - c, 2.3]) < 1e-10 * p.max);
        close(p.at([1.0 + b / 2.0 - c / 2.0, 1.4]), p.max / 2.0, 1e-11);
        let ey = e * l / b;
        if ey > l / 6.0 {
            let p = pressed(&plan, load_at(n, [1.0, 2.0 - ey], [0.0, 0.0]));
            close(p.max, 2.0 * n / (3.0 * b * (l / 2.0 - ey)), 1e-11);
            close(p.contact_area, 3.0 * (l / 2.0 - ey) * b, 1e-11);
        }
    }
}

/// Corner contact derived by hand. With the corner at the origin and the footing toward +x and
/// +y, a pressure `q0 (1 − x/p − y/r)` on the triangle of legs p and r is a pyramid of volume
/// `N = q0·(p·r/2)/3` whose centroid is the mean of its four vertices, `(p/4, r/4)`. So a
/// resultant at `(ex, ey)` from the corner gives `p = 4ex`, `r = 4ey`, `q0 = 3N / (8 ex ey)`,
/// while the triangle fits in the plan.
fn corner_case(angle: f64) {
    let (b, l, n) = (3.0, 2.0, 400e3);
    let center = [0.7, -1.1];
    let plan = Plan::rectangle(b, l, center, angle).unwrap();
    let (s, c) = math::sin_cos(angle);
    let global = |u: f64, v: f64| {
        // Local coordinates from the corner (−B/2, −L/2).
        let (x, y) = (u - b / 2.0, v - l / 2.0);
        [center[0] + x * c - y * s, center[1] + x * s + y * c]
    };
    for (ex, ey) in [(0.6, 0.4), (0.3, 0.45), (0.74, 0.2), (0.05, 0.08)] {
        let p = pressed(&plan, load_at(n, global(ex, ey), [0.1, 0.2]));
        let (pp, rr) = (4.0 * ex, 4.0 * ey);
        let q0 = 3.0 * n / (8.0 * ex * ey);
        close(p.max, q0, 1e-10);
        close(p.contact_area, pp * rr / 2.0, 1e-10);
        let corner = global(0.0, 0.0);
        close(p.max_point[0], corner[0], 1e-14);
        close(p.max_point[1], corner[1], 1e-14);
        for (u, v) in [(0.2 * pp, 0.3 * rr), (0.5 * pp, 0.1 * rr), (0.0, 0.9 * rr)] {
            close(p.at(global(u, v)), q0 * (1.0 - u / pp - v / rr), 1e-10);
        }
        assert_eq!(p.at(global(0.6 * pp, 0.5 * rr)), 0.0);
    }
}

#[test]
fn two_way_uplift_with_corner_contact_matches_the_pyramid() {
    corner_case(0.0);
}

#[test]
fn rectangle_rotated_in_plan() {
    corner_case(0.7);
    corner_case(-2.3);
    // One-way uplift with the rectangle turned 35°.
    let (b, l, n, e) = (2.5, 1.8, 300e3, 0.7);
    let angle = 35.0 * core::f64::consts::PI / 180.0;
    let (s, c) = math::sin_cos(angle);
    let plan = Plan::rectangle(b, l, [4.0, -2.0], angle).unwrap();
    let p = pressed(&plan, load_at(n, [4.0 + e * c, -2.0 + e * s], [4.0, -2.0]));
    close(p.max, 2.0 * n / (3.0 * l * (b / 2.0 - e)), 1e-11);
    close(p.contact_area, 3.0 * (b / 2.0 - e) * l, 1e-11);
}

/// Numeric integration of `max(0, plane)·(1, x, y)` over the L by the midpoint rule.
fn grid_integrals(p: &Pressure, h: f64) -> [f64; 3] {
    let mut out = [0.0; 3];
    let (nx, ny) = ((3.0 / h) as usize, (2.5 / h) as usize);
    for i in 0..nx {
        for j in 0..ny {
            let (x, y) = ((i as f64 + 0.5) * h, (j as f64 + 0.5) * h);
            if in_l(x, y) {
                let q = p.at([x, y]) * h * h;
                out[0] += q;
                out[1] += q * x;
                out[2] += q * y;
            }
        }
    }
    out
}

#[test]
fn l_shaped_plan_against_numeric_integration() {
    let plan = Plan::polygon(L_SHAPE.to_vec()).unwrap();
    // Area 3 + 1.8 = 4.8; centroid from the two rectangles.
    close(plan.area(), 4.8, 1e-14);
    close(plan.centroid()[0], (3.0 * 1.5 + 1.8 * 0.6) / 4.8, 1e-14);
    close(plan.centroid()[1], (3.0 * 0.5 + 1.8 * 1.75) / 4.8, 1e-14);
    assert_eq!(plan.hull().len(), 5);
    let g = plan.centroid();
    let n = 1.0e6;
    // Full contact near the centroid, the notch (inside the hull, outside the plan), an arm.
    let cases = [
        ([g[0] + 0.05, g[1] - 0.04], true),
        ([1.5, 1.4], false),
        ([2.6, 0.3], false),
        ([0.25, 2.2], false),
    ];
    for (point, full) in cases {
        let load = load_at(n, point, [0.4, 0.4]);
        let p = pressed(&plan, load);
        assert_eq!(p.contact_fraction == 1.0, full, "{point:?}");
        let i = grid_integrals(&p, 2.5e-3);
        close(i[0] / n, 1.0, 2e-5);
        close(i[1] / n, point[0], 2e-5);
        close(i[2] / n, point[1], 2e-5);
        assert!(imbalance(p.plane, &L_PARTS, load, 1.0) < 1e-12);
        for v in L_SHAPE {
            assert!(p.at(v) <= p.max * (1.0 + 1e-12));
        }
    }
}

/// Deterministic pseudo-random numbers in [0, 1).
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Points inside a convex hull: anywhere, near an edge, and near a vertex, down to `1e-6·size`.
fn sweep_points(hull: &[[f64; 2]], size: f64, count: usize, rng: &mut Lcg) -> Vec<[f64; 2]> {
    let m = hull.len();
    let g = hull.iter().fold([0.0, 0.0], |a, v| {
        [a[0] + v[0] / m as f64, a[1] + v[1] / m as f64]
    });
    (0..count)
        .map(|k| {
            let i = (rng.next() * m as f64) as usize % m;
            let (a, b) = (hull[i], hull[(i + 1) % m]);
            let depth = size * math::powf(10.0, -1.0 - 5.0 * rng.next());
            match k % 3 {
                0 => {
                    // Anywhere: between the centroid and a point of an edge.
                    let (t, f) = (rng.next(), 0.98 * rng.next());
                    let e = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                    [g[0] + f * (e[0] - g[0]), g[1] + f * (e[1] - g[1])]
                }
                1 => {
                    // Near an edge, moved inward along its normal.
                    let t = 0.02 + 0.96 * rng.next();
                    let len = math::hypot(b[0] - a[0], b[1] - a[1]);
                    let nrm = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
                    [
                        a[0] + t * (b[0] - a[0]) + depth * nrm[0],
                        a[1] + t * (b[1] - a[1]) + depth * nrm[1],
                    ]
                }
                _ => {
                    // Near a vertex, toward the centroid.
                    let len = math::hypot(g[0] - a[0], g[1] - a[1]);
                    [
                        a[0] + depth * (g[0] - a[0]) / len,
                        a[1] + depth * (g[1] - a[1]) / len,
                    ]
                }
            }
        })
        .collect()
}

#[test]
fn equilibrium_for_a_sweep_of_asymmetric_loads_up_to_the_edge() {
    let mut rng = Lcg(20261224);
    let rect = Plan::rectangle(2.7, 1.9, [0.0, 0.0], 0.0).unwrap();
    let l_plan = Plan::polygon(L_SHAPE.to_vec()).unwrap();
    let rect_parts = [[-1.35, 1.35, -0.95, 0.95]];
    let mut worst: f64 = 0.0;
    let mut partial = 0;
    for (plan, parts) in [(&rect, &rect_parts[..]), (&l_plan, &L_PARTS[..])] {
        let size = math::sqrt(plan.area());
        for point in sweep_points(plan.hull(), size, 300, &mut rng) {
            let n = 1e5 + 5e6 * rng.next();
            let about = [rng.next() * 2.0 - 1.0, rng.next() * 2.0 - 1.0];
            let load = load_at(n, point, about);
            let p = pressed(plan, load);
            if p.contact_fraction < 1.0 {
                partial += 1;
            }
            worst = worst.max(imbalance(p.plane, parts, load, size));
            assert!(p.max >= 0.0 && p.contact_area > 0.0);
        }
    }
    assert!(partial > 300, "{partial}");
    assert!(worst < 1e-8, "worst imbalance {worst:e}");
}

#[test]
fn loads_very_near_the_edge_work_or_say_there_is_no_equilibrium() {
    let (b, l, n) = (2.0, 1.0, 1e6);
    let plan = Plan::rectangle(b, l, [0.0, 0.0], 0.0).unwrap();
    let size = math::sqrt(2.0);
    for delta in [1e-4, 1e-6, 1e-8] {
        // One-way: the block over 3δ; two-way at a corner: the pyramid.
        let p = pressed(&plan, load_at(n, [b / 2.0 - delta, 0.0], [0.3, -0.2]));
        close(p.contact_area / (3.0 * delta * l), 1.0, 1e-6);
        close(p.max * 3.0 * delta * l / (2.0 * n), 1.0, 1e-6);
        let p = pressed(&plan, load_at(n, [-1.0 + delta, -0.5 + delta], [0.0, 0.0]));
        close(p.contact_area / (8.0 * delta * delta), 1.0, 1e-5);
    }
    // Both sides of the tolerance.
    let just_in = load_at(n, [b / 2.0 - 2.0 * EDGE_TOLERANCE * size, 0.0], [0.0, 0.0]);
    assert!(matches!(
        plan.contact(just_in).unwrap(),
        Contact::Pressed(_)
    ));
    let just_out = load_at(n, [b / 2.0 - 0.5 * EDGE_TOLERANCE * size, 0.0], [0.0, 0.0]);
    assert!(matches!(
        plan.contact(just_out).unwrap(),
        Contact::NoEquilibrium(NoEquilibrium::ResultantOutside { .. })
    ));
}

#[test]
fn load_outside_the_plan_has_no_equilibrium() {
    let plan = Plan::rectangle(2.0, 3.0, [0.0, 0.0], 0.0).unwrap();
    let outside = plan
        .contact(load_at(100e3, [1.2, 0.5], [0.0, 0.0]))
        .unwrap();
    let Contact::NoEquilibrium(NoEquilibrium::ResultantOutside { resultant, margin }) = outside
    else {
        panic!("{outside:?}")
    };
    close(resultant[0], 1.2, 1e-15);
    close(margin, -0.2, 1e-14);
    // Exactly on the edge and at a corner.
    for point in [[1.0, 0.3], [-1.0, -1.5]] {
        let r = plan.contact(load_at(100e3, point, [0.0, 0.0])).unwrap();
        assert!(matches!(
            r,
            Contact::NoEquilibrium(NoEquilibrium::ResultantOutside { .. })
        ));
    }
    // Pure moment and tension.
    for n in [0.0, -50e3] {
        let load = Load {
            n,
            mx: 10e3,
            my: 0.0,
            about: [0.0, 0.0],
        };
        assert_eq!(
            plan.contact(load).unwrap(),
            Contact::NoEquilibrium(NoEquilibrium::NotCompressed)
        );
    }
    // In the notch of the L, outside the plan but inside its hull, there is equilibrium; outside
    // the hull there is none.
    let l_plan = Plan::polygon(L_SHAPE.to_vec()).unwrap();
    assert!(matches!(
        l_plan
            .contact(load_at(1e5, [2.0, 1.4], [0.0, 0.0]))
            .unwrap(),
        Contact::Pressed(_)
    ));
    assert!(matches!(
        l_plan
            .contact(load_at(1e5, [2.5, 1.6], [0.0, 0.0]))
            .unwrap(),
        Contact::NoEquilibrium(NoEquilibrium::ResultantOutside { .. })
    ));
}

#[test]
fn cut_integrals_match_hand_values_and_both_sides_add_up() {
    let (b, l, n) = (2.4, 1.6, 960e3);
    let plan = Plan::rectangle(b, l, [0.0, 0.0], 0.0).unwrap();
    // Uniform q = 250 kPa, column face at x = 0.3, part toward +x: F = q·L·c, M = q·L·c²/2.
    let p = pressed(&plan, load_at(n, [0.0, 0.0], [0.0, 0.0]));
    let face = Line {
        point: [0.3, -5.0],
        direction: [0.0, -2.0],
    };
    let cut = plan.cut(p.plane, face).unwrap();
    let c = b / 2.0 - 0.3;
    close(cut.force, 250e3 * l * c, 1e-12);
    close(cut.moment, 250e3 * l * c * c / 2.0, 1e-12);
    // Linear q = q0 + k·x along x (full contact), part x > f: by hand,
    // F = L[q0 c + k (X² − f²)/2], M = L[q0 c²/2 + k (X³/3 − f X²/2 + f³/6)], X = B/2.
    let e = 0.25;
    let p = pressed(&plan, load_at(n, [e, 0.0], [0.0, 0.0]));
    let (q0, k) = (n / (b * l), n * e / (l * b * b * b / 12.0));
    let (f, x) = (0.3, b / 2.0);
    let cut = plan.cut(p.plane, face).unwrap();
    close(cut.force, l * (q0 * c + k * (x * x - f * f) / 2.0), 1e-12);
    close(
        cut.moment,
        l * (q0 * c * c / 2.0 + k * (x * x * x / 3.0 - f * x * x / 2.0 + f * f * f / 6.0)),
        1e-12,
    );
    // A part where the ground does not press, and a line beyond the plan.
    let p = pressed(&plan, load_at(n, [0.8, 0.1], [0.0, 0.0]));
    let lifted = Line {
        point: [-0.8, 0.0],
        direction: [0.0, 1.0],
    };
    assert_eq!(plan.cut(p.plane, lifted).unwrap().force, 0.0);
    let beyond = Line {
        point: [5.0, 0.0],
        direction: [0.0, 1.0],
    };
    close(plan.cut(p.plane, beyond).unwrap().force, n, 1e-12);

    // Both sides, for several loads, plans, and oblique lines.
    let l_plan = Plan::polygon(L_SHAPE.to_vec()).unwrap();
    let lines = [
        ([0.3, 0.2], [1.0, 0.0]),
        ([0.5, 0.5], [0.3, -0.7]),
        ([-0.2, 0.9], [-1.0, 2.0]),
        ([1.1, 1.3], [0.0, 1.0]),
    ];
    for (plan, points) in [
        (&plan, [[0.0, 0.0], [0.5, -0.3], [-1.0, 0.6]]),
        (&l_plan, [[0.9, 0.8], [1.6, 1.3], [2.7, 0.2]]),
    ] {
        for point in points {
            let p = pressed(plan, load_at(n, point, [0.0, 0.0]));
            for (at, dir) in lines {
                let left = plan
                    .cut(
                        p.plane,
                        Line {
                            point: at,
                            direction: dir,
                        },
                    )
                    .unwrap();
                let right = plan
                    .cut(
                        p.plane,
                        Line {
                            point: at,
                            direction: [-dir[0], -dir[1]],
                        },
                    )
                    .unwrap();
                close((left.force + right.force) / n, 1.0, 1e-12);
                // ∫p·d over the plan, d to the left of the line, is N times the d of the resultant.
                let len = math::hypot(dir[0], dir[1]);
                let d = (dir[0] * (point[1] - at[1]) - dir[1] * (point[0] - at[0])) / len;
                close((left.moment - right.moment) / n, d, 1e-12);
                assert!(left.moment >= 0.0 && right.moment >= 0.0);
            }
        }
    }
}

#[test]
fn effective_rectangle() {
    let angle = 0.4;
    let (s, c) = math::sin_cos(angle);
    let plan = Plan::rectangle(3.0, 2.0, [1.0, 1.0], angle).unwrap();
    // e_B = −0.3 along the side b, e_L = 0.2 along the side l.
    let (eb, el) = (-0.3, 0.2);
    let point = [1.0 + eb * c - el * s, 1.0 + eb * s + el * c];
    let eff = plan
        .effective_rectangle(load_at(500e3, point, [0.0, 0.0]))
        .unwrap()
        .unwrap();
    close(eff.b, 2.4, 1e-14);
    close(eff.l, 1.6, 1e-14);
    close(eff.area, 3.84, 1e-14);
    close(eff.center[0], point[0], 1e-15);
    // No equilibrium: outside, and tension.
    let outside = plan.effective_rectangle(load_at(500e3, [9.0, 1.0], [0.0, 0.0]));
    assert_eq!(outside.unwrap(), None);
    let tension = plan.effective_rectangle(load_at(-5e3, [1.0, 1.0], [0.0, 0.0]));
    assert_eq!(tension.unwrap(), None);
    // Only rectangles made as such.
    let square = Plan::polygon(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]).unwrap();
    let err = square
        .effective_rectangle(load_at(1e3, [0.5, 0.5], [0.0, 0.0]))
        .unwrap_err();
    assert_eq!(err.code, "ENG-E-0010");
}

#[test]
fn overturning_about_each_edge_of_the_hull() {
    let plan = Plan::rectangle(2.0, 3.0, [0.0, 0.0], 0.0).unwrap();
    let (w, p, m, mx) = (200e3, 500e3, 300e3, 80e3);
    let actions = [
        load_at(w, [0.0, 0.0], [0.0, 0.0]),
        load_at(p, [0.2, 0.0], [0.0, 0.0]),
        Load {
            n: 0.0,
            mx,
            my: m,
            about: [0.0, 0.0],
        },
    ];
    let edges = plan.overturning(&actions).unwrap();
    assert_eq!(edges.len(), 4);
    let find = |x: f64, y: f64| {
        *edges
            .iter()
            .find(|e| (e.from[0] + e.to[0]) / 2.0 == x && (e.from[1] + e.to[1]) / 2.0 == y)
            .unwrap()
    };
    // Edge x = +1: my presses toward it and tips; edge x = −1: it holds.
    let e = find(1.0, 0.0);
    close(e.resisting, w * 1.0 + p * 0.8, 1e-14);
    close(e.overturning, m, 1e-14);
    let e = find(-1.0, 0.0);
    close(e.resisting, w * 1.0 + p * 1.2 + m, 1e-14);
    assert_eq!(e.overturning, 0.0);
    // mx > 0 presses −y: it tips over the edge y = −1.5 and holds on y = +1.5.
    let e = find(0.0, -1.5);
    close(e.resisting, (w + p) * 1.5, 1e-14);
    close(e.overturning, mx, 1e-14);
    close(find(0.0, 1.5).resisting, (w + p) * 1.5 + mx, 1e-14);
    // Buoyancy as an upward force at the centroid tips over every edge.
    let up = plan
        .overturning(&[load_at(-40e3, [0.0, 0.0], [0.0, 0.0])])
        .unwrap();
    close(up[0].overturning + up[1].overturning, 40e3 * 2.5, 1e-14);

    // L plan: resisting − overturning is the total n times the inside distance of the resultant.
    let l_plan = Plan::polygon(L_SHAPE.to_vec()).unwrap();
    let actions = [
        load_at(150e3, l_plan.centroid(), [0.0, 0.0]),
        load_at(400e3, [0.6, 0.5], [0.2, 0.1]),
        Load {
            n: 0.0,
            mx: -60e3,
            my: 90e3,
            about: [1.0, 1.0],
        },
    ];
    let g = l_plan.centroid();
    let r = [
        (150e3 * g[0] + 400e3 * 0.6 + 90e3) / 550e3,
        (150e3 * g[1] + 400e3 * 0.5 + 60e3) / 550e3,
    ];
    for e in l_plan.overturning(&actions).unwrap() {
        let (dx, dy) = (e.to[0] - e.from[0], e.to[1] - e.from[1]);
        let inside = (dx * (r[1] - e.from[1]) - dy * (r[0] - e.from[0])) / math::hypot(dx, dy);
        close((e.resisting - e.overturning) / 550e3, inside, 1e-12);
    }
}

#[test]
fn sliding_returns_demand_and_each_resistance() {
    let input = SlidingInput {
        horizontal: [30e3, -40e3],
        normal: 300e3,
        friction: Friction::Coefficient(0.45),
        adhesion: 10e3,
        adhesion_area: 2.5,
        passive: Some(12e3),
    };
    let s = sliding(&input).unwrap();
    close(s.demand, 50e3, 1e-15);
    close(s.friction, 135e3, 1e-15);
    close(s.adhesion, 25e3, 1e-15);
    close(s.passive, 12e3, 1e-15);
    close(s.resistance, 172e3, 1e-15);
    // Angle of 30°: μ = 1/√3. No passive resistance.
    let s = sliding(&SlidingInput {
        friction: Friction::Angle(core::f64::consts::PI / 6.0),
        passive: None,
        ..input
    })
    .unwrap();
    close(s.friction, 300e3 / math::sqrt(3.0), 1e-14);
    assert_eq!(s.passive, 0.0);
    close(s.resistance, s.friction + 25e3, 1e-15);
    let bad = [
        SlidingInput {
            normal: -1.0,
            ..input
        },
        SlidingInput {
            friction: Friction::Coefficient(-0.1),
            ..input
        },
        SlidingInput {
            friction: Friction::Angle(-0.1),
            ..input
        },
        SlidingInput {
            friction: Friction::Angle(core::f64::consts::FRAC_PI_2),
            ..input
        },
        SlidingInput {
            adhesion: -1.0,
            ..input
        },
        SlidingInput {
            adhesion_area: -1.0,
            ..input
        },
        SlidingInput {
            passive: Some(-1.0),
            ..input
        },
    ];
    for b in bad {
        assert_eq!(sliding(&b).unwrap_err().code, "ENG-E-0010", "{b:?}");
    }
    let nan = SlidingInput {
        horizontal: [f64::NAN, 0.0],
        ..input
    };
    assert_eq!(sliding(&nan).unwrap_err().code, "ENG-E-0008");
}

#[test]
fn uplift_weighs_weight_against_buoyancy() {
    let plan = Plan::rectangle(2.0, 3.0, [0.0, 0.0], 0.0).unwrap();
    let u = plan.uplift(180e3, 15e3, 20e3).unwrap();
    close(u.buoyancy, 90e3, 1e-15);
    close(u.demand, 110e3, 1e-15);
    close(u.resistance, 180e3, 1e-15);
    for (w, pw, pull) in [(-1.0, 0.0, 0.0), (1.0, -1.0, 0.0), (1.0, 0.0, -1.0)] {
        assert_eq!(plan.uplift(w, pw, pull).unwrap_err().code, "ENG-E-0010");
    }
    assert_eq!(
        plan.uplift(f64::INFINITY, 0.0, 0.0).unwrap_err().code,
        "ENG-E-0008"
    );
}

#[test]
fn every_input_error() {
    let code = |r: Result<Plan, engine_core::EngineError>| r.unwrap_err().code;
    assert_eq!(
        code(Plan::polygon(vec![[0.0, 0.0], [1.0, 0.0]])),
        "ENG-E-0010"
    );
    assert_eq!(
        code(Plan::polygon(vec![[0.0, 0.0], [f64::NAN, 0.0], [0.0, 1.0]])),
        "ENG-E-0008"
    );
    // Repeated vertex, folded edge, crossing edges (a bow tie), and an area that underflows.
    for bad in [
        vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        vec![[0.0, 0.0], [2.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        vec![[0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0]],
        vec![[0.0, 0.0], [1e-200, 0.0], [0.0, 1e-200]],
    ] {
        assert_eq!(code(Plan::polygon(bad.clone())), "ENG-E-0010", "{bad:?}");
    }
    // A clockwise polygon is kept counterclockwise.
    let cw = Plan::polygon(vec![[0.0, 0.0], [0.0, 1.0], [2.0, 1.0], [2.0, 0.0]]).unwrap();
    close(cw.area(), 2.0, 1e-15);
    assert_eq!(cw.vertices()[..2], [[2.0, 0.0], [2.0, 1.0]]);
    assert_eq!(
        code(Plan::rectangle(0.0, 1.0, [0.0, 0.0], 0.0)),
        "ENG-E-0010"
    );
    assert_eq!(
        code(Plan::rectangle(1.0, -1.0, [0.0, 0.0], 0.0)),
        "ENG-E-0010"
    );
    assert_eq!(
        code(Plan::rectangle(1.0, 1.0, [0.0, 0.0], f64::NAN)),
        "ENG-E-0008"
    );

    let plan = Plan::rectangle(2.0, 3.0, [0.0, 0.0], 0.0).unwrap();
    let nan = Load {
        n: 1e3,
        mx: f64::NAN,
        my: 0.0,
        about: [0.0, 0.0],
    };
    assert_eq!(plan.contact(nan).unwrap_err().code, "ENG-E-0008");
    assert_eq!(
        plan.effective_rectangle(nan).unwrap_err().code,
        "ENG-E-0008"
    );
    assert_eq!(plan.overturning(&[nan]).unwrap_err().code, "ENG-E-0008");
    assert_eq!(plan.overturning(&[]).unwrap_err().code, "ENG-E-0010");
    // The resultant overflows.
    let tiny = Load {
        n: 1e-300,
        mx: 0.0,
        my: 1e300,
        about: [0.0, 0.0],
    };
    assert_eq!(plan.contact(tiny).unwrap_err().code, "ENG-E-0008");
    let plane = Plane {
        a: 1.0,
        b: 0.0,
        c: 0.0,
    };
    let zero = Line {
        point: [0.0, 0.0],
        direction: [0.0, 0.0],
    };
    assert_eq!(plan.cut(plane, zero).unwrap_err().code, "ENG-E-0010");
    let line = Line {
        point: [0.0, 0.0],
        direction: [1.0, 0.0],
    };
    let bad_plane = Plane {
        a: f64::NAN,
        ..plane
    };
    assert_eq!(plan.cut(bad_plane, line).unwrap_err().code, "ENG-E-0008");
}

/// `cargo test --release -p engine-geo --test footing -- --ignored --nocapture`
#[test]
#[ignore = "timing, run in release"]
fn time_per_call() {
    use std::time::Instant;
    let rect = Plan::rectangle(2.7, 1.9, [0.0, 0.0], 0.0).unwrap();
    let l_plan = Plan::polygon(L_SHAPE.to_vec()).unwrap();
    for (name, plan) in [("rectangle", &rect), ("L", &l_plan)] {
        let mut rng = Lcg(7);
        let size = math::sqrt(plan.area());
        let points = sweep_points(plan.hull(), size, 3000, &mut rng);
        let g = plan.centroid();
        let near: Vec<[f64; 2]> = (0..3000)
            .map(|_| {
                [
                    g[0] + 0.1 * (rng.next() - 0.5),
                    g[1] + 0.1 * (rng.next() - 0.5),
                ]
            })
            .collect();
        for (kind, set) in [("full contact", &near), ("sweep to the edge", &points)] {
            let reps = 20;
            let start = Instant::now();
            let mut sink = 0.0;
            for _ in 0..reps {
                for &point in set.iter() {
                    sink += pressed(plan, load_at(1e6, point, [0.0, 0.0])).max;
                }
            }
            let ns = start.elapsed().as_nanos() as f64 / (reps * set.len()) as f64;
            println!("{name}, {kind}: {ns:.0} ns per call ({sink:e})");
        }
    }
}

#[test]
fn cuts_keep_their_digits_when_the_pressure_is_almost_even() {
    // Half of a 2 m × 3 m plan under 600 kN: 300 kN at 0.5 m, plus what the slope adds.
    for angle in [0.0, 0.7] {
        for center in [[0.0, 0.0], [5.0, 3.0]] {
            for e in [0.0, 1e-14, 1e-9, 1e-6, 1e-3] {
                let plan = Plan::rectangle(2.0, 3.0, center, angle).unwrap();
                let (sin, cos) = math::sin_cos(angle);
                let load = Load {
                    n: 600e3,
                    mx: -600e3 * e * sin,
                    my: 600e3 * e * cos,
                    about: center,
                };
                let Contact::Pressed(p) = plan.contact(load).unwrap() else {
                    panic!()
                };
                let line = Line {
                    point: center,
                    direction: [sin, -cos],
                };
                let cut = plan.cut(p.plane, line).unwrap();
                // Slope 12·N·e/(B³·L) on the half where it adds.
                let slope = 12.0 * 600e3 * e / (8.0 * 3.0);
                let force = 300e3 + slope * 3.0 / 2.0;
                let moment = 150e3 + slope * 3.0 / 3.0;
                assert!((cut.force / force - 1.0).abs() < 1e-12, "{e}: {cut:?}");
                assert!((cut.moment / moment - 1.0).abs() < 1e-12, "{e}: {cut:?}");
            }
        }
    }
}
