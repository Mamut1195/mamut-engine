//! SOURCE: own derivation, provenance/ENG-ANL-018.md. No published values or oracles.
//!
//! Isolators: tangents, equilibrium on the displaced shape, and energy of a cycle.
use engine_contracts::{Element, ElementCtx, ElementParams};
use engine_core::math;
use engine_core::Dim;
use engine_elements_spring::isolator::{Isolator, IsolatorKind, IsolatorParams};

const COORDS: [[f64; 3]; 2] = [[1.0, 2.0, 0.5], [1.0, 2.0, 0.9]];
const HEIGHT: f64 = 0.4;
const RUBBER: IsolatorKind = IsolatorKind::Rubber { stiffness: 9e5 };
const LEAD: IsolatorKind = IsolatorKind::LeadRubber {
    stiffness: 9e5,
    initial_stiffness: 8e6,
    strength: 7e4,
};

fn pendulum(friction: f64) -> IsolatorKind {
    IsolatorKind::FrictionPendulum {
        radius: 2.2,
        friction,
        initial_stiffness: 4e7,
    }
}

fn isolator(kind: IsolatorKind, moment_at_bottom: f64) -> Isolator {
    let slides = matches!(kind, IsolatorKind::FrictionPendulum { .. });
    let params = IsolatorParams {
        kind,
        vertical_stiffness: 2e9,
        tension_stiffness: if slides { 0.0 } else { 3e8 },
        moment_at_bottom,
    };
    Isolator::new(params, false).unwrap()
}

/// Forces on both ends, tangent, and history after moving from an accepted history.
fn respond(isolator: &Isolator, u: &[f64], state: &[f64]) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let params = ElementParams::default();
    let ctx = ElementCtx {
        dim: Dim::D3,
        coords: &COORDS,
        params: &params,
    };
    let found = isolator.respond(&ctx, u, state).unwrap();
    let tangent = found.tangent.values().to_vec();
    (found.internal_force, tangent, found.trial_state)
}

#[test]
fn the_tangent_is_the_change_of_the_forces() {
    let state = [0.013, -0.02];
    for kind in [RUBBER, LEAD, pendulum(0.0)] {
        for lift in [-0.004, 0.09] {
            let isolator = isolator(kind, 0.3);
            let u = [
                0.02, -0.01, 0.001, 0.004, -0.003, 0.002, 0.15, 0.11, lift, -0.006, 0.005, 0.01,
            ];
            let (_, tangent, _) = respond(&isolator, &u, &state);
            for j in 0..12 {
                let at = |h: f64| {
                    let mut u = u;
                    u[j] += h;
                    respond(&isolator, &u, &state).0
                };
                for (i, (a, b)) in at(1e-6).iter().zip(at(-1e-6)).enumerate() {
                    let expected = (a - b) / 2e-6;
                    assert!(
                        (tangent[12 * i + j] - expected).abs() < 2e-6 * 2e9,
                        "{kind:?} {i} {j}: {} {expected}",
                        tangent[12 * i + j]
                    );
                }
            }
        }
    }
}

#[test]
fn it_is_in_equilibrium_where_it_has_moved() {
    // The dish is below: it takes the moment of the weight on the displacement.
    for (kind, part) in [(LEAD, 0.5), (pendulum(0.06), 1.0)] {
        let isolator = isolator(kind, part);
        let u = [
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.21, -0.16, -0.003, 0.0, 0.0, 0.0,
        ];
        let (forces, _, _) = respond(&isolator, &u, &[0.0; 2]);
        for i in 0..3 {
            assert!((forces[i] + forces[6 + i]).abs() < 1e-6);
        }
        let [fx, fy, fz] = [forces[6], forces[7], forces[8]];
        assert!(fx > 0.0 && fy < 0.0 && fz < 0.0);
        // About the lower end: r × F of the upper one, and both moments.
        let about_x = -0.16 * fz - HEIGHT * fy;
        let about_y = HEIGHT * fx - 0.21 * fz;
        assert!((forces[3] + forces[9] + about_x).abs() < 1e-6 * about_x.abs());
        assert!((forces[4] + forces[10] + about_y).abs() < 1e-6 * about_y.abs());
        assert!((forces[4] - part * (forces[4] + forces[10])).abs() < 1e-6 * about_y.abs());
    }
}

