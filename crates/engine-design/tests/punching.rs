//! Punching perimeters and stresses against hand formulas and equilibrium; see
//! `provenance/ENG-SEC-011.md`.
use engine_core::math;
use engine_design::punching::*;

const PI: f64 = std::f64::consts::PI;

#[track_caller]
fn close(actual: f64, expected: f64) {
    let error = (actual - expected).abs();
    assert!(
        error <= 1e-9 * expected.abs().max(1.0),
        "{actual} is not {expected}"
    );
}

#[track_caller]
fn near(actual: f64, expected: f64, relative: f64) {
    let error = (actual - expected).abs();
    assert!(
        error <= relative * expected.abs().max(1e-3),
        "{actual} is not {expected}"
    );
}

#[track_caller]
fn code<T: std::fmt::Debug>(result: Result<T, engine_core::EngineError>, expected: &str) {
    let error = result.expect_err("an error");
    assert_eq!(error.code, expected, "{error:?}");
}

fn rectangle(center: [f64; 2], size: [f64; 2], angle: f64) -> Column {
    Column::Rectangle {
        center,
        size,
        angle,
    }
}

fn control(column: Column, distance: f64, corners: Corners) -> Control {
    Control {
        column,
        distance,
        corners,
    }
}

fn boxed(x: [f64; 2], y: [f64; 2]) -> Vec<[f64; 2]> {
    vec![[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]]
}

fn outline(points: Vec<[f64; 2]>) -> Slab {
    Slab {
        outline: Some(points),
        openings: Vec::new(),
    }
}

fn openings(list: Vec<Vec<[f64; 2]>>) -> Slab {
    Slab {
        outline: None,
        openings: list,
    }
}

const LOADS: Loads = Loads {
    shear: 600e3,
    moment_x: 40e3,
    moment_y: 25e3,
};

/// Points and lengths that split a perimeter into many small parts, for the midpoint rule.
fn samples(perimeter: &Perimeter) -> Vec<([f64; 2], f64)> {
    let mut out = Vec::new();
    for piece in &perimeter.pieces {
        let n = 4000;
        let ds = piece.length() / f64::from(n);
        for i in 0..n {
            out.push((piece.point((f64::from(i) + 0.5) / f64::from(n)), ds));
        }
    }
    out
}

#[test]
fn square_column_with_square_corners() {
    let c = control(
        rectangle([1.3, -0.7], [0.4, 0.4], 0.0),
        0.2,
        Corners::Square,
    );
    let perimeter = c.closed(&Slab::default()).unwrap();
    let b: f64 = 0.8;
    let p = perimeter.properties();
    close(p.length, 4.0 * b);
    close(p.centroid[0], 1.3);
    close(p.centroid[1], -0.7);
    // Two sides at ±b/2 and two of length b about their middle.
    close(p.xx, 2.0 * b * b * b / 3.0);
    close(p.yy, 2.0 * b * b * b / 3.0);
    close(p.xy, 0.0);
    let (d, fractions) = (0.22, [0.4, 0.35]);
    let s = perimeter.stresses(LOADS, d, fractions).unwrap();
    let mx = fractions[0] * LOADS.moment_x * 0.4 / (d * p.xx);
    let my = fractions[1] * LOADS.moment_y * 0.4 / (d * p.yy);
    let uniform = LOADS.shear / (4.0 * b * d);
    close(s.uniform, uniform);
    // More stress on +y for Mx and on −x for My.
    close(s.largest.stress, uniform + mx + my);
    close(s.largest.point[0], 1.3 - 0.4);
    close(s.largest.point[1], -0.7 + 0.4);
    close(s.least.stress, uniform - mx - my);
    close(s.least.point[0], 1.3 + 0.4);
    close(s.least.point[1], -0.7 - 0.4);
    close(s.at([1.3, -0.3]), uniform + mx);
}

