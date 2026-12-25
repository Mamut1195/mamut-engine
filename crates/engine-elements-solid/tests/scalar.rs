//! Seepage and heat against exact solutions, and the loads they put on the solid.
mod common;
use common::*;
use engine_core::math;
use engine_elements_solid::heat::*;
use engine_elements_solid::seepage::*;
use engine_elements_solid::*;
use std::sync::Arc;

const CELLS: [Cell; 3] = [Cell::Quad4, Cell::Quad8, Cell::Tri6];
const SLICE: Domain = Domain::PlaneStrain { thickness: 1.0 };

fn k(value: f64) -> Conductivity {
    Conductivity::isotropic(value).unwrap()
}

#[test]
fn a_rectangular_dam_leaks_what_dupuit_says_and_its_water_leaves_above_the_tail_water() {
    // Charny proved Dupuit's discharge k (H² − h²)/2L exact. It is also exact on any mesh here.
    for (l, high, low, n) in [(9.0, 6.0, 1.2, [15, 20]), (0.5, 1.0, 0.5, [16, 24])] {
        for cell in CELLS {
            let mesh = mesh(SLICE, grid(cell, n, |a, b| [l * a, high * b]));
            let mut boundary = SeepageBoundary::default();
            for (i, x) in mesh.nodes().iter().enumerate() {
                if x[0] == 0.0 {
                    boundary.heads.push((i, high));
                } else if near(x[0], l) && x[1] < low + 1e-9 {
                    boundary.heads.push((i, low));
                } else if near(x[0], l) {
                    boundary.seepage_nodes.push(i);
                }
            }
            let upstream = mesh.nodes_where(|x| x[0] == 0.0);
            let flow = unconfined(&mesh, &[k(1e-6)], &boundary).unwrap();
            let q = 1e-6 * (high * high - low * low) / (2.0 * l);
            assert!((flow.discharge(&upstream).unwrap() / q - 1.0).abs() < 1e-8);
            // All that enters leaves.
            assert!(flow.inflow.iter().sum::<f64>().abs() < 1e-12 * q);
            // Published exit of the narrow dam: 0.6624. The surface falls steeply towards it.
            let last = flow
                .free_surface(&mesh)
                .into_iter()
                .filter(|x| near(x[0], l - l / n[0] as f64))
                .map(|x| x[1])
                .fold(0.0, f64::max);
            assert!(l > 1.0 || (0.65..0.71).contains(&last), "{cell:?} {last}");
            // The pressure falls to zero above it.
            let top = node_at(&mesh, [l, high, 0.0]);
            assert_eq!(flow.pore_pressure(&mesh, 1e4)[top], 0.0);
        }
    }
}

#[test]
fn a_drain_under_a_dam_follows_kozeny_parabola() {
    // x + iy = −(φ + iψ)²/2s: free surface at ψ = s, discharge k·s, drain from the origin.
    // The mesh follows φ and ψ up to 1.45 s, so the surface cuts through its elements.
    let (head, s) = (4.0, 1.0);
    for cell in CELLS {
        let mut errors = Vec::new();
        for m in [1, 2] {
            let mesh = mesh(
                SLICE,
                grid(cell, [10 * m, 8 * m], |a, b| {
                    let (p, q) = (head * (1.0 - a), 1.45 * s * b);
                    [-(p * p - q * q) / 2.0 / s, p * q / s]
                }),
            );
            let mut boundary = SeepageBoundary::default();
            for (i, x) in mesh.nodes().iter().enumerate() {
                let phi = math::sqrt((s * (math::hypot(x[0], x[1]) - x[0])).max(0.0));
                if near(phi, head) && x[1] <= head {
                    boundary.heads.push((i, head));
                } else if x[0] >= 0.0 && x[1].abs() < 1e-12 {
                    boundary.seepage_nodes.push(i);
                }
            }
            let entry: Vec<usize> = boundary.heads.iter().map(|h| h.0).collect();
            let flow = unconfined(&mesh, &[k(2.0)], &boundary).unwrap();
            let q = flow.discharge(&entry).unwrap() / (2.0 * s) - 1.0;
            let surface = flow
                .free_surface(&mesh)
                .iter()
                .filter(|x| x[1] > 1.0)
                .map(|x| (x[1] - math::sqrt(s * s - 2.0 * s * x[0])).abs())
                .fold(0.0, f64::max);
            errors.push((q.abs(), surface));
        }
        assert!(
            errors[1].0 < 0.007 && errors[1].1 < 0.12,
            "{cell:?} {errors:?}"
        );
    }
}

