//! Loads, a spectrum, and supports that move, in one `responseSpectrum` document with one
//! envelope and one design, against the documents that each one would need alone. See
//! `provenance/ENG-ANL-022.md`.
use engine_api::*;
use serde_json::{json, Value};

const WALLS: &str = include_str!("../fixtures/input/valid/concrete-walls.json");

fn solved(input: &Value) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let document: Value = serde_json::from_str(&outcome.document).unwrap();
    let fine = matches!(outcome.status, Status::Ok | Status::Warning);
    assert!(fine, "{}", document["diagnostics"]);
    document
}

/// Two bays with a loaded beam, wind, and a footing that sinks in its own case.
fn frame() -> Structure {
    let mut s = Structure::space();
    s.allow_experimental();
    s.material("c", &[("E", 30e9), ("G", 12e9)]);
    let square = [("A", 0.16), ("Iy", 2.1e-3), ("Iz", 2.1e-3), ("J", 3.6e-3)];
    s.section("s", &square);
    for i in 0..3_u32 {
        let x = 6.0 * f64::from(i);
        s.node(1 + i, [x, 0.0, 0.0]).node(11 + i, [x, 0.0, 3.5]);
        s.fixed(1 + i);
        s.member(1 + i, [1 + i, 11 + i], "s", "c");
        s.mass(11 + i, [2e4, 2e4, 2e4, 0.0, 0.0, 0.0]);
    }
    for i in 1..3_u32 {
        s.member(10 + i, [10 + i, 11 + i], "s", "c");
        s.uniform_load("dead", 10 + i, [0.0, 0.0, -20e3]);
    }
    s.point_load("live", 11, 0.3, [0.0, 0.0, -50e3, 0.0, 0.0, 0.0]);
    s.node_load("wind", 11, [30e3, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.case_settlement("sinks", 2, Dof::Uz, -0.01);
    s.combination("U1", &[("dead", 1.4)]);
    s.combination("U2", &[("dead", 1.2), ("live", 1.6), ("wind", 0.5)]);
    s.combination("U3", &[("dead", 1.2), ("live", 1.0), ("sinks", 1.0)]);
    s.combination("only wind", &[("wind", 1.0)]);
    s
}

fn quake(with_loads: bool) -> SpectrumOptions {
    let own = |id: &str, terms: &[(&str, f64)]| SpectrumCombination {
        id: id.into(),
        static_loads: terms.iter().map(|(c, f)| (c.to_string(), *f)).collect(),
        spectrum_factor: 1.0,
    };
    SpectrumOptions {
        modes: 6,
        spectra: vec![Spectrum {
            direction: [1.0, 0.0, 0.0],
            points: vec![(0.0, 2.5), (9.0, 2.5)],
            damping: 0.05,
            residual_acceleration: 0.0,
            minimum_base_shear: 0.0,
            eccentricity: 0.0,
            torsion_amplification: None,
        }],
        combinations: vec![
            own("E1", &[("dead", 1.2), ("live", 1.0)]),
            own("E2", &[("dead", 0.9), ("sinks", 1.0)]),
        ],
        with_loads,
        ..Default::default()
    }
}

#[test]
fn one_envelope_joins_loads_spectrum_and_supports_that_move() {
    let places = 13;
    let loads = ["U1", "U2", "U3", "only wind"];
    let shaken = ["E1", "E2"];
    let mut together = frame();
    let names = [&loads[..], &shaken[..]].concat();
    together.load_envelope_curve("all", &names, places);
    let one = together.response_spectrum(&quake(true)).unwrap();
    // Each kind in its own document, as before.
    let mut still = frame();
    still.load_envelope_curve("all", &loads, places);
    let still = still.static_linear().unwrap();
    let mut spectrum = frame();
    spectrum.load_envelope_curve("all", &shaken, places);
    let spectrum = spectrum.response_spectrum(&quake(false)).unwrap();
    for name in loads {
        let [a, b] = [&one, &still].map(|r| r.combination(name).unwrap());
        for (a, b) in a.nodes.iter().zip(&b.nodes) {
            for i in 0..6 {
                assert!((a.displacements[i] - b.displacements[i]).abs() < 1e-12);
                assert!((a.reactions[i] - b.reactions[i]).abs() < 1e-5);
            }
        }
    }
    assert!(spectrum.combinations.is_empty());
    let mut governed = std::collections::BTreeSet::new();
    let mut lengths = std::collections::BTreeSet::new();
    let [own, still, spectrum] = [&one, &still, &spectrum].map(|r| &r.load_envelopes[0]);
    for (m, member) in own.members.iter().enumerate() {
        // A load at a point adds its two sides to its member.
        let places = member.stations.len();
        lengths.insert(places);
        let parts = [&still.members[m], &spectrum.members[m]];
        assert!(parts.iter().all(|p| p.stations.len() == places));
        let rows = |k: usize, line: &LinePeaks, side: usize| -> Peaks {
            let (maximum, minimum) = match line.stations.get(k) {
                Some(station) => (&station.maximum, &station.minimum),
                None => (&line.extremes.maximum, &line.extremes.minimum),
            };
            [maximum, minimum][side].clone()
        };
        // Every place, and last the peaks.
        for k in 0..=places {
            for (side, sign) in [(0, 1.0), (1, -1.0)] {
                let found = rows(k, member, side);
                let [a, b] = parts.map(|p| rows(k, p, side));
                for i in 0..6 {
                    let value = |p: &Peaks| sign * p.value(i).unwrap();
                    let (most, from) = if value(&b) > value(&a) + 1e-6 {
                        (value(&b), &b.from[i])
                    } else {
                        (value(&a), &a.from[i])
                    };
                    assert!((value(&found) - most).abs() < 1e-5, "{m} {k} {i}");
                    let by_loads = loads.contains(&found.from[i].as_str());
                    if value(&a) > value(&b) + 1e-3 || value(&b) > value(&a) + 1e-3 {
                        assert_eq!(by_loads, loads.contains(&from.as_str()));
                        governed.insert(by_loads);
                    }
                    // Loads alone act together, so their whole row is known.
                    let known = found.rows[i].iter().flatten().count();
                    assert!(known == 6 || !by_loads, "{found:?}");
                }
            }
        }
    }
    assert_eq!(governed.len(), 2);
    assert_eq!(Vec::from_iter(lengths), [places, places + 2]);
}

#[test]
fn a_design_takes_both_kinds_of_combinations() {
    let mut input: Value = serde_json::from_str(WALLS).unwrap();
    let terms = json!([{"case": "D", "factor": 1.4}, {"case": "L", "factor": 1.7}]);
    input["combinations"] = json!([{"id": "U", "terms": terms}]);
    let wall = &mut input["concrete_design"]["walls"][0];
    wall["strength"] = json!(["U"]);
    let one = solved(&input);
    input["analyses"] = json!([{"method": "linearStatic"}]);
    let alone = solved(&input);
    let usage = |d: &Value| d["concrete_walls"][0].clone();
    let (a, b) = (usage(&one).to_string(), usage(&alone).to_string());
    assert!(a.len() > 100);
    // The same numbers but for rounding: both solve the loads in another order.
    let numbers = |v: &Value| -> Vec<f64> {
        let mut all = vec![];
        let mut left = vec![v.clone()];
        while let Some(value) = left.pop() {
            match value {
                Value::Array(list) => left.extend(list),
                // A tie between both ends goes to either.
                Value::Object(map) => {
                    let all = map.into_iter().filter(|(k, _)| k != "position");
                    left.extend(all.map(|(_, v)| v));
                }
                Value::Number(n) => all.extend(n.as_f64()),
                _ => {}
            }
        }
        all
    };
    let [x, y] = [&one, &alone].map(|d| numbers(&usage(d)));
    assert_eq!(x.len(), y.len(), "{a} {b}");
    for (x, y) in x.iter().zip(&y) {
        assert!((x - y).abs() <= 1e-6 * y.abs().max(1.0), "{x} {y}");
    }
}

#[test]
fn a_name_has_one_meaning() {
    let mut s = frame();
    s.combination("E1", &[("dead", 1.0)]);
    let message = s.response_spectrum(&quake(true)).unwrap_err().to_string();
    assert!(message.contains("E1"), "{message}");
    // Without asking for them, the combinations of the loads stay out.
    let found = frame().response_spectrum(&quake(false)).unwrap();
    assert!(found.combinations.is_empty() && found.seismic_combinations.len() == 2);
    let mut only = quake(true);
    only.combinations.clear();
    let found = frame().response_spectrum(&only).unwrap();
    assert!(found.seismic_combinations.is_empty() && found.combinations.len() == 4);
}