#[test]
fn rectangular_column_with_rounded_corners() {
    let (bx, by, d) = (0.6, 0.3, 0.15);
    let center = [0.2, 0.5];
    let perimeter = control(rectangle(center, [bx, by], 0.0), d, Corners::Rounded)
        .closed(&Slab::default())
        .unwrap();
    let p = perimeter.properties();
    close(p.length, 2.0 * (bx + by) + 2.0 * PI * d);
    close(p.centroid[0], 0.2);
    close(p.centroid[1], 0.5);
    let (a, b) = (bx / 2.0, by / 2.0);
    // Quarter arc about a corner at distance k from the axis: k²·πd/2 + 2k·d² + πd³/4.
    let arcs = |k: f64| 4.0 * d * (k * k * PI / 2.0 + 2.0 * k * d + d * d * PI / 4.0);
    close(
        p.xx,
        2.0 * bx * (b + d) * (b + d) + 2.0 * by * by * by / 12.0 + arcs(b),
    );
    close(
        p.yy,
        2.0 * by * (a + d) * (a + d) + 2.0 * bx * bx * bx / 12.0 + arcs(a),
    );
    close(p.xy, 0.0);
    let depth = 0.18;
    let s = perimeter.stresses(LOADS, depth, [0.5, 0.3]).unwrap();
    let g = [
        -0.3 * LOADS.moment_y / (depth * p.yy),
        0.5 * LOADS.moment_x / (depth * p.xx),
    ];
    close(s.gradient[0], g[0]);
    close(s.gradient[1], g[1]);
    // The largest lies where the arc about the corner (−a, b) faces the gradient.
    let size = math::hypot(g[0], g[1]);
    let spot = [
        center[0] - a + d * g[0] / size,
        center[1] + b + d * g[1] / size,
    ];
    let expected = s.uniform + g[0] * (spot[0] - center[0]) + g[1] * (spot[1] - center[1]);
    close(s.largest.stress, expected);
    close(s.largest.point[0], spot[0]);
    close(s.largest.point[1], spot[1]);
}

#[test]
fn zero_distance_is_the_column() {
    let perimeter = control(
        rectangle([0.0, 0.0], [0.5, 0.3], 0.3),
        0.0,
        Corners::Rounded,
    )
    .closed(&Slab::default())
    .unwrap();
    assert_eq!(perimeter.pieces.len(), 4);
    close(perimeter.length(), 1.6);
}

#[test]
fn circular_column() {
    let (center, r) = ([-2.0, 3.0], 0.5);
    let column = Column::Circle {
        center,
        diameter: 0.5,
    };
    for corners in [Corners::Rounded, Corners::Square] {
        let perimeter = control(column, 0.25, corners)
            .closed(&Slab::default())
            .unwrap();
        let p = perimeter.properties();
        close(p.length, 2.0 * PI * r);
        close(p.xx, PI * r * r * r);
        close(p.yy, PI * r * r * r);
        close(p.xy, 0.0);
        let depth = 0.2;
        let s = perimeter.stresses(LOADS, depth, [1.0, 1.0]).unwrap();
        let g = [-LOADS.moment_y, LOADS.moment_x];
        let m = math::hypot(g[0], g[1]);
        close(
            s.largest.stress,
            LOADS.shear / (2.0 * PI * r * depth) + m * r / (depth * PI * r * r * r),
        );
        close(s.largest.point[0], center[0] + r * g[0] / m);
        close(s.largest.point[1], center[1] + r * g[1] / m);
    }
}

/// Sign convention: with V > 0 a positive Mx loads the +y side most, a positive My the −x side.
#[test]
fn which_side_gets_more() {
    let perimeter = control(
        rectangle([0.0, 0.0], [0.4, 0.4], 0.0),
        0.2,
        Corners::Rounded,
    )
    .closed(&Slab::default())
    .unwrap();
    let only = |moment_x, moment_y| {
        let loads = Loads {
            shear: 100e3,
            moment_x,
            moment_y,
        };
        perimeter.stresses(loads, 0.2, [1.0, 1.0]).unwrap()
    };
    assert!(only(10e3, 0.0).largest.point[1] > 0.39);
    assert!(only(0.0, 10e3).largest.point[0] < -0.39);
    assert!(only(-10e3, 0.0).largest.point[1] < -0.39);
}

/// Column 0.5 × 0.3 at (2, 1), perimeter with square corners at 0.2: half sides 0.45 and 0.35.
const COLUMN: Column = Column::Rectangle {
    center: [2.0, 1.0],
    size: [0.5, 0.3],
    angle: 0.0,
};

