//! Cylindrical walls, rectangular cells and flotation.
use engine_core::math;
use engine_geo::earth_pressure::{Distribution, Segment};
use engine_geo::footing::Plan;
use engine_hydro::tank::*;

fn wall(top: Edge, base: Edge) -> Wall {
    Wall {
        radius: 9.0,
        height: 6.0,
        young: 30e9,
        poisson: 0.2,
        expansion: 1e-5,
        top,
        base,
    }
}

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance, "{a} against {b}");
}

/// Liquid with its surface at 1 m, ground pushing inward from 2 m, and a jump at 3.5 m.
fn rough_pressure() -> Distribution {
    let s = |top, bottom, at_top, at_bottom| Segment {
        top,
        bottom,
        at_top,
        at_bottom,
    };
    Distribution::new(vec![
        s(1.0, 2.0, 0.0, 10e3),
        s(2.0, 3.5, 10e3, 14e3),
        s(3.5, 6.0, -8e3, 20e3),
    ])
    .unwrap()
}

/// The solution meets the equations of the shell, taken by differences, and its edges.
fn check_equations(
    w: &Wall,
    at: &dyn Fn(f64) -> WallForces,
    thickness: &dyn Fn(f64) -> f64,
    pressure: &dyn Fn(f64) -> f64,
    heat: Temperature,
) {
    let h = 1e-3;
    for depth in [0.3, 0.9, 1.7, 2.6, 3.3, 3.8, 4.9, 5.9] {
        let (a, f, b) = (at(depth - h), at(depth), at(depth + h));
        let t = thickness(depth);
        let bending = w.young * t * t * t / (12.0 * (1.0 - w.poisson * w.poisson));
        let hot = (1.0 + w.poisson) * w.expansion * heat.inner_minus_outer / t;
        let slope = |x: f64, y: f64| (y - x) / (2.0 * h);
        near(slope(a.displacement, b.displacement), f.rotation, 1e-9);
        near(
            bending * (hot - slope(a.rotation, b.rotation)),
            f.moment,
            2.0,
        );
        near(-slope(a.moment, b.moment), f.shear, 2.0);
        near(
            slope(a.shear, b.shear),
            pressure(depth) - f.hoop / w.radius,
            2.0,
        );
        let strain = f.displacement / w.radius - w.expansion * heat.mean;
        near(f.hoop, w.young * t * strain, 1e-3);
        near(
            f.hoop_moment,
            w.poisson * f.moment + (1.0 - w.poisson) * bending * hot,
            1e-6,
        );
    }
    for (edge, depth) in [(w.top, 0.0), (w.base, w.height)] {
        let f = at(depth);
        match edge {
            Edge::Free => {
                near(f.moment, 0.0, 1e-4);
                near(f.shear, 0.0, 1e-4);
            }
            Edge::Hinged => {
                near(f.displacement, 0.0, 1e-15);
                near(f.moment, 0.0, 1e-4);
            }
            Edge::Elastic { rotation } => {
                near(f.displacement, 0.0, 1e-15);
                let turn = if depth == 0.0 { -1.0 } else { 1.0 };
                near(f.moment, turn * rotation * f.rotation, 1e-3);
                assert!(f.moment.abs() > 100.0);
            }
            Edge::Fixed => {
                near(f.displacement, 0.0, 1e-15);
                near(f.rotation, 0.0, 1e-15);
            }
        }
    }
}

const SPRING: Edge = Edge::Elastic { rotation: 4e7 };

const EDGES: [(Edge, Edge); 6] = [
    (Edge::Free, SPRING),
    (SPRING, Edge::Hinged),
    (Edge::Free, Edge::Fixed),
    (Edge::Free, Edge::Hinged),
    (Edge::Hinged, Edge::Free),
    (Edge::Fixed, Edge::Hinged),
];

const HEAT: Temperature = Temperature {
    mean: 12.0,
    inner_minus_outer: -7.0,
};

fn rough_value(depth: f64) -> f64 {
    rough_pressure()
        .segments()
        .iter()
        .find(|s| s.top <= depth && depth < s.bottom)
        .map_or(0.0, |s| {
            s.at_top + (s.at_bottom - s.at_top) * (depth - s.top) / (s.bottom - s.top)
        })
}

#[test]
fn uniform_wall_meets_the_equations_with_any_edges_pressure_and_heat() {
    for (top, base) in EDGES {
        let w = wall(top, base);
        let s = w
            .solve_uniform(0.25, Some(&rough_pressure()), HEAT)
            .unwrap();
        check_equations(&w, &|x| s.at(x).unwrap(), &|_| 0.25, &rough_value, HEAT);
    }
}

