//! `groundImprovement`: both kinds through JSON, the units of its results, and its errors; see
//! `provenance/ENG-GEO-027.md`. The formulas are tested in `engine-geo`.
use engine_api::{CancelToken, Status, Structure, UnitSystem};
use serde_json::{json, Value};

mod support;

const FIXTURE: &str = include_str!("../fixtures/input/valid/ground-improvement.json");

fn solve(options: Value) -> (Status, String) {
    let mut s = Structure::space();
    s.allow_experimental();
    let document = s.document(json!({"method": "groundImprovement", "options": options}));
    let output = support::checked_run(&document.to_string(), &CancelToken::new(), |_| {});
    (output.status, output.document)
}

fn options() -> Value {
    let document: Value = serde_json::from_str(FIXTURE).unwrap();
    document["analyses"][0]["options"].clone()
}

fn near(found: f64, expected: f64, tolerance: f64) {
    assert!(
        (found - expected).abs() <= tolerance * expected.abs(),
        "{found} is not {expected}"
    );
}

#[test]
fn both_kinds_in_a_document() {
    let (status, si) = solve(options());
    assert_eq!(status, Status::Ok, "{si}");
    let si: Value = serde_json::from_str(&si).unwrap();

    let columns = &si["stone_columns"][0];
    let of = |v: &Value| v.as_f64().unwrap();
    near(of(&columns["area_ratio"]), 0.502_654_8 / 2.502_813_4, 1e-6);
    let layers = columns["layers"].as_array().unwrap();
    let sum: f64 = layers.iter().map(|l| of(&l["settlement"])).sum();
    near(of(&columns["settlement"]), sum, 1e-14);
    near(
        of(&columns["untreated"]),
        100e3 * (3.0 / 3e6 + 5.0 / 2e6),
        1e-14,
    );
    // The softer layer starts under three diameters, where it holds 9·Kp·c: the top one bulges.
    assert_eq!(columns["bulging"]["layer"], 0);
    near(of(&columns["bulging"]["column"]), 18.0 * 22e3, 1e-12);

    let grid = &si["rigid_inclusions"][0];
    let stations = grid["stations"].as_array().unwrap();
    let head = stations.iter().find(|s| s["depth"] == 0.0).unwrap();
    let area = std::f64::consts::PI * 0.04;
    let total = of(&head["force"]) + of(&head["stress"]) * (4.0 - area);
    near(total, 4.0 * 72e3, 1e-9);
    assert!(of(&grid["settlement"]) < of(&grid["untreated"]));
    // The default pieces are finer than the 0.25 m of the example.
    let mut fine = options();
    fine["rigid_inclusions"][0]
        .as_object_mut()
        .unwrap()
        .remove("max_element");
    let fine: Value = serde_json::from_str(&solve(fine).1).unwrap();
    let fine = &fine["rigid_inclusions"][0];
    near(of(&grid["settlement"]), of(&fine["settlement"]), 0.01);
    near(of(&grid["largest_force"]), of(&fine["largest_force"]), 0.01);
}

#[test]
fn the_values_go_in_the_units_of_the_caller() {
    let run = |units| {
        let mut s = Structure::space().with_units(units);
        s.allow_experimental();
        s.run(json!({"method": "groundImprovement", "options": options()}))
            .unwrap()
    };
    let (si, other) = (run(UnitSystem::Si), run(UnitSystem::NewtonMillimeter));
    let (a, b) = (&si.stone_columns[0], &other.stone_columns[0]);
    near(b.settlement, 1e3 * a.settlement, 1e-12);
    near(b.layers[1].cohesion, 1e-6 * a.layers[1].cohesion, 1e-12);
    let (a, b) = (&si.rigid_inclusions[0], &other.rigid_inclusions[0]);
    near(b.largest_stress, 1e-6 * a.largest_stress, 1e-12);
    near(b.largest_force, a.largest_force, 1e-12);
    near(
        b.neutral_plane.unwrap(),
        1e3 * a.neutral_plane.unwrap(),
        1e-12,
    );
    near(b.stations[0].depth, 1e3 * a.stations[0].depth, 1e-12);
}

#[test]
fn what_is_wrong_says_where() {
    let change = |path: &str, value: Value| {
        let mut options = options();
        *options.pointer_mut(path).unwrap() = value;
        let (status, found) = solve(options);
        assert_ne!(status, Status::Ok, "{path}");
        found
    };
    let found = change("/rigid_inclusions/0/length", json!(12.0));
    assert!(found.contains("rigid inclusions RI 0.4 at 2"), "{found}");
    assert!(found.contains("firm ground"), "{found}");
    let found = change("/stone_columns/0/modulus", json!(1e6));
    assert!(found.contains("stone columns GC 0.8 at 1.7"), "{found}");
    let mut both = options();
    both["stone_columns"][0]["cell_area"] = json!(2.5);
    assert!(solve(both).1.contains("`cell_area`, not both"));
    assert!(solve(json!({})).1.contains("ENG-E-0003"));
}
