//! SOURCE: own derivation, provenance/ENG-ELM-018.md. No published values or oracles.
use engine_contracts::{Element, ElementCtx, ElementParams};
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
        // A rigid motion has no force: the three resultants vanish.
        for axis in 0..3 {
            let sum: f64 = (0..4).map(|n| here.internal_force[6 * n + axis]).sum();
            assert!(sum.abs() < 1e-9 * most(&here.internal_force), "{sum}");
        }
    }
}
