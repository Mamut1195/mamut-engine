//! SOURCE: own derivation, provenance/ENG-ELM-018.md. No published values or oracles.
use engine_contracts::{Element, ElementCtx, ElementParams, MemberLoad};
use engine_core::Dim;
use engine_elements_shell::reinforced::{BarLayer, ReinforcedSection, ReinforcedShell};
use engine_laws::plane::CrackedConcreteParams;
use engine_laws::uniaxial::SteelBilinearKinematic;
use std::sync::Arc;

/// A quadrilateral without right angles, out of its mean plane, in a skew position.
const COORDS: [[f64; 3]; 4] = [
    [0.0, 0.0, 0.0],
    [1.1, 0.1, 0.3],
    [1.0, 0.9, 0.5],
    [-0.1, 1.0, 0.1],
];

fn section() -> ReinforcedSection {
    let steel = Arc::new(SteelBilinearKinematic::new(200e9, 400e6, 0.01).unwrap());
    let bar = |area, z, angle| BarLayer {
        law: steel.clone(),
        area,
        z,
        angle,
    };
    ReinforcedSection {
        concrete: CrackedConcreteParams {
            fc: 30e6,
            ec0: 0.002,
            fcu: 6e6,
            ecu: 0.008,
            ft: 2e6,
            fracture_energy: 200.0,
        },
        crushing_length: 0.2,
        thickness: 0.2,
        strips: 6,
        density: 2500.0,
        bars: vec![bar(1e-3, -0.07, 0.0), bar(6e-4, 0.05, 1.2)],
    }
}

fn displacement(scale: f64) -> Vec<f64> {
    let shape = [
        3.0, -2.0, 1.0, 0.4, 0.9, -0.7, 1.4, 2.2, -1.9, 0.8, -1.1, 0.5,
    ];
    (0..24)
        .map(|i| scale * shape[(5 * i + i / 6) % 12] * if i % 6 < 3 { 1.0 } else { 3.0 })
        .collect()
}

#[test]
fn it_starts_as_the_elastic_shell_and_its_tangent_is_the_derivative_of_its_force() {
    let shell = ReinforcedShell::new(section(), Some([1.0, 0.0, 0.2])).unwrap();
    for shell in [shell.clone(), shell.with_second_order()] {
        check(&shell);
    }
}

fn check(shell: &ReinforcedShell) {
    let params = ElementParams::default();
    let ctx = ElementCtx {
        dim: Dim::D3,
        coords: &COORDS,
        params: &params,
    };
    let state = shell.initial_state();
    let small = displacement(1e-10);
    let own = shell.respond(&ctx, &small, &state).unwrap();
    let elastic = shell.at_rest().respond(&ctx, &small, &[]).unwrap();
    let most = |v: &[f64]| v.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
    let scale = most(&elastic.internal_force);
    for (a, b) in own.internal_force.iter().zip(&elastic.internal_force) {
        assert!((a - b).abs() < 1e-6 * scale, "{a} {b}");
    }

    // Cracked and yielded by one state, and then in another.
    let before = shell.respond(&ctx, &displacement(4e-4), &state).unwrap();
    for (scale, history) in [
        (6e-5, &state),
        (3e-4, &state),
        (5e-4, &before.trial_state),
        (-2e-4, &before.trial_state),
    ] {
        let u = displacement(scale);
        let here = shell.respond(&ctx, &u, history).unwrap();
        let greatest = most(
            shell
                .at_rest()
                .respond(&ctx, &u, &[])
                .unwrap()
                .tangent
                .values(),
        );
        let mut slopes = vec![[0.0; 24]; 24];
        for j in 0..24 {
            let at = |step: f64| {
                let mut u = u.clone();
                u[j] += step;
                shell.respond(&ctx, &u, history).unwrap().internal_force
            };
            let (up, down) = (at(1e-9), at(-1e-9));
            for i in 0..24 {
                slopes[i][j] = (up[i] - down[i]) / 2e-9;
            }
        }
        // The symmetric part: cracks that grow in two directions share their loss. The internal
        // modes take theirs before, which is not quite the same.
        for (i, row) in slopes.iter().enumerate() {
            for (j, slope) in row.iter().enumerate() {
                let slope = (slope + slopes[j][i]) / 2.0;
                let found = here.tangent.get(i, j).unwrap();
                assert!(
                    (slope - found).abs() < 1e-4 * greatest,
                    "{scale} {i} {j}: {slope} {found}"
                );
            }
        }
        // The derivative along some heat, with the symmetric part of each point too.
        let heat = |factor: f64| {
            [MemberLoad::SurfaceStrain {
                membrane: [1e-4, 1e-4, 0.0],
                curvature: [6e-4, 6e-4, 0.0],
            }
            .scaled(factor)
            .unwrap()]
        };
        let respond = |u: &[f64], factor: f64| {
            let found = shell.respond_loaded(&ctx, u, history, &heat(factor), &heat(1.0));
            found.unwrap()
        };
        let (_, rate) = respond(&u, 1.0);
        let force = |factor: f64| respond(&u, factor).0.internal_force;
        let (up, down) = (force(1.0 + 1e-6), force(1.0 - 1e-6));
        let load = shell.at_rest().load_vector(&ctx, &heat(1.0)[0]).unwrap();
        for i in 0..24 {
            let slope = (up[i] - down[i]) / 2e-6;
            assert!(
                (slope - rate[i]).abs() < 1e-2 * most(&load),
                "{scale} {i}: {slope} {}",
                rate[i]
            );
        }
        // A rigid motion has no force: the three resultants vanish.
        for axis in 0..3 {
            let sum: f64 = (0..4).map(|n| here.internal_force[6 * n + axis]).sum();
            assert!(sum.abs() < 1e-9 * most(&here.internal_force), "{sum}");
        }
    }
}