#[test]
fn confined_flow_to_a_well_and_across_tilted_layers() {
    // Thiem: Q = 2π k b (h2 − h1)/ln(r2/r1), graded mesh.
    let mesh_well = mesh(
        Domain::Axisymmetric,
        grid(Cell::Quad8, [6, 2], |a, b| {
            [0.5 * math::powf(40.0, a), 3.0 * b]
        }),
    );
    let on = |r: f64| mesh_well.nodes_where(move |x| near(x[0], r));
    let mut boundary = SeepageBoundary::default();
    boundary.heads.extend(on(0.5).into_iter().map(|n| (n, 8.0)));
    boundary
        .heads
        .extend(on(20.0).into_iter().map(|n| (n, 12.0)));
    let flow = confined(&mesh_well, &[k(1e-4)], &boundary).unwrap();
    let q = 2.0 * PI * 1e-4 * 3.0 * 4.0 / math::ln(40.0);
    assert!((flow.discharge(&on(0.5)).unwrap() / -q - 1.0).abs() < 2e-3);
    // Layers at 30°, unit gradient along X imposed on every side: v = −K·i.
    let (s, c) = math::sin_cos(PI / 6.0);
    let layered = Conductivity::principal([9e-5, 1e-5, 5e-5], [c, s, 0.0], [-s, c, 0.0]).unwrap();
    let square = mesh(SLICE, grid(Cell::Tri6, [2, 2], |a, b| [a, b]));
    let heads = square
        .nodes()
        .iter()
        .enumerate()
        .filter(|(_, x)| x[0] * x[1] * (1.0 - x[0]) * (1.0 - x[1]) == 0.0)
        .map(|(n, x)| (n, 10.0 + x[0]))
        .collect();
    let boundary = SeepageBoundary {
        heads,
        ..Default::default()
    };
    let flow = confined(&square, &[layered], &boundary).unwrap();
    for p in flow.points.iter().flatten() {
        assert!((p.flow[0] + 9e-5 * c * c + 1e-5 * s * s).abs() < 1e-15);
        assert!((p.flow[1] + 8e-5 * c * s).abs() < 1e-15);
    }
}

#[test]
fn upward_flow_lightens_the_ground() {
    // Column with gradient i upwards: σ′ = −(γ − γw − i γw) z. The same mesh solves both.
    let (gamma, water, depth, gradient) = (19e3, 1e4, 4.0, 0.5);
    for cell in CELLS {
        let mesh = mesh(SLICE, grid(cell, [2, 5], |a, b| [a, depth * b]));
        let bottom = mesh.nodes_where(|x| x[1] == 0.0);
        let top = mesh.nodes_where(|x| near(x[1], depth));
        let mut boundary = SeepageBoundary::default();
        let below = depth * (1.0 + gradient);
        boundary.heads.extend(bottom.iter().map(|&n| (n, below)));
        boundary.heads.extend(top.iter().map(|&n| (n, depth)));
        let flow = confined(&mesh, &[k(1e-5)], &boundary).unwrap();
        let mut supports: Vec<_> = bottom.iter().map(|&n| hold(n, 1, 0.0)).collect();
        let sides = mesh.nodes_where(|x| x[0] == 0.0 || near(x[0], 1.0));
        supports.extend(sides.into_iter().map(|n| hold(n, 0, 0.0)));
        let soil = SolidMaterial::new(
            Arc::new(Elastic::isotropic(20e6, 0.3).unwrap()),
            gamma / 10.0,
            0.0,
        );
        let pore_pressure = flow.pore_pressure(&mesh, water);
        let problem = SolidProblem::new(mesh, &[soil.unwrap()], &supports).unwrap();
        let state = solve(
            &problem,
            &SolidLoads {
                acceleration: [0.0, -10.0, 0.0],
                pore_pressure: Some(pore_pressure),
                ..Default::default()
            },
        );
        for (e, points) in problem.elements().iter().zip(&state.points) {
            // The mean of the element is exact; a point of a linear one is not.
            let (mut found, mut exact, mut volume) = (0.0, 0.0, 0.0);
            for ((x, v), p) in e.points().zip(points) {
                found += p.stress[1] * v;
                exact -= (gamma - water - gradient * water) * (depth - x[1]) * v;
                volume += v;
            }
            assert!((found - exact).abs() / volume < 1e-3 * gamma, "{cell:?}");
        }
    }
}