#[test]
fn varying_wall_meets_the_equations_with_a_taper_and_a_step() {
    let points = [[0.0, 0.2], [3.0, 0.26], [3.0, 0.35], [6.0, 0.5]];
    let thickness = |x: f64| {
        if x < 3.0 {
            0.2 + 0.02 * x
        } else {
            0.35 + 0.05 * (x - 3.0)
        }
    };
    for (top, base) in EDGES {
        let w = wall(top, base);
        let s = w
            .solve_varying(&points, Some(&rough_pressure()), HEAT)
            .unwrap();
        check_equations(&w, &|x| s.at(x).unwrap(), &thickness, &rough_value, HEAT);
        // Moment and shear go through the step; the ring force jumps with the thickness.
        let (a, b) = (s.at(3.0 - 1e-9).unwrap(), s.at(3.0).unwrap());
        near(a.moment, b.moment, 1e-3);
        near(a.shear, b.shear, 1e-3);
    }
}

#[test]
fn varying_wall_tends_to_the_exact_one() {
    for (thickness, height) in [(0.25, 6.0), (0.02, 30.0), (1.5, 0.8)] {
        for (top, base) in EDGES {
            let w = Wall {
                height,
                ..wall(top, base)
            };
            let p = hydrostatic(0.1 * height, height, 9.81e3).unwrap();
            let a = w.solve_uniform(thickness, Some(&p), HEAT).unwrap();
            let b = w
                .solve_varying(&[[0.0, thickness], [height, thickness]], Some(&p), HEAT)
                .unwrap();
            let all: Vec<_> = (0..=40)
                .map(|i| height * f64::from(i) / 40.0)
                .map(|x| (a.at(x).unwrap(), b.at(x).unwrap()))
                .collect();
            for get in [
                |f: &WallForces| f.hoop,
                |f: &WallForces| f.moment,
                |f: &WallForces| f.shear,
            ] {
                let largest = all.iter().fold(0.0_f64, |m, (a, _)| m.max(get(a).abs()));
                for (a, b) in &all {
                    near(get(a), get(b), 1e-8 * largest);
                }
            }
        }
    }
}

#[test]
fn fixed_foot_of_a_tall_wall_is_that_of_the_textbook() {
    // M = (1 − 1/βH)·γ·R·H·t/√(12(1 − ν²)), exact but for e^-βH.
    let w = Wall {
        height: 40.0,
        ..wall(Edge::Free, Edge::Fixed)
    };
    let t = 0.3;
    let s = w
        .solve_uniform(
            t,
            Some(&hydrostatic(0.0, 40.0, 1e4).unwrap()),
            Temperature::default(),
        )
        .unwrap();
    let k = math::sqrt(12.0 * (1.0 - 0.04));
    let beta = math::sqrt(k / (2.0 * w.radius * t));
    let foot = s.at(40.0).unwrap();
    let expected = -(1.0 - 1.0 / (beta * 40.0)) * 1e4 * w.radius * 40.0 * t / k;
    near(foot.moment / expected, 1.0, 1e-9);
    // Far from the edges only the rings work.
    near(
        s.at(15.0).unwrap().hoop / (1e4 * 15.0 * w.radius),
        1.0,
        1e-3,
    );
}

#[test]
fn coefficients_published_for_circular_concrete_tanks() {
    // Rings and moments for H²/(D·t) = 3 with a triangular load, free top, and the base fixed
    // (tables A-1, A-2, A-12) and hinged (A-5) of the PCA method, as a worked example of the
    // University of Colorado lists them, from the top to 0.9H.
    let rings = [
        [
            0.134, 0.203, 0.267, 0.322, 0.357, 0.362, 0.330, 0.262, 0.157, 0.052,
        ],
        [
            0.074, 0.179, 0.281, 0.375, 0.449, 0.506, 0.519, 0.479, 0.375, 0.210,
        ],
    ];
    let moments = [
        0.0, 0.0006, 0.0024, 0.0047, 0.0071, 0.0090, 0.0097, 0.0077, 0.0012, -0.0119,
    ];
    let (h, radius) = (16.0, 45.0);
    for (base, rings) in [Edge::Fixed, Edge::Hinged].into_iter().zip(rings) {
        let w = Wall {
            radius,
            height: h,
            ..wall(Edge::Free, base)
        };
        let p = hydrostatic(0.0, h, 1.0).unwrap();
        let s = w
            .solve_uniform(h * h / (6.0 * radius), Some(&p), Temperature::default())
            .unwrap();
        for (i, ring) in rings.into_iter().enumerate() {
            let f = s.at(h * i as f64 / 10.0).unwrap();
            near(f.hoop / (h * radius), ring, 0.0045);
            if base == Edge::Fixed {
                near(f.moment / (h * h * h), moments[i], 0.0002);
            }
        }
        let foot = s.at(h).unwrap();
        if base == Edge::Fixed {
            near(foot.moment / (h * h * h), -0.0333, 0.0001);
            near(foot.shear / (h * h), 0.262, 0.0002);
        }
    }
}

