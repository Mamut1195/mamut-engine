//! Beams with connectors that slip, against Newmark's solution and statics. See
//! `provenance/ENG-SEC-013.md`.
use engine_core::math;
use engine_design::composite::*;

/// Slab over a steel beam, their stiffness in N and N·m².
const PARTS: [BeamPart; 2] = [
    BeamPart {
        axial: 7.5e9,
        bending: 9e6,
        centroid: 0.46,
    },
    BeamPart {
        axial: 1.6e9,
        bending: 4.2e7,
        centroid: 0.2,
    },
];
const ARM: f64 = 0.26;

#[track_caller]
fn near(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

fn on(at: f64) -> BeamSupport {
    BeamSupport { at, clamped: false }
}

fn all(stiffness: f64, length: f64) -> Vec<Connectors> {
    vec![Connectors {
        range: [0.0, length],
        stiffness,
        strength: None,
    }]
}

fn spread(length: f64, q: f64) -> BeamLoad {
    BeamLoad {
        uniform: vec![(0.0, length, q)],
        ..BeamLoad::default()
    }
}

fn at(found: &[BeamStation], x: f64) -> BeamStation {
    *found.iter().find(|s| (s.at - x).abs() < 1e-9).unwrap()
}

#[test]
fn a_simple_beam_follows_newmark_from_loose_to_rigid() {
    let (length, q) = (12.0, 28e3);
    let own = PARTS[0].bending + PARTS[1].bending;
    let soft = 1.0 / PARTS[0].axial + 1.0 / PARTS[1].axial;
    for k in [1e6, 4e7, 6e8, 1e10] {
        let beam = CompositeBeam::new(
            length,
            PARTS,
            all(k, length),
            vec![on(0.0), on(length)],
            200,
        );
        let found = beam
            .unwrap()
            .solve(&spread(length, -q), &[3.0, 6.0])
            .unwrap();
        // F'' − α²F = −βM for the force between the parts, with M = q x (L − x) / 2.
        let (a2, b) = (k * (soft + ARM * ARM / own), k * ARM / own);
        let a = math::sqrt(a2);
        let force = |x: f64| {
            let late = math::exp(-a * x) + math::exp(-a * (length - x));
            let edge = late / (1.0 + math::exp(-a * length));
            b / a2 * (q * x * (length - x) / 2.0 - q / a2 * (1.0 - edge))
        };
        for x in [3.0, 6.0] {
            let s = at(&found, x);
            near(s.moment, q * x * (length - x) / 2.0, 1e-9);
            near(s.axial[0], -force(x), 2e-6);
            near(s.axial[1], force(x), 2e-6);
            near(s.moments[0] + s.moments[1], s.moment - force(x) * ARM, 2e-6);
        }
        let l2 = length * length;
        let simple = 5.0 * q * l2 * l2 / 384.0;
        let flat = 2.0 * math::exp(-a * length / 2.0) / (1.0 + math::exp(-a * length));
        let less = b / a2 * (simple - q / a2 * (l2 / 8.0 - (1.0 - flat) / a2));
        near(
            at(&found, 6.0).deflection,
            -(simple - ARM * less) / own,
            1e-7,
        );
        // The slab moves outward over the beam at the ends: k s = −F’ there.
        let slope = b / a2
            * (q * length / 2.0
                - q / a * (1.0 - math::exp(-a * length)) / (1.0 + math::exp(-a * length)));
        near(k * at(&found, 0.0).slip, -slope, 1e-4);
    }
}

#[test]
fn a_continuous_beam_goes_between_its_two_limits() {
    // Spans of 9 and 6 m with different loads: three moments, whatever the stiffness, when it
    // is the same everywhere.
    let (length, q, p) = (15.0, 20e3, 60e3);
    let load = BeamLoad {
        uniform: vec![(0.0, 9.0, -q)],
        points: vec![(11.0, -p)],
        strain: 0.0,
    };
    let solve = |k: f64| {
        let supports = vec![on(0.0), on(9.0), on(length)];
        let beam = CompositeBeam::new(length, PARTS, all(k, length), supports, 300).unwrap();
        (beam.solve(&load, &[4.5]).unwrap(), beam.stiffness())
    };
    // M (9 + 6) 2 = −q 9³/4 − P a b (l + b)/l from the far support.
    let over = -(q * 729.0 / 4.0 + p * 2.0 * 4.0 * (6.0 + 4.0) / 6.0) / 30.0;
    let ([loose, rigid], [none, whole]) = {
        let ((a, stiffness), (b, _)) = (solve(0.0), solve(1e14));
        ([a, b], stiffness)
    };
    let middle = |s: f64| -(5.0 * q * 6561.0 / 384.0 + over * 81.0 / 16.0) / s;
    for (found, stiffness, error) in [(&loose, none, 1e-9), (&rigid, whole, 1e-4)] {
        near(at(found, 9.0).moment, over, error);
        near(at(found, 4.5).deflection, middle(stiffness), error);
    }
    assert!(at(&loose, 4.5).axial[0].abs() < 1.0);
    let half = at(&solve(5e7).0, 4.5).deflection;
    assert!(half < at(&rigid, 4.5).deflection && half > at(&loose, 4.5).deflection);
}

#[test]
fn a_slab_that_shrinks_bends_the_beam() {
    // Rigid connection far from the ends: N = −ε / (1/EA₁ + 1/EA₂ + d²/ΣEI).
    let (length, strain) = (10.0, -3e-4);
    let beam = CompositeBeam::new(
        length,
        PARTS,
        all(1e11, length),
        vec![on(0.0), on(length)],
        400,
    );
    let load = BeamLoad {
        strain,
        ..BeamLoad::default()
    };
    let found = beam.unwrap().solve(&load, &[5.0]).unwrap();
    let own = PARTS[0].bending + PARTS[1].bending;
    let soft = 1.0 / PARTS[0].axial + 1.0 / PARTS[1].axial + ARM * ARM / own;
    let s = at(&found, 5.0);
    near(s.axial[0], -strain / soft, 1e-6);
    near(s.moments[0] + s.moments[1], -strain / soft * ARM, 1e-6);
    assert!(s.moment.abs() < 1e-3 * s.moments[1]);
}

#[test]
fn connectors_that_yield_share_what_they_resist() {
    let (length, q) = (12.0, 28e3);
    let strength = 60e3;
    let connectors = |most| {
        vec![
            Connectors {
                range: [0.0, 5.0],
                stiffness: 6e8,
                strength: Some(most),
            },
            Connectors {
                range: [5.0, length],
                stiffness: 6e8,
                strength: Some(2.0 * most),
            },
        ]
    };
    let supports = || vec![on(0.0), on(length)];
    let solve = |most, load: &BeamLoad| {
        let beam = CompositeBeam::new(length, PARTS, connectors(most), supports(), 240).unwrap();
        let found = beam.solve(load, &[2.0, 5.0, 6.0, 9.0]).unwrap();
        let least = [5.0, 9.0].map(|x| beam.connection(&found, x).unwrap());
        (found, least)
    };
    let load = spread(length, -q);
    let (found, least) = solve(strength, &load);
    // Near the ends all of them slip: the slab takes what they pass.
    near(at(&found, 2.0).axial[0], -2.0 * strength, 1e-5);
    near(at(&found, 9.0).axial[0], -3.0 * 2.0 * strength, 1e-5);
    for x in [2.0, 6.0] {
        near(at(&found, x).moment, q * x * (length - x) / 2.0, 1e-9);
    }
    near(least[0], 5.0 * strength, 1e-9);
    near(least[1], 3.0 * 2.0 * strength, 1e-9);
    // With strength to spare it is the elastic beam.
    let beam = CompositeBeam::new(length, PARTS, all(6e8, length), supports(), 240).unwrap();
    let elastic = beam.solve(&load, &[2.0, 5.0, 6.0, 9.0]).unwrap();
    assert!(beam.connection(&elastic, 6.0).is_none());
    let strong = solve(1e7, &load).0;
    near(
        at(&strong, 6.0).deflection,
        at(&elastic, 6.0).deflection,
        1e-9,
    );
    assert!(at(&found, 6.0).deflection < 1.05 * at(&elastic, 6.0).deflection);
}

#[test]
fn a_clamped_end_holds_both_parts() {
    let length = 4.0;
    let clamped = vec![BeamSupport {
        at: 0.0,
        clamped: true,
    }];
    let beam = CompositeBeam::new(length, PARTS, all(1e13, length), clamped, 200).unwrap();
    let load = BeamLoad {
        points: vec![(length, -50e3)],
        ..BeamLoad::default()
    };
    let found = beam.solve(&load, &[]).unwrap();
    let whole = beam.stiffness()[1];
    near(
        found.last().unwrap().deflection,
        -50e3 * 64.0 / (3.0 * whole),
        1e-3,
    );
    near(at(&found, 0.0).moment, -200e3, 1e-9);
    for wrong in [
        vec![on(0.0)],
        vec![on(0.0), on(5.0)],
        vec![on(1.0), on(1.0)],
    ] {
        assert!(CompositeBeam::new(length, PARTS, vec![], wrong, 50).is_err());
    }
}

#[test]
fn a_clamped_end_does_not_limit_what_the_connectors_pass() {
    // All of them yield, so what the slab takes at the clamped end is their whole strength.
    let (length, strength) = (6.0, 20e3);
    let end = |at| BeamSupport { at, clamped: true };
    let weak = |from, to, times: f64| Connectors {
        range: [from, to],
        stiffness: 6e9,
        strength: Some(times * strength),
    };
    let load = spread(length, -60e3);
    let beam = |connectors, supports| {
        CompositeBeam::new(length, PARTS, connectors, supports, 240).unwrap()
    };
    let cantilever = beam(
        vec![weak(0.0, 2.0, 1.0), weak(2.0, 6.0, 3.0)],
        vec![end(0.0)],
    );
    let found = cantilever.solve(&load, &[0.0, 1.0, 4.0, 6.0]).unwrap();
    for (x, all) in [(0.0, 14.0), (1.0, 13.0), (4.0, 6.0), (6.0, 0.0)] {
        near(
            cantilever.connection(&found, x).unwrap() + 1.0,
            all * strength + 1.0,
            1e-9,
        );
        near(at(&found, x).axial[0] + 1.0, all * strength + 1.0, 1e-3);
    }
    // The stretches have the stations of their ends, and the force that they keep.
    let forces = cantilever.connector_forces(&found);
    let places = |i: usize| forces[i].forces.iter().map(|f| f.0).collect::<Vec<_>>();
    assert_eq!(
        (places(0), places(1)),
        (vec![0.0, 1.0, 2.0], vec![2.0, 4.0, 6.0])
    );
    near(forces[0].largest.1, -strength, 1e-9);
    near(forces[1].utilization.unwrap(), 1.0, 1e-9);

    // The same beam seen from its other end.
    let mirror = beam(
        vec![weak(0.0, 4.0, 3.0), weak(4.0, 6.0, 1.0)],
        vec![end(6.0)],
    );
    let found = mirror.solve(&load, &[0.0, 2.0, 5.0, 6.0]).unwrap();
    for (x, all) in [(2.0, 6.0), (5.0, 13.0), (6.0, 14.0)] {
        near(mirror.connection(&found, x).unwrap(), all * strength, 1e-9);
    }

    // Clamped and simply supported, the elastic moment is null at L/4 with a rigid connection.
    let stiff = |to| {
        vec![Connectors {
            range: [0.0, to],
            stiffness: 1e13,
            strength: Some(1e9),
        }]
    };
    let propped = beam(stiff(length), vec![end(0.0), on(length)]);
    let found = propped.solve(&spread(length, -1e3), &[]).unwrap();
    near(propped.connection(&found, 0.0).unwrap(), 1.5e9, 2e-2);
    near(propped.connection(&found, 3.0).unwrap(), 1.5e9, 2e-2);
    // Between two clamped ends, a load in the middle leaves both quarters without moment.
    let both = beam(stiff(length), vec![end(0.0), end(length)]);
    let middle = BeamLoad {
        points: vec![(3.0, -1e3)],
        ..BeamLoad::default()
    };
    let found = both.solve(&middle, &[]).unwrap();
    near(both.connection(&found, 0.5).unwrap(), 1.0e9, 2e-2);
}
