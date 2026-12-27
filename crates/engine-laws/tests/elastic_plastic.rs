//! SOURCE: own derivation, provenance/ENG-ANL-010.md. No published values or oracles.
use engine_contracts::UniaxialLaw;
use engine_laws::uniaxial::{ElasticPlastic, ParabolicConcrete, ParabolicConcreteParams};

/// Goes through some strains and compares each stress.
fn follow(law: &ElasticPlastic, path: &[[f64; 2]]) {
    let mut state = law.initial_state();
    for [strain, stress] in path {
        let found = law.respond(*strain, &state).unwrap();
        assert!(
            (found.stress - stress).abs() < 1e-9,
            "{strain}: {}",
            found.stress
        );
        state = found.trial_state;
    }
}

#[test]
fn each_side_has_its_limit_and_unloads_with_the_first_slope() {
    let law = ElasticPlastic::new(1000.0, Some(20.0), Some(30.0)).unwrap();
    // Yields at 20, then −30, and comes back 0.02 past the origin.
    follow(
        &law,
        &[
            [0.01, 10.0],
            [0.05, 20.0],
            [0.04, 10.0],
            [-0.05, -30.0],
            [-0.02, 0.0],
            [0.0, 20.0],
        ],
    );
    let free = ElasticPlastic::new(1000.0, None, Some(30.0)).unwrap();
    follow(&free, &[[0.5, 500.0], [-0.05, -30.0]]);
}

#[test]
fn a_side_without_strength_lets_go_without_a_gap() {
    let law = ElasticPlastic::new(1000.0, Some(0.0), Some(30.0)).unwrap();
    // It sinks 0.02, lifts as much as it wants, and touches again where it let go.
    follow(
        &law,
        &[
            [-0.05, -30.0],
            [-0.03, -10.0],
            [0.4, 0.0],
            [-0.02, 0.0],
            [-0.03, -10.0],
            [0.1, 0.0],
        ],
    );
    let state = [-0.02];
    assert_eq!(law.respond(0.1, &state).unwrap().tangent, 0.0);
    assert_eq!(law.respond(-0.03, &state).unwrap().tangent, 1000.0);
    assert_eq!(law.respond(0.0, &[0.0]).unwrap().tangent, 1000.0);
}

#[test]
fn wrong_values_are_refused() {
    for [e, a, b] in [
        [0.0, 1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, f64::NAN, 1.0],
    ] {
        assert!(ElasticPlastic::new(e, Some(a), Some(b)).is_err());
    }
}

#[test]
fn a_written_strain_has_the_same_stress_as_in_the_longer_law() {
    let law = ParabolicConcrete::new(ParabolicConcreteParams {
        fc: 30e6,
        ec0: 2e-3,
        fcu: 6e6,
        ecu: 5e-3,
    })
    .unwrap();
    let ratio = 3.7;
    let long = law.over_length(ratio).unwrap().unwrap();
    for strain in [1e-3, 0.0, -1e-3, -2e-3, -4e-3, -9e-3, -13.1e-3, -20e-3] {
        let written = long.written_strain(strain, ratio);
        let [a, b] = [(&*long, strain), (&law as &dyn UniaxialLaw, written)]
            .map(|(law, strain)| law.respond(strain, &law.initial_state()).unwrap().stress);
        assert!((a - b).abs() < 1e-6, "{strain}: {a} {b}");
    }
}