#[test]
fn edge_column_against_hand() {
    // Free edge 0.1 above the face: the legs run from y = −0.35 to 0.25 about the center.
    let slab = outline(boxed([-3.0, 6.0], [-4.0, 1.0 + 0.25]));
    let c = control(COLUMN, 0.2, Corners::Square);
    let perimeter = c.to_edges(&slab, &[2]).unwrap();
    let (bottom, h) = (0.9, 0.6);
    let length = bottom + 2.0 * h;
    let yc = (bottom * -0.35 + 2.0 * h * (-0.35 + h / 2.0)) / length;
    let p = perimeter.properties();
    close(p.length, length);
    close(p.centroid[0], 2.0);
    close(p.centroid[1], 1.0 + yc);
    let leg = h * h * h / 12.0 + h * (-0.35 + h / 2.0 - yc) * (-0.35 + h / 2.0 - yc);
    close(p.xx, bottom * (-0.35 - yc) * (-0.35 - yc) + 2.0 * leg);
    close(
        p.yy,
        bottom * bottom * bottom / 12.0 + 2.0 * h * 0.45 * 0.45,
    );
    close(p.xy, 0.0);
    // With square corners the closed perimeter cut by the edge is the same shape.
    close(c.closed(&slab).unwrap().length(), length);
    // The shear moved to the centroid adds V·(cy − yc) to Mx.
    let s = perimeter.stresses(LOADS, 0.2, [0.4, 0.4]).unwrap();
    close(s.moments[0], 0.4 * (LOADS.moment_x - LOADS.shear * yc));
    close(s.moments[1], 0.4 * LOADS.moment_y);
}

/// Corner with the right edge 0.35 beyond the face and the top edge 0.1 beyond.
fn corner_slab() -> Slab {
    outline(boxed([-3.0, 2.0 + 0.25 + 0.35], [-4.0, 1.0 + 0.15 + 0.1]))
}

#[test]
fn corner_column_against_hand() {
    let perimeter = control(COLUMN, 0.2, Corners::Square)
        .to_edges(&corner_slab(), &[1, 2])
        .unwrap();
    // An L: along y = −0.35 from x = −0.45 to 0.6, and along x = −0.45 up to y = 0.25.
    let (lx, ly) = (1.05, 0.6);
    let (hx, vy) = (-0.45 + lx / 2.0, -0.35 + ly / 2.0);
    let length = lx + ly;
    let xc = (lx * hx + ly * -0.45) / length;
    let yc = (lx * -0.35 + ly * vy) / length;
    let p = perimeter.properties();
    close(p.length, length);
    close(p.centroid[0], 2.0 + xc);
    close(p.centroid[1], 1.0 + yc);
    let square = |v: f64| v * v;
    close(
        p.xx,
        lx * square(-0.35 - yc) + ly * ly * ly / 12.0 + ly * square(vy - yc),
    );
    close(
        p.yy,
        ly * square(-0.45 - xc) + lx * lx * lx / 12.0 + lx * square(hx - xc),
    );
    close(
        p.xy,
        lx * (hx - xc) * (-0.35 - yc) + ly * (-0.45 - xc) * (vy - yc),
    );
    // About the principal axes the product vanishes and the first moment is the largest.
    let ([first, second], angle) = p.principal();
    let (s, c) = math::sin_cos(angle);
    close((p.xx - p.yy) * s * c + p.xy * (c * c - s * s), 0.0);
    close(p.xx * c * c + p.yy * s * s - 2.0 * p.xy * s * c, first);
    close(first + second, p.xx + p.yy);
    assert!(first > second);
}