/// Work of the horizontal forces along a closed path, which starts after going to it.
fn work(isolator: &Isolator, weight: f64, path: &dyn Fn(f64) -> [f64; 2]) -> f64 {
    let steps = 20_000;
    let radius = match isolator.params().kind {
        IsolatorKind::FrictionPendulum { radius, .. } => radius,
        _ => f64::INFINITY,
    };
    let mut state = vec![0.0; 2];
    let mut before: Option<([f64; 2], [f64; 2])> = None;
    let mut sum = 0.0;
    // Two turns; the first one leaves the start behind.
    for i in 0..=2 * steps {
        let [x, y] = path(f64::from(i) / f64::from(steps));
        // Keeps the weight on the isolator while the dish raises it.
        let z = (x * x + y * y) / (2.0 * radius) - weight / 2e9;
        let u = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, x, y, z, 0.0, 0.0, 0.0];
        let (forces, _, next) = respond(isolator, &u, &state);
        state = next;
        assert!((forces[8] + weight).abs() < 1e-5 * weight);
        let now = ([x, y], [forces[6], forces[7]]);
        if let (Some((u, f)), true) = (before, i > steps) {
            sum += (0..2)
                .map(|a| (now.0[a] - u[a]) * (now.1[a] + f[a]) / 2.0)
                .sum::<f64>();
        }
        before = Some(now);
    }
    sum
}

#[test]
fn a_cycle_takes_the_energy_of_its_closed_form() {
    let (reach, weight) = (0.25, 1.4e6);
    let turn = 2.0 * std::f64::consts::PI;
    // Along an oblique line, and around a circle.
    let line = |t: f64| [0.6, -0.8].map(|c| c * reach * math::sin(turn * t));
    let circle = |t: f64| [reach * math::cos(turn * t), reach * math::sin(turn * t)];
    let friction = 0.05;
    for (kind, limit, initial) in [
        (LEAD, 7e4, 8e6 - 9e5),
        (pendulum(friction), friction * weight, 4e7),
    ] {
        let isolator = isolator(kind, 0.5);
        // A parallelogram: the elastic part gives back its energy.
        let yielding = limit / initial;
        let expected = 4.0 * limit * (reach - yielding);
        let found = work(&isolator, weight, &line);
        assert!(
            (found - expected).abs() < 1e-5 * expected,
            "{found} {expected}"
        );
        // What yields follows a circle, behind the motion by the elastic displacement.
        let expected = limit * turn * math::sqrt(reach * reach - yielding * yielding);
        let found = work(&isolator, weight, &circle);
        assert!(
            (found - expected).abs() < 1e-5 * expected,
            "{found} {expected}"
        );
    }
    let found = work(&isolator(RUBBER, 0.5), weight, &circle);
    assert!(found.abs() < 1e-6 * 9e5 * reach * reach);
}

#[test]
fn it_rejects_what_cannot_be() {
    let good = IsolatorParams {
        kind: LEAD,
        vertical_stiffness: 1e9,
        tension_stiffness: 1e8,
        moment_at_bottom: 0.5,
    };
    let bad = [
        IsolatorParams {
            vertical_stiffness: 0.0,
            ..good
        },
        IsolatorParams {
            moment_at_bottom: 1.1,
            ..good
        },
        // It would pull.
        IsolatorParams {
            kind: pendulum(0.05),
            ..good
        },
        IsolatorParams {
            kind: IsolatorKind::LeadRubber {
                stiffness: 2e6,
                initial_stiffness: 1e6,
                strength: 1e4,
            },
            ..good
        },
    ];
    for params in bad {
        let error = Isolator::new(params, true).unwrap_err();
        assert_eq!(error.code, "ENG-E-0010");
    }
    // Upside down.
    let params = ElementParams::default();
    let coords = [COORDS[1], COORDS[0]];
    let ctx = ElementCtx {
        dim: Dim::D3,
        coords: &coords,
        params: &params,
    };
    let isolator = Isolator::new(good, false).unwrap();
    let error = isolator.respond(&ctx, &[0.0; 12], &[0.0; 2]).unwrap_err();
    assert_eq!(error.code, "ENG-E-0010");
}