/// A cracked element of a wall whose internal modes pass near a balance that is not stable.
#[test]
fn its_internal_modes_leave_a_balance_that_is_not_stable() {
    let steel = Arc::new(SteelBilinearKinematic::new(200e9, 420e6, 0.005).unwrap());
    let bar = |area, angle| BarLayer {
        law: steel.clone(),
        area,
        z: 0.0,
        angle,
    };
    let section = ReinforcedSection {
        concrete: CrackedConcreteParams {
            fc: 30e6,
            ec0: 0.002,
            fcu: 6e6,
            ecu: 0.008,
            ft: 1.5e6,
            fracture_energy: 120.0,
        },
        crushing_length: 0.5,
        thickness: 0.2,
        strips: 1,
        density: 0.0,
        bars: vec![bar(1e-3, 0.0), bar(1.6e-3, std::f64::consts::FRAC_PI_2)],
    };
    let shell = ReinforcedShell::new(section, Some([1.0, 0.0, 0.0])).unwrap();
    let params = ElementParams::default();
    let coords = [[0.0, 0.0], [0.25, 0.0], [0.25, 0.25], [0.0, 0.25]].map(|[x, z]| [x, 0.0, z]);
    let ctx = ElementCtx {
        dim: Dim::D3,
        coords: &coords,
        params: &params,
    };
    let mut u = vec![0.0; 24];
    for (node, own) in [
        [
            0.00010379771092387479,
            0.00012516002038097688,
            0.00023076088220835074,
        ],
        [
            0.00010166973225493565,
            6.756846866758989e-05,
            0.00022402448990758113,
        ],
        [
            0.00016369527190223374,
            8.114931031288396e-05,
            0.00026224929081602273,
        ],
        [
            0.00016455066024546162,
            0.00014646476755977964,
            0.00026106677787806747,
        ],
    ]
    .iter()
    .enumerate()
    {
        for (k, value) in own.iter().enumerate() {
            u[6 * node + 2 * k] = *value;
        }
    }
    let mut history = shell.initial_state();
    for (point, own) in [
        [3.8414063956486186e-05, 4.801554410013904e-05],
        [2.4760814909513608e-05, 4.801554410013842e-05],
        [2.4801135480042134e-05, 4.8015544100138425e-05],
        [3.843173729444621e-05, 4.801554410013904e-05],
    ]
    .iter()
    .enumerate()
    {
        history[8 * point..][..2].copy_from_slice(own);
        history[8 * point + 2..][..2].copy_from_slice(own);
    }
    history[32..].copy_from_slice(&[
        6.815025543240453e-11,
        1.3263565380836736e-08,
        -7.646640310947953e-07,
        -1.6376644773759473e-12,
    ]);
    let found = shell.respond(&ctx, &u, &history).unwrap();
    let again = shell.respond(&ctx, &u, &found.trial_state).unwrap();
    for (a, b) in found.internal_force.iter().zip(&again.internal_force) {
        assert!((a - b).abs() < 1.0, "{a} {b}");
    }
}