#[test]
fn corner_column_with_rounded_corners_by_integration() {
    let perimeter = control(COLUMN, 0.2, Corners::Rounded)
        .to_edges(&corner_slab(), &[1, 2])
        .unwrap();
    // Along y = 0.65 from x = 1.75 to 2.6, along x = 1.55 from y = 0.85 to 1.25, and a
    // quarter arc of 0.2 about (1.75, 0.85) between them.
    let mut parts: Vec<([f64; 2], f64)> = Vec::new();
    let n = 20_000;
    for i in 0..n {
        let t = (f64::from(i) + 0.5) / f64::from(n);
        parts.push(([1.75 + t * 0.85, 0.65], 0.85 / f64::from(n)));
        parts.push(([1.55, 0.85 + t * 0.4], 0.4 / f64::from(n)));
        let (s, c) = math::sin_cos(PI + t * PI / 2.0);
        parts.push(([1.75 + 0.2 * c, 0.85 + 0.2 * s], 0.1 * PI / f64::from(n)));
    }
    let length: f64 = parts.iter().map(|(_, ds)| ds).sum();
    let xc = parts.iter().map(|(p, ds)| p[0] * ds).sum::<f64>() / length;
    let yc = parts.iter().map(|(p, ds)| p[1] * ds).sum::<f64>() / length;
    let moment = |f: &dyn Fn([f64; 2]) -> f64| parts.iter().map(|(p, ds)| f(*p) * ds).sum::<f64>();
    let p = perimeter.properties();
    close(p.length, 0.85 + 0.4 + 0.1 * PI);
    near(p.centroid[0], xc, 1e-8);
    near(p.centroid[1], yc, 1e-8);
    near(p.xx, moment(&|q| (q[1] - yc) * (q[1] - yc)), 1e-7);
    near(p.yy, moment(&|q| (q[0] - xc) * (q[0] - xc)), 1e-7);
    near(p.xy, moment(&|q| (q[0] - xc) * (q[1] - yc)), 1e-7);
}

/// The shear times the depth along the perimeter gives back V and the share of the moments.
#[test]
fn equilibrium_by_numeric_integration() {
    let mut slab = corner_slab();
    slab.openings.push(vec![[1.0, 0.0], [1.3, 0.1], [1.2, 0.3]]);
    let perimeter = control(COLUMN, 0.2, Corners::Rounded)
        .to_edges(&slab, &[1, 2])
        .unwrap();
    let (depth, fractions) = (0.21, [0.45, 0.3]);
    let s = perimeter.stresses(LOADS, depth, fractions).unwrap();
    let parts = samples(&perimeter);
    let length: f64 = parts.iter().map(|(_, ds)| ds).sum();
    let xc = parts.iter().map(|(p, ds)| p[0] * ds).sum::<f64>() / length;
    let yc = parts.iter().map(|(p, ds)| p[1] * ds).sum::<f64>() / length;
    let force = |f: &dyn Fn([f64; 2]) -> f64| {
        parts
            .iter()
            .map(|(p, ds)| s.at(*p) * depth * f(*p) * ds)
            .sum::<f64>()
    };
    let [cx, cy] = [2.0, 1.0];
    near(force(&|_| 1.0), LOADS.shear, 1e-7);
    let mx = fractions[0] * (LOADS.moment_x + LOADS.shear * (cy - yc));
    let my = fractions[1] * (LOADS.moment_y - LOADS.shear * (cx - xc));
    near(force(&|p| p[1] - yc), mx, 1e-6);
    near(-force(&|p| p[0] - xc), my, 1e-6);
    // No sample exceeds the largest or falls below the least.
    for (p, _) in &parts {
        assert!(s.at(*p) <= s.largest.stress + 1e-6 && s.at(*p) >= s.least.stress - 1e-6);
    }
}

fn rotate(p: [f64; 2], angle: f64) -> [f64; 2] {
    let (s, c) = math::sin_cos(angle);
    [c * p[0] - s * p[1], s * p[0] + c * p[1]]
}