#[test]
fn heat() {
    // A free wall that warms evenly has no force.
    let w = Wall {
        height: 30.0,
        ..wall(Edge::Free, Edge::Free)
    };
    let even = Temperature {
        mean: 20.0,
        inner_minus_outer: 0.0,
    };
    let f = w.solve_uniform(0.3, None, even).unwrap().at(11.0).unwrap();
    near(f.displacement, 1e-5 * 20.0 * w.radius, 1e-15);
    near(f.hoop, 0.0, 1e-6);
    // Inner face warmer by 10 K: E·α·ΔT/2(1 − ν) of tension outside, far from the edges, and
    // 1 − ν + √((1 − ν²)/3) times that along the ring at a free edge.
    let through = Temperature {
        mean: 0.0,
        inner_minus_outer: 10.0,
    };
    let (t, nu): (f64, f64) = (0.3, 0.2);
    let s = w.solve_uniform(t, None, through).unwrap();
    let stress = w.young * w.expansion * 10.0 / (2.0 * (1.0 - nu));
    let middle = s.at(15.0).unwrap();
    near(middle.moment * 6.0 / (t * t), stress, 1e-3 * stress);
    near(middle.hoop_moment * 6.0 / (t * t), stress, 1e-3 * stress);
    for depth in [0.0, 30.0] {
        let edge = s.at(depth).unwrap();
        let outside = edge.hoop / t + edge.hoop_moment * 6.0 / (t * t);
        let factor = 1.0 - nu + math::sqrt((1.0 - nu * nu) / 3.0);
        near(outside / stress, factor, 1e-6);
    }
}

#[test]
fn wall_data_that_do_not_serve() {
    let w = wall(Edge::Free, Edge::Fixed);
    let none = Temperature::default();
    let short = hydrostatic(0.0, 5.0, 1e4).unwrap();
    let cases = [
        w.solve_uniform(0.25, Some(&short), none).err(),
        w.solve_uniform(9.0, None, none).err(),
        w.solve_uniform(0.0, None, none).err(),
        Wall { poisson: 0.5, ..w }
            .solve_uniform(0.2, None, none)
            .err(),
        w.solve_varying(&[[0.0, 0.2]], None, none).err(),
        w.solve_varying(&[[0.0, 0.2], [5.0, 0.2]], None, none).err(),
        w.solve_varying(
            &[[0.0, 0.2], [4.0, 0.2], [3.0, 0.2], [6.0, 0.2]],
            None,
            none,
        )
        .err(),
        w.solve_uniform(0.2, None, none).unwrap().at(6.1).err(),
        hydrostatic(6.0, 6.0, 1e4).err(),
    ];
    for error in cases {
        assert_eq!(error.expect("an error").code, "ENG-E-0010");
    }
    let nan = Wall {
        young: f64::NAN,
        ..w
    };
    assert_eq!(
        nan.solve_uniform(0.2, None, none).unwrap_err().code,
        "ENG-E-0008"
    );
}

#[test]
fn cells_of_a_rectangular_tank() {
    let tank = Cells {
        along_x: vec![4.0, 6.0, 5.0],
        along_y: vec![3.0, 7.0],
        height: 4.0,
    };
    let outside = Distribution::linear(4.0, 0.0, 30e3).unwrap();
    // 2 × 3 walls across x and 3 × 2 across y inside or at one end, plus the first ones.
    let force = |d: &Option<Distribution>| d.as_ref().map_or(0.0, |d| d.resultant().unwrap().force);
    let full = tank.depths(Filling::Full, 3.0);
    let walls = tank.walls(&full, 1e4, Some(&outside)).unwrap();
    assert_eq!(walls.len(), 4 * 2 + 3 * 3);
    let length: f64 = walls.iter().map(|w| w.span).sum();
    near(length, 4.0 * 10.0 + 3.0 * 15.0, 1e-12);
    for w in &walls {
        near(force(&w.inside), 1e4 * 9.0 / 2.0, 1e-9);
        let behind = if w.neighbor == Neighbor::Outside {
            60e3
        } else {
            45e3
        };
        near(force(&w.behind), behind, 1e-9);
    }
    // Chessboard: each inner wall is loaded on one side, and the other filling swaps it.
    let one = tank.depths(Filling::Alternate, 3.0);
    let other = tank.depths(Filling::AlternateOther, 3.0);
    assert_eq!(one, [3.0, 0.0, 3.0, 0.0, 3.0, 0.0]);
    let (a, b) = (
        tank.walls(&one, 1e4, None).unwrap(),
        tank.walls(&other, 1e4, None).unwrap(),
    );
    for (a, b) in a.iter().zip(&b) {
        if a.neighbor != Neighbor::Outside {
            assert!(a.inside.is_some() != a.behind.is_some());
            assert!(a.inside.is_some() != b.inside.is_some());
        }
    }
    // Weight and moments of the alternate filling, by hand.
    let load = tank.liquid_load(&one, 1e4).unwrap();
    let parts = [(12.0, 2.0, 1.5), (15.0, 12.5, 1.5), (42.0, 7.0, 6.5)];
    let sum = |f: fn(&(f64, f64, f64)) -> f64| 3e4 * parts.iter().map(f).sum::<f64>();
    near(load.n, sum(|p| p.0), 1e-6);
    near(load.my, sum(|p| p.0 * p.1), 1e-6);
    near(load.mx, -sum(|p| p.0 * p.2), 1e-6);
    let empty = tank.depths(Filling::Empty, 3.0);
    assert_eq!(tank.liquid_load(&empty, 1e4).unwrap().n, 0.0);
    assert!(tank.walls(&[3.0; 5], 1e4, None).is_err());
    assert!(tank.walls(&[4.1; 6], 1e4, None).is_err());
}

