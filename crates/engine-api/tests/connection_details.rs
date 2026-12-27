//! Doubler plates and other details of `connections`, against hand calculations; see
//! `provenance/ENG-CNX-005.md`.
use engine_api::{run, CancelToken, Status};
use serde_json::{json, Value};

fn run_lists(lists: Value) -> (bool, Value) {
    let mut input: Value =
        serde_json::from_str(include_str!("../fixtures/input/valid/connections.json")).unwrap();
    input["analyses"][0]["options"] = lists;
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let fine = matches!(outcome.status, Status::Ok | Status::Warning);
    (fine, serde_json::from_str(&outcome.document).unwrap())
}

/// Runs some lists with every limit, and gives `connections`.
#[track_caller]
fn solved(mut lists: Value) -> Value {
    lists["all_limits"] = json!(true);
    let (fine, mut document) = run_lists(lists);
    assert!(fine, "{document}");
    document["connections"].take()
}

/// What the error of a wrong input says.
#[track_caller]
fn refused(lists: Value) -> String {
    let (fine, document) = run_lists(lists);
    assert!(!fine, "{document}");
    document["diagnostics"].to_string()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1e-6), "{a} is not {b}");
}

/// Demand, strength, and unit of a limit of a row.
#[track_caller]
fn has(row: &Value, name: &str, [demand, strength]: [f64; 2], unit: &str) {
    let mut all = row["limits"].as_array().unwrap().iter();
    let found = all.find(|l| l["limit"] == name);
    let found = found.unwrap_or_else(|| panic!("no {name} in {row}"));
    near(found["demand"].as_f64().unwrap(), demand);
    near(found["strength"].as_f64().unwrap(), strength);
    assert_eq!(found["unit"], unit);
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or_else(|| panic!("{value}"))
}

#[test]
fn doubler_plates_have_their_shear_and_their_welds() {
    let weld = json!({"throat": 0.006, "strength": 200e6});
    let panel = |id: &str, more: Value, moments: [f64; 2]| {
        let mut plate = json!({"thickness": 0.01, "yield_stress": 200e6, "side_weld": weld,
            "end_weld": {"throat": 0.004, "strength": 200e6}});
        for (key, value) in more.as_object().unwrap() {
            plate[key] = value.clone();
        }
        json!({"id": id, "width": 0.4, "height": 0.5, "thickness": 0.015, "shear_modulus": 80e9,
            "yield_stress": 200e6, "doublers": [plate],
            "actions": [{"id": "sway", "moments": moments, "column_shear": 100e3}]})
    };
    let found = solved(json!({"panels": [
        panel("same", json!({}), [400e3, 150e3]),
        panel("narrow", json!({"width": 0.3}), [-400e3, 0.0]),
        panel("full", json!({"develop": true}), [400e3, 150e3])]}));
    let [same, narrow, full] = [0, 1, 2].map(|i| &found["panels"][i]);
    // 550/0.5 − 100 = 1000 kN, by thickness: 10 of 25 mm.
    let row = &same["actions"][0];
    near(number(&same["strength"]), 200e6 * 0.4 * 0.025);
    near(number(&same["stiffness"]), 80e9 * 0.4 * 0.025);
    near(number(&same["rotational_stiffness"]), 40e9 * 0.4 * 0.025);
    near(number(&row["shear"]), 1e6);
    near(number(&row["doublers"][0]["shear"]), 400e3);
    near(number(&row["doublers"][0]["flow"]), 1e6);
    has(row, "panel", [1e6, 2e6], "N");
    has(row, "doubler_side_weld", [1e6, 1.2e6], "N/m");
    has(row, "doubler_end_weld", [1e6, 0.8e6], "N/m");
    assert_eq!(same["governing"]["limit"], "doubler_end_weld");
    assert_eq!(same["governing"]["index"], 0);
    // −900 kN between 0.4·15 and 0.3·10.
    let plate = &narrow["actions"][0]["doublers"][0];
    near(number(&plate["shear"]), -300e3);
    near(number(&plate["flow"]), -1e6);
    has(
        &full["actions"][0],
        "doubler_side_weld",
        [2e6, 1.2e6],
        "N/m",
    );
    near(number(&full["actions"][0]["doublers"][0]["flow"]), 1e6);

    let mut wrong = panel("panel", json!({}), [1.0, 0.0]);
    wrong["doublers"][0]["side_weld"]["throat"] = json!(0);
    let text = refused(json!({"panels": [wrong]}));
    assert!(text.contains("panel panel: doublers 0"), "{text}");
}