#[test]
fn rotated_column_gives_the_same() {
    let angle = 0.7;
    let base_slab = Slab {
        outline: Some(boxed([-3.0, 6.0], [-4.0, 1.3])),
        openings: vec![boxed([2.6, 2.9], [0.5, 0.7])],
    };
    let turned_slab = Slab {
        outline: base_slab
            .outline
            .as_ref()
            .map(|o| o.iter().map(|&p| rotate(p, angle)).collect()),
        openings: base_slab
            .openings
            .iter()
            .map(|o| o.iter().map(|&p| rotate(p, angle)).collect())
            .collect(),
    };
    let base = control(COLUMN, 0.2, Corners::Rounded);
    let turned = control(
        rectangle(rotate([2.0, 1.0], angle), [0.5, 0.3], angle),
        0.2,
        Corners::Rounded,
    );
    let m = rotate([LOADS.moment_x, LOADS.moment_y], angle);
    let turned_loads = Loads {
        shear: LOADS.shear,
        moment_x: m[0],
        moment_y: m[1],
    };
    let pairs = [
        (
            base.closed(&Slab::default()).unwrap(),
            turned.closed(&Slab::default()).unwrap(),
        ),
        (
            base.to_edges(&base_slab, &[2]).unwrap(),
            turned.to_edges(&turned_slab, &[2]).unwrap(),
        ),
        (
            base.closed(&base_slab).unwrap(),
            turned.closed(&turned_slab).unwrap(),
        ),
    ];
    for (a, b) in pairs {
        let (pa, pb) = (a.properties(), b.properties());
        close(pb.length, pa.length);
        let centroid = rotate(pa.centroid, angle);
        close(pb.centroid[0], centroid[0]);
        close(pb.centroid[1], centroid[1]);
        let (ia, ta) = pa.principal();
        let (ib, tb) = pb.principal();
        close(ib[0], ia[0]);
        close(ib[1], ia[1]);
        close(math::sin_cos(2.0 * (tb - ta - angle)).0, 0.0);
        // With the same fraction about every axis the stresses turn with the column.
        let sa = a.stresses(LOADS, 0.2, [0.4, 0.4]).unwrap();
        let sb = b.stresses(turned_loads, 0.2, [0.4, 0.4]).unwrap();
        close(sb.largest.stress, sa.largest.stress);
        close(sb.least.stress, sa.least.stress);
        let spot = rotate(sa.largest.point, angle);
        close(sb.largest.point[0], spot[0]);
        close(sb.largest.point[1], spot[1]);
    }
}

#[test]
fn openings_hide_what_lies_behind() {
    let c = control(rectangle([0.0, 0.0], [0.4, 0.4], 0.0), 0.2, Corners::Square);
    let a = 0.4;
    let first = boxed([0.7, 0.9], [0.05, 0.25]);
    let length = |list: Vec<Vec<[f64; 2]>>| c.closed(&openings(list)).unwrap().length();
    // Seen from the center the opening spans from (0.9, 0.05) to (0.7, 0.25).
    close(
        length(vec![first.clone()]),
        3.2 - a * (0.25 / 0.7 - 0.05 / 0.9),
    );
    // The same opening twice, or one that overlaps, is not taken twice.
    close(
        length(vec![first.clone(), first.clone()]),
        3.2 - a * (0.25 / 0.7 - 0.05 / 0.9),
    );
    let second = boxed([0.6, 0.8], [0.15, 0.35]);
    close(
        length(vec![first.clone(), second]),
        3.2 - a * (0.35 / 0.6 - 0.05 / 0.9),
    );
    // One beyond the corner hides part of the right and of the top side.
    let corner = boxed([0.6, 1.0], [0.5, 0.9]);
    close(
        length(vec![corner]),
        3.2 - a * (1.0 - 0.5) - a * (1.0 - 0.6 / 0.9),
    );
    // A concave opening hides between its extreme vertices too.
    let hook = vec![
        [0.6, -0.2],
        [0.8, -0.2],
        [0.8, 0.3],
        [0.6, 0.3],
        [0.6, 0.2],
        [0.7, 0.2],
        [0.7, -0.1],
        [0.6, -0.1],
    ];
    close(length(vec![hook]), 3.2 - a * (0.3 / 0.6 + 0.2 / 0.6));
    // An arc behind an opening: the circle loses its share of the angle.
    let circle = control(
        Column::Circle {
            center: [0.0, 0.0],
            diameter: 0.4,
        },
        0.2,
        Corners::Rounded,
    );
    let wedge = vec![[1.0, 0.0], [1.0, 1.0], [0.8, 0.8]];
    close(
        circle.closed(&openings(vec![wedge])).unwrap().length(),
        0.4 * (2.0 * PI - PI / 4.0),
    );
}