#[test]
fn flotation_by_hand() {
    let plan = Plan::rectangle(5.0, 8.0, [0.0, 0.0], 0.0).unwrap();
    let f = flotation(&plan, 1.2e6, 2.5, 1e4).unwrap();
    near(f.check.buoyancy, 1e6, 1e-6);
    near(f.lifting_head, 3.0, 1e-12);
    let limit = flotation(&plan, 1.2e6, f.lifting_head, 1e4).unwrap().check;
    near(limit.demand, limit.resistance, 1e-6);
}

#[test]
fn a_spring_at_the_base_goes_from_hinged_to_fixed() {
    let water = hydrostatic(0.0, 6.0, 1e4).unwrap();
    let foot = |base| {
        let w = wall(Edge::Free, base);
        let s = w.solve_uniform(0.25, Some(&water), HEAT).unwrap();
        s.at(6.0).unwrap()
    };
    let elastic = |rotation| foot(Edge::Elastic { rotation });
    let (fixed, hinged) = (foot(Edge::Fixed), foot(Edge::Hinged));
    near(elastic(0.0).rotation / hinged.rotation, 1.0, 1e-12);
    near(elastic(1e25).moment / fixed.moment, 1.0, 1e-9);
    let middle = elastic(4e7).moment;
    assert!(middle < 0.0 && middle > fixed.moment);
}

#[test]
fn largest_values_along_a_wall() {
    // Two loads together, with a step in the thickness, against a finer search.
    let points = [[0.0, 0.2], [3.0, 0.2], [3.0, 0.35], [6.0, 0.35]];
    let w = wall(Edge::Free, Edge::Fixed);
    let one = w
        .solve_varying(&points, Some(&rough_pressure()), Temperature::default())
        .unwrap();
    let water = hydrostatic(0.5, 6.0, 1e4).unwrap();
    let two = w
        .solve_varying(&points, Some(&water), Temperature::default())
        .unwrap();
    let at = |x: f64| {
        Ok(WallForces::combine(&[
            (1.3, one.at(x)?),
            (-0.9, two.at(x)?),
        ]))
    };
    let peaks = w.peaks(0.2, &[2.0, 3.0, 3.5], at).unwrap();
    let all: Vec<_> = (0..=60_000)
        .map(|i| at(f64::from(i) * 1e-4).unwrap())
        .collect();
    let most = |get: fn(&WallForces) -> f64| all.iter().map(get).fold(f64::MIN, f64::max);
    let same = |peak: Option<Peak>, value: f64| near(peak.unwrap().value / value, 1.0, 1e-6);
    same(peaks.hoop_tension, most(|w| w.hoop));
    same(peaks.hoop_compression, -most(|w| -w.hoop));
    same(peaks.outer_moment, most(|w| w.moment));
    same(peaks.inner_moment, -most(|w| -w.moment));
    near(
        peaks.shear.unwrap().value.abs() / most(|w| w.shear.abs()),
        1.0,
        1e-6,
    );
    // A wall that only warms evenly between free edges has none.
    let even = Temperature {
        mean: 10.0,
        inner_minus_outer: 0.0,
    };
    let w = wall(Edge::Free, Edge::Free);
    let s = w.solve_uniform(0.2, None, even).unwrap();
    let peaks = w.peaks(0.2, &[], |x| s.at(x)).unwrap();
    assert!(peaks.displacement.is_some() && peaks.hoop_tension.is_none());
    assert!(peaks.outer_moment.is_none() && peaks.shear.is_none());
    // Pressure just below a jump.
    near(pressure_at(&rough_pressure(), 3.5), -8e3, 1e-9);
    near(pressure_at(&rough_pressure(), 6.0), 20e3, 1e-9);
    near(pressure_at(&rough_pressure(), 0.5), 0.0, 0.0);
}