/// Wall of 0.1 m with both faces at zero and a uniform source, by its Fourier series.
fn wall(x: f64, t: f64, l: f64, q: f64, conductivity: f64, capacity: f64) -> f64 {
    let a = conductivity / capacity;
    let steady = q * x * (l - x) / 2.0 / conductivity;
    let decay: f64 = (0..60)
        .map(|i| {
            let n = (2 * i + 1) as f64;
            let w = n * PI / l;
            4.0 * q * l * l / conductivity / math::powi(n * PI, 3)
                * math::sin(w * x)
                * math::exp(-a * w * w * t)
        })
        .sum();
    steady - decay
}

fn concrete(release: Option<HeatRelease>) -> HeatMaterial {
    HeatMaterial {
        conductivity: k(2.0),
        capacity: 2.4e6,
        release,
    }
}

#[test]
fn a_heated_wall_follows_its_series_with_second_order_in_time() {
    let (l, q, end) = (0.4, 500.0, 6.0 * 3600.0);
    for (cell, n, limit) in [
        (Cell::Quad4, 32, 1.2e-3),
        (Cell::Quad8, 8, 1e-3),
        (Cell::Tri6, 8, 1e-3),
    ] {
        let mesh = mesh(SLICE, grid(cell, [n, 1], |a, b| [l * a, 0.05 * b]));
        let cold: Vec<_> = mesh
            .nodes_where(|x| x[0] == 0.0 || near(x[0], l))
            .into_iter()
            .map(|n| (n, 0.0))
            .collect();
        let middle = node_at(&mesh, [l / 2.0, 0.0, 0.0]);
        let mut problem = HeatProblem::new(mesh, vec![concrete(None)]).unwrap();
        let conditions = |_: f64| HeatConditions {
            temperatures: cold.clone(),
            generation: vec![q],
            ..Default::default()
        };
        let mut at_end = Vec::new();
        for steps in [4, 8, 64] {
            let count = problem.mesh().nodes().len();
            let mut state = problem.initial_state(vec![0.0; count]).unwrap();
            for _ in 0..steps {
                state = problem
                    .advance(&state, end / steps as f64, &conditions)
                    .unwrap();
            }
            at_end.push(state.temperatures[middle]);
        }
        let exact = wall(l / 2.0, end, l, q, 2.0, 2.4e6);
        assert!(
            (at_end[2] / exact - 1.0).abs() < limit,
            "{cell:?} {at_end:?} {exact}"
        );
        let ratio = (at_end[0] - at_end[2]) / (at_end[1] - at_end[2]);
        assert!(ratio.abs() > 3.4, "{cell:?} {ratio} {at_end:?}");
        // In the end it is the steady parabola.
        let steady = problem.steady(&conditions(0.0)).unwrap();
        assert!((steady[middle] / (q * l * l / 16.0) - 1.0).abs() < 1e-9);
    }
}