#[test]
fn concave_slab() {
    // The slab lacks the quarter beyond x = 0.1, y = 0.25.
    let slab = outline(vec![
        [-5.0, -5.0],
        [5.0, -5.0],
        [5.0, 0.25],
        [0.1, 0.25],
        [0.1, 5.0],
        [-5.0, 5.0],
    ]);
    let c = control(rectangle([0.0, 0.0], [0.4, 0.4], 0.0), 0.2, Corners::Square);
    close(
        c.closed(&slab).unwrap().length(),
        3.2 - (0.4 - 0.25) - (0.4 - 0.1),
    );
}

/// Column 0.5 × 0.3, perimeter at 0.2 with rounded corners, free edge `e` above the face.
fn edge_at(e: f64) -> (Control, Slab) {
    let c = control(
        rectangle([0.0, 0.0], [0.5, 0.3], 0.0),
        0.2,
        Corners::Rounded,
    );
    (c, outline(boxed([-4.0, 4.0], [-4.0, 0.15 + e])))
}

#[test]
fn free_edge_where_the_closed_perimeter_is_cut() {
    let (bx, by, d) = (0.5, 0.3, 0.2);
    let full = 2.0 * (bx + by) + 2.0 * PI * d;
    let length = |e: f64| {
        let (c, slab) = edge_at(e);
        c.closed(&slab).unwrap().length()
    };
    close(length(d * (1.0 + 1e-6)), full);
    // On the edge the top side is the free edge itself and does not count.
    close(length(d), full - bx);
    let (c, _) = edge_at(d);
    let below = outline(boxed([-4.0, 4.0], [-0.15 - d, 4.0]));
    close(c.closed(&below).unwrap().length(), full - bx);
    let e = 0.15;
    close(
        length(e),
        bx + 2.0 * by + PI * d + 2.0 * d * math::asin(e / d),
    );
    close(
        length(d * (1.0 - 1e-6)),
        bx + 2.0 * by + PI * d + 2.0 * d * math::asin(1.0 - 1e-6),
    );
}

#[test]
fn free_edge_where_the_shortest_changes_shape() {
    let (bx, by, d) = (0.5, 0.3, 0.2);
    let full = 2.0 * (bx + by) + 2.0 * PI * d;
    let to_edge = |e: f64| bx + PI * d + 2.0 * (by + e);
    // The two are equal with the edge at (bx + πd) / 2 from the face.
    let at = (bx + PI * d) / 2.0;
    close(to_edge(at), full);
    for (e, expected, pieces) in [
        (at * (1.0 - 1e-6), to_edge(at * (1.0 - 1e-6)), 7),
        (at * (1.0 + 1e-6), full, 8),
    ] {
        let (c, slab) = edge_at(e);
        let shortest = c.shortest(&slab, &[&[2]]).unwrap();
        close(shortest.length(), expected);
        assert_eq!(shortest.pieces.len(), pieces);
        close(c.to_edges(&slab, &[2]).unwrap().length(), to_edge(e));
    }
}

#[test]
fn nothing_left() {
    let bars = vec![
        boxed([0.6, 0.7], [-100.0, 100.0]),
        boxed([-0.7, -0.6], [-100.0, 100.0]),
        boxed([-100.0, 100.0], [0.6, 0.7]),
        boxed([-100.0, 100.0], [-0.7, -0.6]),
    ];
    let c = control(
        rectangle([0.0, 0.0], [0.4, 0.4], 0.0),
        0.2,
        Corners::Rounded,
    );
    code(c.closed(&openings(bars)), "ENG-E-0010");
}

#[test]
fn reinforcement_by_equilibrium() {
    // A crack at 45° through 0.2 m crosses two rows 0.1 m apart: 2 · 400 mm² · 500 MPa.
    let studs = Reinforcement {
        area: 400e-6,
        spacing: 0.1,
        strength: 500e6,
        cot: 1.0,
    };
    close(
        studs.stress(3.0).unwrap(),
        2.0 * 400e-6 * 500e6 / (3.0 * 0.2),
    );
    let flatter = Reinforcement { cot: 1.5, ..studs };
    close(
        flatter.stress(3.0).unwrap(),
        1.5 * studs.stress(3.0).unwrap(),
    );
    code(
        Reinforcement {
            spacing: 0.0,
            ..studs
        }
        .stress(3.0),
        "ENG-E-0010",
    );
    code(studs.stress(f64::NAN), "ENG-E-0008");
}

