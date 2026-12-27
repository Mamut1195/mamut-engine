//! Checks of `connections` on webs, plates, tubes, and hinges, against hand calculations; see
//! `provenance/ENG-CNX-003.md`.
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

fn rule() -> Value {
    json!({"curve": {"kind": "points", "points": [[0, 0.5]]},
        "factors": {"yield_stress": 1, "stiffness": 1, "strength": 1}})
}

#[test]
fn a_flange_force_meets_the_web_the_flange_and_their_plates() {
    let web = json!({"thickness": 0.01, "bearing": 0.02,
        "yielding": {"depth": 0.03, "slope": 2.5, "stress": 300e6},
        "crippling": {"coefficient": 1, "slope": 0, "offset": 0, "exponent": 1, "flange": 0.01,
            "depth": 0.4, "modulus": 200e9, "stress": 200e6},
        "buckling": {"height": 0.4, "modulus": 200e9, "stress": 200e6, "coefficient": 20},
        "flange": {"strength": 320e3}});
    let mut helped = web.clone();
    helped["stiffeners"] = json!({"count": 2, "width": 0.1, "thickness": 0.012, "length": 0.3,
        "clip": 0.02, "stress": 250e6, "shear_stress": 150e6,
        "flange_weld": {"throat": 0.005, "strength": 200e6},
        "web_weld": {"throat": 0.004, "strength": 200e6},
        "buckling": {"strip": 0.25, "length": 0.3, "modulus": 200e9, "stress": 250e6,
            "rule": rule()}});
    let mut least = helped.clone();
    least["stiffeners"]["least"] = json!(500e3);
    let actions = json!([{"id": "push", "force": -400e3}, {"id": "pull", "force": 400e3},
        {"id": "turn", "force": 0, "moment": 1e3}]);
    let found = solved(json!({"web_forces": [
        {"id": "bare", "web": web, "actions": actions},
        {"id": "helped", "web": helped, "actions": actions},
        {"id": "least", "web": least, "actions": [{"id": "small", "force": 10e3}]}]}));
    let bare = &found["web_forces"][0];
    // 0.17 m of web; 1e-4 √(200e9·200e6) = 632 kN; 20·1e-6·√(4e19)/0.4 = 316 kN.
    let root = engine_core::math::sqrt(4e19);
    let (yielding, crippling, buckling) = (510e3, 1e-4 * root, 20e-6 * root / 0.4);
    near(bare["yielding"].as_f64().unwrap(), yielding);
    let (push, pull) = (&bare["actions"][0], &bare["actions"][1]);
    has(push, "web_yielding", [400e3, yielding], "N");
    has(push, "web_crippling", [400e3, crippling], "N");
    has(push, "web_buckling", [400e3, buckling], "N");
    assert_eq!(push["governing"]["limit"], "web_buckling");
    has(pull, "flange_bending", [400e3, 320e3], "N");
    assert!(!pull["limits"].to_string().contains("crippling"));
    // 1 kN·m over 20 mm: 200 kN, that push one half and pull the other.
    let turn = &bare["actions"][2];
    has(turn, "web_buckling", [200e3, buckling], "N");
    has(turn, "flange_bending", [200e3, 320e3], "N");
    // The plates take what passes the weakest limit.
    let push = &found["web_forces"][1]["actions"][0];
    let rest = 400e3 - buckling;
    near(push["stiffener_force"].as_f64().unwrap(), rest);
    has(
        push,
        "stiffener_flange",
        [rest, 2.0 * 0.08 * 0.012 * 250e6],
        "N",
    );
    has(
        push,
        "stiffener_web",
        [rest, 2.0 * 0.26 * 0.012 * 150e6],
        "N",
    );
    has(push, "stiffener_flange_weld", [rest / 0.32, 1e6], "N/m");
    has(push, "stiffener_web_weld", [rest / 1.04, 0.8e6], "N/m");
    // The curve leaves one half of the yield load of 2·1200 + 2500 mm².
    has(
        push,
        "stiffener_buckling",
        [rest, 0.5 * 4900e-6 * 250e6],
        "N",
    );
    assert_eq!(push["governing"]["limit"], "stiffener_flange_weld");
    let pull = &found["web_forces"][1]["actions"][1];
    has(
        pull,
        "stiffener_flange",
        [80e3, 2.0 * 0.08 * 0.012 * 250e6],
        "N",
    );
    assert!(!pull["limits"].to_string().contains("stiffener_buckling"));
    let small = &found["web_forces"][2]["actions"][0];
    near(small["stiffener_force"].as_f64().unwrap(), 500e3);
}

#[test]
fn a_column_flange_is_stronger_with_a_plate() {
    let flange = json!({"id": "bare", "width": 0.3, "gage": 0.12, "rows": [0.55, 0.45],
        "thickness": 0.02, "stress": 300e6, "actions": [{"id": "sway", "moment": 100e3}]});
    let mut held = flange.clone();
    held["id"] = json!("held");
    held["stiffener"] = json!([0.49, 0.51]);
    let mut ends = held.clone();
    ends["id"] = json!("at the end");
    ends["end"] = json!(0.6);
    let found = solved(json!({"column_flanges": [flange, held, ends]}));
    let of = |i: usize| found["column_flanges"][i]["strength"].as_f64().unwrap();
    assert!(of(1) > 1.1 * of(0) && of(2) < of(1));
    let row = &found["column_flanges"][0]["actions"][0];
    has(row, "flange_bending", [100e3, of(0)], "N·m");
}

#[test]
fn mistakes_in_a_web_say_what_to_change() {
    let web = |more: Value| {
        let mut web = json!({"thickness": 0.01, "bearing": 0});
        for (key, value) in more.as_object().unwrap() {
            web[key] = value.clone();
        }
        json!({"web_forces": [{"id": "W", "web": web,
            "actions": [{"id": "a", "force": 1, "moment": 1}]}]})
    };
    let yielding = json!({"depth": 0.03, "slope": 2.5, "stress": 300e6});
    for (more, says) in [
        (json!({}), "something to compare"),
        (json!({"end": 0.1, "yielding": yielding}), "`end_zone`"),
        (json!({"yielding": yielding}), "`bearing` length"),
        (json!({"flange": {"coefficient": 6}}), "`flange` needs"),
        (
            json!({"buckling": {"height": 0.3, "modulus": 2e11, "stress": 3e8, "poisson": 0.3}}),
            "`poisson`, `width`, and `rule`",
        ),
    ] {
        let text = refused(web(more));
        assert!(
            text.contains(says) && text.contains("web force W"),
            "{text}"
        );
    }
}