#[test]
fn nafems_heat_tests() {
    // T3: bar of 0.1 m, one end at 0 and the other at 100 sin(πt/40); 36.60 at 0.08 m and 32 s.
    let steel = HeatMaterial {
        conductivity: k(35.0),
        capacity: 7200.0 * 440.5,
        release: None,
    };
    let bar = mesh(
        SLICE,
        grid(Cell::Quad8, [10, 1], |a, b| [0.1 * a, 0.01 * b]),
    );
    let (cold, hot) = (
        bar.nodes_where(|x| x[0] == 0.0),
        bar.nodes_where(|x| near(x[0], 0.1)),
    );
    let probe = node_at(&bar, [0.08, 0.0, 0.0]);
    let count = bar.nodes().len();
    let mut problem = HeatProblem::new(bar, vec![steel]).unwrap();
    let mut state = problem.initial_state(vec![0.0; count]).unwrap();
    let conditions = |t: f64| HeatConditions {
        temperatures: (cold.iter().map(|&n| (n, 0.0)))
            .chain(hot.iter().map(|&n| (n, 100.0 * math::sin(PI * t / 40.0))))
            .collect(),
        ..Default::default()
    };
    for _ in 0..32 {
        state = problem.advance(&state, 1.0, &conditions).unwrap();
    }
    assert!(
        (state.temperatures[probe] - 36.60).abs() < 0.02,
        "{}",
        state.temperatures[probe]
    );

    // T4: 0.6 × 1 m, base at 100, two sides that exchange 750 W/m²K with 0; 18.3 at (0.6, 0.2).
    for (cell, n) in [
        (Cell::Quad4, [24, 40]),
        (Cell::Quad8, [12, 20]),
        (Cell::Tri6, [12, 20]),
    ] {
        let plate = mesh(SLICE, grid(cell, n, |a, b| [0.6 * a, b]));
        let probe = node_at(&plate, [0.6, 0.2, 0.0]);
        let air = HeatFace::Exchange {
            coefficient: 750.0,
            outside: 0.0,
        };
        let sides = [
            plate.faces_where(|x| near(x[0], 0.6)),
            plate.faces_where(|x| near(x[1], 1.0)),
        ];
        let conditions = HeatConditions {
            temperatures: plate
                .nodes_where(|x| x[1] == 0.0)
                .into_iter()
                .map(|n| (n, 100.0))
                .collect(),
            faces: sides
                .concat()
                .into_iter()
                .map(|(c, f)| (c, f, air))
                .collect(),
            ..Default::default()
        };
        let material = HeatMaterial {
            conductivity: k(52.0),
            capacity: 1.0,
            release: None,
        };
        let found = HeatProblem::new(plate, vec![material])
            .unwrap()
            .steady(&conditions)
            .unwrap()[probe];
        assert!((found - 18.25).abs() < 0.1, "{cell:?} {found}");
    }
}

#[test]
fn hydration_gives_off_all_its_heat_and_follows_the_temperature() {
    let day = 86400.0;
    let total = 1.2e8;
    let curve: Vec<_> = (0..=200)
        .map(|i| {
            let t = 0.1 * day * i as f64;
            (t, total * (1.0 - math::exp(-t / (1.5 * day))))
        })
        .collect();
    let maturity = Maturity {
        activation: 4000.0,
        reference: 293.15,
        zero: 273.15,
    };
    let block = || mesh(SLICE, grid(Cell::Quad4, [2, 2], |a, b| [a, b]));
    let run = |maturity: Option<Maturity>, step: f64, steps: usize| {
        let release = HeatRelease {
            curve: curve.clone(),
            maturity,
        };
        let mut problem = HeatProblem::new(block(), vec![concrete(Some(release))]).unwrap();
        let mut state = problem.initial_state(vec![12.0; 9]).unwrap();
        for _ in 0..steps {
            state = problem
                .advance(&state, step, &|_| HeatConditions::default())
                .unwrap();
        }
        let first = state.temperatures[0];
        assert!(state.temperatures.iter().all(|t| (t - first).abs() < 1e-7));
        first
    };
    let heat = |age: f64| {
        let k = curve.partition_point(|p| p.0 <= age);
        if k == curve.len() {
            return curve[k - 1].1;
        }
        let ((a, p), (b, q)) = (curve[k - 1], curve[k]);
        p + (q - p) * (age - a) / (b - a)
    };
    // Without losses the rise is the heat over the capacity, for any step.
    assert!((run(None, 0.7 * day, 3) - 12.0 - heat(2.1 * day) / 2.4e6).abs() < 1e-7);
    // With maturity, against the ordinary equation of the age, integrated apart.
    let rate = |age: f64| {
        let kelvin = 285.15 + heat(age) / 2.4e6;
        math::exp(4000.0 * (1.0 / 293.15 - 1.0 / kelvin))
    };
    let mut age = 0.0;
    let h = day / 1000.0;
    for _ in 0..2000 {
        let half = age + 0.5 * h * rate(age);
        age += h * rate(half);
    }
    let exact = 12.0 + heat(age) / 2.4e6;
    let errors = [16, 32].map(|n| (run(Some(maturity), 2.0 * day / n as f64, n) - exact).abs());
    assert!(
        errors[1] < 0.02 && errors[1] < 0.35 * errors[0],
        "{errors:?}"
    );
    // It never gives off more than the curve.
    let last = curve[200].1 / 2.4e6;
    assert!((run(Some(maturity), 2.0 * day, 20) - 12.0 - last).abs() < 1e-6);
}

