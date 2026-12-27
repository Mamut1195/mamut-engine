//! `soilTests`: what each value says of itself, and both systems of units; see
//! `provenance/ENG-GEO-025.md`. The formulas are tested in `engine-geo`.
use engine_api::{CancelToken, SoilTest, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};

mod support;

const FIXTURE: &str = include_str!("../fixtures/input/valid/soil-tests.json");

fn structure(units: UnitSystem) -> Structure {
    let mut s = Structure::space().with_units(units);
    s.allow_experimental();
    s
}

fn solve(options: Value) -> (Status, Value) {
    let s = structure(UnitSystem::Si);
    let document = s.document(json!({"method": "soilTests", "options": options}));
    let output = support::checked_run(&document.to_string(), &CancelToken::new(), |_| {});
    let found: Value = serde_json::from_str(&output.document).unwrap();
    (output.status, found)
}

fn near(found: f64, expected: f64) {
    assert!(
        (found - expected).abs() <= 1e-9 * expected.abs(),
        "{found} is not {expected}"
    );
}

#[test]
fn every_value_says_where_it_comes_from() {
    let ground = json!({"water_depth": 2.0, "water_unit_weight": 9810.0, "layers": [
        {"thickness": 3.0, "unit_weight": 17e3, "saturated_unit_weight": 18e3},
        {"thickness": 9.0, "unit_weight": 18e3, "saturated_unit_weight": 20e3}]});
    let (status, found) = solve(json!({
        "grounds": [{"id": "B1", "profile": ground}],
        "samples": [{"id": "S1", "water_content": 0.24, "specific_gravity": 2.7,
            "unit_weight": 19.2e3, "assumed": ["specific_gravity"]}],
        "blow_counts": [{"id": "N1", "blows": 14, "energy_ratio": 0.72, "rod_length": 8.0,
            "ground": "B1", "depth": 7.0, "overburden": "liao_whitman",
            "correlations": ["hatanaka_uchida"]}],
        "shear_waves": [{"id": "V1", "velocity": 200.0, "density": 1900.0}],
        "shear_strengths": [{"id": "D1", "kind": "direct", "cohesionless": true,
            "specimens": [[100e3, 70e3], [200e3, 104e3], [300e3, 141e3]]}],
    }));
    assert_eq!(status, Status::Ok, "{found}");
    let tests: Vec<SoilTest> = serde_json::from_value(found["soil_tests"].clone()).unwrap();
    let [sample, blows, wave, shear] = &tests[..] else {
        panic!("{} tests", tests.len());
    };
    let origins: Vec<_> = sample.values[..3]
        .iter()
        .map(|v| v.origin.as_str())
        .collect();
    assert_eq!(origins, ["measured", "assumed", "calculated"]);
    near(sample.value("dry_unit_weight").unwrap(), 19.2e3 / 1.24);
    // σ'v = 2·17 + 1·18 + 4·20 − 5·9.81 = 82.95 kPa, and N60 = 14·1.2·0.95.
    let n1 = 14.0 * 1.2 * 0.95 * math::sqrt(100.0 / 82.95);
    near(blows.value("n1_60").unwrap(), n1);
    let angle = blows.estimate("hatanaka_uchida").unwrap();
    near(angle.value.to_degrees(), math::sqrt(15.4 * n1) + 20.0);
    assert_eq!(
        (angle.origin.as_str(), angle.in_range),
        ("estimated", Some(true))
    );
    assert!(angle.range.as_ref().unwrap().contains("Hatanaka"));
    near(wave.value("shear_modulus").unwrap(), 76e6);
    // Not asked, not there.
    assert!(wave.value("undrained_strength").is_none());
    let cohesion = &shear.values[0];
    assert_eq!((cohesion.value, cohesion.origin.as_str()), (0.0, "assumed"));
}

#[test]
fn the_values_go_in_the_units_of_the_caller() {
    let document: Value = serde_json::from_str(FIXTURE).unwrap();
    let analysis = &document["analyses"][0];
    let run = |units| structure(units).run(analysis.clone()).unwrap().soil_tests;
    let (si, other) = (run(UnitSystem::Si), run(UnitSystem::NewtonMillimeter));
    assert_eq!(si.len(), 10);
    for (a, b) in si.iter().zip(&other) {
        for (a, b) in a.values.iter().zip(&b.values) {
            let factor = match a.dimension.as_str() {
                "stress" => 1e-6,
                "unit_weight" => 1e-9,
                "velocity" => 1e3,
                _ => 1.0,
            };
            near(b.value, factor * a.value);
        }
    }
    let symbol = |i: usize| si[i].unified.as_ref().unwrap().symbol.as_str();
    assert_eq!([symbol(0), symbol(1)], ["CL", "SP-SM"]);
    // Qt = 900/52.38 and Fr = 22/900: Ic = 2.75, between 2.60 and 2.95.
    assert_eq!(si[4].behaviour.as_deref(), Some("silt_mixture"));
}

#[test]
fn what_is_missing_is_asked_for_and_never_filled() {
    let cone = |more: Value| {
        let mut c = json!({"id": "C1", "tip": 1e6, "sleeve": 2e4, "total_stress": 1e5,
            "effective_stress": 6e4});
        for (key, value) in more.as_object().unwrap() {
            c[key] = value.clone();
        }
        json!({"cones": [c]})
    };
    for (options, says) in [
        (json!({}), "it needs `samples`"),
        (
            cone(json!({"correlations": ["cone_factor"]})),
            "`cone_factor`",
        ),
        (
            cone(json!({"correlations": ["mayne_peuchen"]})),
            "pore pressure",
        ),
        (cone(json!({"pore": 1e5})), "`area_ratio`"),
        (
            cone(json!({"ground": "B9", "depth": 3.0})),
            "not in `grounds`",
        ),
        (
            json!({"blow_counts": [{"id": "N1", "blows": 9, "energy_ratio": 60}]}),
            "divide a percentage",
        ),
        (
            json!({"blow_counts": [{"id": "N1", "blows": 9, "energy_ratio": 0.6,
                "correlations": ["hatanaka_uchida"]}]}),
            "`overburden`",
        ),
        (
            json!({"samples": [{"id": "S1", "liquid_limit": 0.4}]}),
            "go together",
        ),
        (
            json!({"samples": [{"id": "S1", "assumed": ["void_ratio"]}]}),
            "`assumed` names void_ratio",
        ),
    ] {
        let (status, found) = solve(options);
        assert_eq!(status, Status::Invalid, "{says}");
        let text = found["diagnostics"].to_string();
        assert!(text.contains(says), "{text}");
    }
}
