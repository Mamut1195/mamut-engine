//! SOURCE: own derivation, provenance/ENG-MAT-005.md. No published values or oracles.
use engine_core::math;
use engine_laws::plane::{CrackedConcrete, CrackedConcreteParams};

const PARAMS: CrackedConcreteParams = CrackedConcreteParams {
    fc: 30e6,
    ec0: 0.002,
    fcu: 6e6,
    ecu: 0.006,
    ft: 2.5e6,
    fracture_energy: 100.0,
};

fn turned([ex, ey, gamma]: [f64; 3], angle: f64) -> [f64; 3] {
    let (c, s) = (math::cos(angle), math::sin(angle));
    [
        ex * c * c + ey * s * s + gamma * s * c,
        ex * s * s + ey * c * c - gamma * s * c,
        2.0 * (ey - ex) * s * c + gamma * (c * c - s * s),
    ]
}

#[test]
fn stresses_turn_with_the_strains_and_the_tangent_is_their_derivative() {
    let law = CrackedConcrete::new(PARAMS, 0.2, 0.4).unwrap();
    // Virgin and with damage, in every pair of branches.
    for reached in [[0.0; 2], [4e-4, 1.5e-3], [1e-3, 5e-3]] {
        for strain in [
            [3e-5, 1e-5, 2e-5],
            [-9e-4, 2e-4, 5e-4],
            [-1e-3, -2.6e-3, 1.1e-3],
            [6e-4, -4e-4, -2.2e-3],
            [2e-4, 9e-4, -3e-4],
            [1.6e-4, 5e-5, 6e-5],
            [4e-5, 4e-5, 0.0],
        ] {
            let mut trial = [0.0; 2];
            let found = law.respond(strain, &reached, &mut trial).unwrap();
            let (stress, tangent) = (found.stress, found.tangent);
            // Stress has the same rule as strain with half the engineering shear.
            let angle = 0.7;
            let other = law
                .respond(turned(strain, angle), &reached, &mut [0.0; 2])
                .unwrap()
                .stress;
            let [x, y, xy] = turned([stress[0], stress[1], 2.0 * stress[2]], angle);
            for (a, b) in other.into_iter().zip([x, y, xy / 2.0]) {
                assert!((a - b).abs() < 1e-3, "{a} {b}");
            }
            let mut slopes = [[0.0; 3]; 3];
            for j in 0..3 {
                let at = |step: f64| {
                    let mut moved = strain;
                    moved[j] += step;
                    law.respond(moved, &reached, &mut [0.0; 2]).unwrap().stress
                };
                let (up, down) = (at(1e-9), at(-1e-9));
                for i in 0..3 {
                    slopes[i][j] = (up[i] - down[i]) / 2e-9;
                }
            }
            for (i, row) in slopes.iter().enumerate() {
                for (j, slope) in row.iter().enumerate() {
                    let slope = (slope + slopes[j][i]) / 2.0;
                    let error = (slope - tangent[i][j]).abs();
                    assert!(error < 1e-3 * law.modulus(), "{slope} {}", tangent[i][j]);
                    assert!((tangent[i][j] - tangent[j][i]).abs() < 1e-3);
                }
            }
        }
    }
}

#[test]
fn a_crack_takes_its_energy_in_any_element_and_closes_without_a_gap() {
    for size in [0.1, 0.5] {
        let law = CrackedConcrete::new(PARAMS, 0.2, size).unwrap();
        let (mut state, mut energy, mut before) = ([0.0; 2], 0.0, [0.0; 2]);
        let steps = 200_000;
        let end = 2.0 * 100.0 / (2.5e6 * size);
        for i in 1..=steps {
            let strain = 1.01 * end * f64::from(i) / f64::from(steps);
            let mut trial = [0.0; 2];
            let stress = law
                .respond([0.0, strain, 0.0], &state, &mut trial)
                .unwrap()
                .stress;
            energy += 0.5 * (strain - before[0]) * (stress[1] + before[1]) * size;
            (state, before) = (trial, [strain, stress[1]]);
        }
        assert!((energy / 100.0 - 1.0).abs() < 1e-4, "{energy}");
        // Closed, it resists compression again along the virgin curve: x = 1/2 gives 3/4 fc.
        let stress = law
            .respond([0.0, -0.001, 0.0], &state, &mut [0.0; 2])
            .unwrap()
            .stress;
        assert!((stress[1] + 0.75 * 30e6).abs() < 1.0, "{}", stress[1]);
    }
    // 2 Gf E/ft² = 0.96 m.
    assert!(CrackedConcrete::new(PARAMS, 0.2, 0.95).is_ok());
    assert!(CrackedConcrete::new(PARAMS, 0.2, 0.97).is_err());
}

#[test]
fn accepted_strains_give_the_same_stress_again_whatever_the_steps() {
    let law = CrackedConcrete::new(PARAMS, 0.2, 0.4).unwrap();
    // Tension or compression that grows in both principal directions, past the greatest stress.
    for end in [[1.5e-4, 6e-5, 4e-5], [-3e-3, -1.2e-3, 8e-4]] {
        let stress = |steps: u32| {
            let mut state = [0.0; 2];
            let mut last = [0.0; 3];
            for i in 1..=steps {
                let strain = end.map(|e| e * f64::from(i) / f64::from(steps));
                let mut trial = [0.0; 2];
                last = law.respond(strain, &state, &mut trial).unwrap().stress;
                state = trial;
            }
            (last, law.respond(end, &state, &mut [0.0; 2]).unwrap())
        };
        let (once, again) = stress(1);
        let (many, _) = stress(50);
        for i in 0..3 {
            assert!(
                (once[i] - again.stress[i]).abs() < 1.0,
                "{once:?} {again:?}"
            );
            assert!((once[i] - many[i]).abs() < 1.0, "{once:?} {many:?}");
        }
        // The steady stiffness opposes any strain, though the curve softens.
        for strain in [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, -1.0, 0.5],
            [0.3, 1.0, -2.0],
        ] {
            let work: f64 = (0..9)
                .map(|k| strain[k / 3] * again.steady[k / 3][k % 3] * strain[k % 3])
                .sum();
            assert!(work > 0.0, "{strain:?} {work}");
        }
    }
}
