//! `compositeBeams`: units, a load on the lower part alone, and mistakes. The core compares
//! with exact solutions. See `provenance/ENG-SEC-013.md`.
use engine_api::{run, validate, CancelToken, Status};
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/composite-beams.json");

fn input() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn beams(input: &Value) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
    let document: Value = serde_json::from_str(&outcome.document).unwrap();
    document["composite_beams"].clone()
}

#[track_caller]
fn close(actual: &Value, expected: f64, relative: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

#[test]
fn the_wet_slab_bends_the_steel_alone() {
    let found = beams(&input());
    let wet = &found[0]["loads"][0];
    let (q, l, ei) = (10e3, 12.0, 210e9 * 2.313e-4);
    close(
        &wet["largest_deflection"]["value"],
        -5.0 * q * l * l * l * l / (384.0 * ei),
        1e-9,
    );
    let middle = &wet["stations"][6];
    let moment = q * l * l / 8.0;
    close(&middle["lower"]["moment"], moment, 1e-9);
    close(&middle["lower"]["stress"][0], moment * 0.2 / 2.313e-4, 1e-9);
    for absent in ["upper", "slip", "connection"] {
        assert!(middle.get(absent).is_none(), "{absent}");
    }
    assert!(wet.get("largest_slip").is_none());
}

#[test]
fn both_parts_balance_the_load_and_the_connectors_count_from_the_nearest_end() {
    let found = beams(&input());
    let live = found[0]["loads"][1]["stations"].as_array().unwrap();
    // 14 kN/m, and 60 kN at 3.5 m, where a station is added.
    assert_eq!(live.len(), 14);
    let reaction = 14e3 * 6.0 + 60e3 * 8.5 / 12.0;
    for s in &live[1..13] {
        let x = s["at"].as_f64().unwrap();
        let moment = reaction * x - 7e3 * x * x - 60e3 * f64::max(0.0, x - 3.5);
        close(&s["moment"], moment, 1e-8);
        let of = |part: &str, key: &str| s[part][key].as_f64().unwrap();
        let sum =
            of("upper", "moment") + of("lower", "moment") + of("lower", "axial") * (0.465 - 0.2);
        close(&s["moment"], sum, 1e-8);
        close(&s["upper"]["axial"], -of("lower", "axial"), 1e-8);
        let left = 330e3 * f64::min(x, 4.0) + 220e3 * f64::max(0.0, x - 4.0);
        close(
            &s["connection"],
            f64::min(left, 2.98e6 + 0.1e6 - left),
            1e-9,
        );
    }
}

#[test]
fn each_stretch_of_connectors_gives_its_force_along_it() {
    let found = beams(&input());
    let load = &found[0]["loads"][1];
    let slip_at = |at: &Value| {
        let stations = load["stations"].as_array().unwrap();
        let here = stations.iter().find(|s| s["at"] == *at).unwrap();
        here["slip"].as_f64().unwrap()
    };
    // Stiffness, strength, and stations: every metre, and 3.5 m.
    let given = [(3e8, 330e3, 6), (2e8, 220e3, 9)];
    let stretches = load["connectors"].as_array().unwrap();
    assert_eq!(stretches.len(), given.len());
    for (stretch, (stiffness, strength, stations)) in stretches.iter().zip(given) {
        let forces = stretch["forces"].as_array().unwrap();
        assert_eq!(forces.len(), stations);
        assert_eq!(forces[0]["at"], stretch["range"][0]);
        assert_eq!(forces[stations - 1]["at"], stretch["range"][1]);
        let mut largest = 0.0;
        for f in forces {
            close(&f["force"], stiffness * slip_at(&f["at"]), 1e-9);
            largest = f64::max(largest, f["force"].as_f64().unwrap().abs());
        }
        close(&stretch["utilization"], largest / strength, 1e-9);
    }
    // The slab alone on the beam has no force in its connectors.
    assert!(found[0]["loads"][0].get("connectors").is_none());
    // Without a strength there is nothing to compare with.
    let two_spans = &found[1]["loads"][0]["connectors"];
    assert_eq!(two_spans[0]["range"], json!([0.0, 15.0]));
    assert!(two_spans[0].get("utilization").is_none());
}

#[test]
fn mistakes_name_the_beam() {
    let rejected = |edit: &dyn Fn(&mut Value), words: &str| {
        let mut d = input();
        edit(&mut d["analyses"][0]["options"]["beams"][0]);
        let found = validate(&d.to_string()).unwrap();
        assert!(
            found[0].cause.contains("eam floor") && found[0].cause.contains(words),
            "{found:?}"
        );
    };
    rejected(&|b| b["supports"] = json!([{"at": 0}]), "two supports");
    rejected(&|b| b["connectors"][1]["range"] = json!([3, 12]), "overlap");
    rejected(&|b| b["upper"]["modulus"] = json!(0), "`upper`");
    rejected(
        &|b| b["loads"][1]["points"][0]["at"] = json!(12.5),
        "load live",
    );
    rejected(&|b| b["stations"] = json!(1), "`stations`");
}