#[test]
fn errors() {
    let column = rectangle([0.0, 0.0], [0.4, 0.4], 0.0);
    let good = control(column, 0.2, Corners::Rounded);
    let interior = Slab::default();
    code(
        control(column, -0.1, Corners::Rounded).closed(&interior),
        "ENG-E-0010",
    );
    code(
        control(
            rectangle([f64::NAN, 0.0], [0.4, 0.4], 0.0),
            0.2,
            Corners::Rounded,
        )
        .closed(&interior),
        "ENG-E-0008",
    );
    code(
        control(
            rectangle([0.0, 0.0], [0.0, 0.4], 0.0),
            0.2,
            Corners::Rounded,
        )
        .closed(&interior),
        "ENG-E-0010",
    );
    code(
        control(
            Column::Circle {
                center: [0.0, 0.0],
                diameter: -1.0,
            },
            0.2,
            Corners::Rounded,
        )
        .closed(&interior),
        "ENG-E-0010",
    );
    // Openings that hold or touch the center.
    code(
        good.closed(&openings(vec![boxed([-1.0, 1.0], [-1.0, 1.0])])),
        "ENG-E-0010",
    );
    code(
        good.closed(&openings(vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]])),
        "ENG-E-0010",
    );
    code(
        good.closed(&openings(vec![vec![[-1.0, 0.0], [1.0, 0.0], [1.0, 1.0]]])),
        "ENG-E-0010",
    );
    // Outlines that leave the center out, cross themselves, or are too short.
    code(
        good.closed(&outline(boxed([1.0, 2.0], [1.0, 2.0]))),
        "ENG-E-0010",
    );
    code(
        good.closed(&outline(vec![
            [-2.0, -2.0],
            [2.0, 2.0],
            [2.0, -2.0],
            [-2.0, 2.0],
        ])),
        "ENG-E-0010",
    );
    code(
        good.closed(&outline(vec![[-2.0, -2.0], [2.0, 2.0]])),
        "ENG-E-0010",
    );
    code(
        good.closed(&outline(vec![
            [-2.0, -2.0],
            [2.0, -2.0],
            [f64::INFINITY, 2.0],
        ])),
        "ENG-E-0008",
    );
    // Free edges.
    let slab = outline(boxed([-2.0, 2.0], [-2.0, 2.0]));
    code(good.to_edges(&interior, &[0]), "ENG-E-0010");
    code(good.to_edges(&slab, &[]), "ENG-E-0010");
    code(good.to_edges(&slab, &[4]), "ENG-E-0010");
    code(good.to_edges(&slab, &[0, 1, 2]), "ENG-E-0010");
    code(good.to_edges(&slab, &[0, 2]), "ENG-E-0010");
    code(good.shortest(&slab, &[&[1], &[0, 2]]), "ENG-E-0010");
    // Stresses.
    let perimeter = good.closed(&interior).unwrap();
    code(perimeter.stresses(LOADS, 0.0, [0.4, 0.4]), "ENG-E-0010");
    code(perimeter.stresses(LOADS, 0.2, [1.5, 0.4]), "ENG-E-0010");
    code(perimeter.stresses(LOADS, 0.2, [0.4, -0.1]), "ENG-E-0010");
    code(
        perimeter.stresses(
            Loads {
                shear: f64::NAN,
                ..LOADS
            },
            0.2,
            [0.4, 0.4],
        ),
        "ENG-E-0008",
    );
    // A straight perimeter carries shear but no moment.
    let line = Perimeter {
        center: [0.0, 0.0],
        pieces: vec![Piece::Line {
            start: [-1.0, 0.5],
            end: [1.0, 0.5],
        }],
    };
    code(line.stresses(LOADS, 0.2, [0.4, 0.4]), "ENG-E-0010");
    close(
        line.stresses(LOADS, 0.2, [0.0, 0.0]).unwrap().uniform,
        LOADS.shear / (2.0 * 0.2),
    );
}