#[test]
fn a_tube_hot_inside_is_compressed_there() {
    // T = Ti ln(b/r)/ln(b/a), ends held: σθ, σr of the thick tube, and σz = ν(σr + σθ) − EαT.
    let (a, b, hot, e, nu, alpha) = (1.0, 1.8, 60.0, 30e9, 0.2, 1e-5);
    let mesh = mesh(
        Domain::Axisymmetric,
        grid(Cell::Quad8, [10, 1], |s, t| [a + (b - a) * s, 0.2 * t]),
    );
    let mut given: Vec<_> = mesh
        .nodes_where(|x| x[0] == a)
        .into_iter()
        .map(|n| (n, hot))
        .collect();
    given.extend(
        mesh.nodes_where(|x| near(x[0], b))
            .into_iter()
            .map(|n| (n, 0.0)),
    );
    let temperature = HeatProblem::new(mesh.clone(), vec![concrete(None)])
        .unwrap()
        .steady(&HeatConditions {
            temperatures: given,
            ..Default::default()
        })
        .unwrap();
    let supports: Vec<_> = (0..mesh.nodes().len())
        .filter(|&n| mesh.nodes()[n][1] == 0.0 || near(mesh.nodes()[n][1], 0.2))
        .map(|n| hold(n, 1, 0.0))
        .collect();
    let material = SolidMaterial::new(Arc::new(Elastic::isotropic(e, nu).unwrap()), 0.0, alpha);
    let problem = SolidProblem::new(mesh, &[material.unwrap()], &supports).unwrap();
    let state = solve(
        &problem,
        &SolidLoads {
            temperature: Some(temperature),
            ..Default::default()
        },
    );
    let ratio = math::ln(b / a);
    let size = e * alpha * hot / (2.0 * (1.0 - nu) * ratio);
    let shape = a * a / (b * b - a * a) * ratio;
    let error = stress_error(&problem, &state, |x| {
        let (outer, square) = (math::ln(b / x[0]), b * b / x[0] / x[0]);
        let radial = size * (-outer - shape * (1.0 - square));
        let hoop = size * (1.0 - outer - shape * (1.0 + square));
        let axial = nu * (radial + hoop) - e * alpha * hot * outer / ratio;
        [radial, axial, hoop, 0.0, 0.0, 0.0]
    });
    assert!(error < 2e-3, "{error}");
}

#[test]
fn wrong_data_say_what_to_change() {
    let square = || mesh(SLICE, grid(Cell::Quad4, [1, 1], |a, b| [a, b]));
    let bad = |boundary: SeepageBoundary| unconfined(&square(), &[k(1.0)], &boundary).unwrap_err();
    let e = bad(SeepageBoundary::default());
    assert!(
        e.code == "ENG-E-0006" && e.message.contains("undetermined"),
        "{e}"
    );
    let e = bad(SeepageBoundary {
        heads: vec![(2, 0.5)],
        ..Default::default()
    });
    assert!(e.message.contains("seepage node"), "{e}");
    assert!(Conductivity::isotropic(0.0).is_err());
    let release = HeatRelease {
        curve: vec![(0.0, 0.0), (10.0, 5.0), (20.0, 4.0)],
        maturity: None,
    };
    let e = HeatProblem::new(square(), vec![concrete(Some(release))])
        .err()
        .unwrap();
    assert!(e.message.contains("never falls"), "{e}");
}
