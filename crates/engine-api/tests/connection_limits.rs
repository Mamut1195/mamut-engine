//! `all_limits` of `connections` and `connection_design`; see `provenance/ENG-CNX-003.md`.
use engine_api::{run, CancelToken, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};

const ALONE: &str = include_str!("../fixtures/input/valid/connections.json");
const JOINED: &str = include_str!("../fixtures/input/valid/connection-design.json");

fn solved(input: &Value) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let fine = matches!(outcome.status, Status::Ok | Status::Warning);
    assert!(fine, "{}", outcome.document);
    serde_json::from_str(&outcome.document).unwrap()
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().unwrap()
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{a} is not {b}");
}

/// Takes away what `all_limits` adds, and checks it on the way: demand over strength is the
/// utilization, and what governs an action is the worst of its own limits.
fn without_limits(connections: &mut Value) {
    for (name, pieces) in connections.as_object_mut().unwrap() {
        let Some(pieces) = pieces.as_array_mut().filter(|_| name != "unstable") else {
            continue;
        };
        for piece in pieces {
            let failed = piece.get("unstable").cloned().unwrap_or(json!([]));
            for row in piece["actions"].as_array_mut().unwrap() {
                let row = row.as_object_mut().unwrap();
                let fails = row.remove("unstable").is_some();
                assert_eq!(fails, list(&failed).contains(&row["action"]));
                let limits = row.remove("limits").unwrap_or(json!([]));
                let mut most: f64 = 0.0;
                for limit in list(&limits) {
                    let used = number(&limit["utilization"]);
                    near(number(&limit["demand"]) / number(&limit["strength"]), used);
                    // A row can yield before its joint reaches its strength.
                    if limit["limit"] != "row" {
                        most = most.max(used);
                    }
                }
                match row.get("governing") {
                    // It is in a group, which lists it.
                    Some(limit) if limit.get("piece").is_some() => {
                        assert!(number(&limit["utilization"]) >= most);
                    }
                    Some(limit) => near(number(&limit["utilization"]), most),
                    None => assert!(list(&limits).is_empty(), "{name} {limits}"),
                }
            }
        }
    }
}

#[test]
fn listing_the_limits_changes_nothing_else() {
    let mut input: Value = serde_json::from_str(ALONE).unwrap();
    let plain = solved(&input)["connections"].take();
    assert!(!plain.to_string().contains("limits"));
    input["analyses"][0]["options"]["all_limits"] = json!(true);
    let mut found = solved(&input)["connections"].take();
    without_limits(&mut found);
    assert_eq!(found, plain);
}

#[test]
fn a_group_lists_its_bolts_plates_and_the_parts_of_an_interaction() {
    let mut input: Value = serde_json::from_str(ALONE).unwrap();
    input["analyses"][0]["options"] = json!({"all_limits": true, "groups": [
        {"id": "G", "method": "elastic",
            "bolts": [{"points": [[0, 0], [0.1, 0]], "diameter": 0.02, "hole": 0.022,
                "strength": {"shear": 100e3, "tension": 80e3, "interaction": 2}}],
            "welds": [],
            "plates": [{"size": [0.4, 0.2], "thickness": 0.01, "crushing": 800e6,
                "tearing": 400e6, "loaded": true}],
            "actions": [{"id": "a", "force": [60e3, 0, 40e3], "at": [0.05, 0]}]}],
        "base_plates": [{"id": "B", "method": "elastic", "plate": {"size": [0.4, 0.4], "thickness": 0.02},
            "modulus": 1e10, "strength": 1e7, "actions": [{"id": "up", "force": [0, 0, 10]}]}]});
    let document = solved(&input);
    let row = &document["connections"]["groups"][0]["actions"][0];
    let of = |name: &str, bolt: usize| {
        let mut all = list(&row["limits"]).iter();
        all.find(|l| l["limit"] == name && l["index"] == bolt)
            .unwrap()
            .clone()
    };
    // Each bolt takes 30 kN in shear and 20 kN in tension.
    let expected = [
        ("bolt", math::hypot(0.3, 0.25), 1.0, "1"),
        ("bolt_shear", 30e3, 100e3, "N"),
        ("bolt_tension", 20e3, 80e3, "N"),
        ("bearing", 30e3, 800e6 * 0.02 * 0.01, "N"),
        // The bolt holds the plate back, toward the edge at −x, 200 mm from the origin.
        ("tearing", 30e3, 400e6 * 0.01 * (0.2 - 0.011), "N"),
    ];
    for (name, demand, strength, unit) in expected {
        let limit = of(name, 0);
        near(number(&limit["demand"]), demand);
        near(number(&limit["strength"]), strength);
        assert_eq!(limit["unit"], unit, "{name}");
    }
    assert_eq!(of("bearing", 1)["plate"], 0);
    // What nothing balances is said in its own row.
    let base = &document["connections"]["base_plates"][0]["actions"][0];
    assert_eq!(base["unstable"], true);

    // The typed results change the units of each limit by the quantity that it has.
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.allow_experimental();
    let found = s.run(input["analyses"][0].take()).unwrap().connections;
    let limits = &found.groups[0].actions[0].limits;
    let shear = limits.iter().find(|l| l.limit == "bolt_shear").unwrap();
    near(shear.demand, 30.0);
    near(shear.strength, 100.0);
    near(shear.utilization, 0.3);
}

/// In a structure, each check has the worst of each limit in each combination.
#[test]
fn a_joined_connection_has_the_worst_of_each_limit_in_each_case() {
    let mut input: Value = serde_json::from_str(JOINED).unwrap();
    let plain = solved(&input);
    input["connection_design"]["pieces"]["all_limits"] = json!(true);
    let found = solved(&input);
    let mut detail = found["connections"].clone();
    without_limits(&mut detail);
    assert_eq!(detail, plain["connections"]);
    for (own, bare) in list(&found["connection_design"])
        .iter()
        .zip(list(&plain["connection_design"]))
    {
        let mut same = own.clone();
        let limits = same.as_object_mut().unwrap().remove("limits").unwrap();
        assert_eq!(same, *bare);
        // Of equal ones, the first.
        let worst = list(&limits)
            .iter()
            .rev()
            .filter(|l| l["limit"] != "row")
            .max_by(|a, b| number(&a["utilization"]).total_cmp(&number(&b["utilization"])));
        let worst = worst.unwrap();
        near(
            number(&worst["utilization"]),
            number(&own["governing"]["utilization"]),
        );
        assert_eq!(worst["from"], own["governing"]["from"], "{}", own["id"]);
        // Every combination that can be balanced answers.
        let names = ["1.4D", "1.2D+1.6W", "0.9D-1.6W"];
        for name in names {
            let answered = list(&limits).iter().any(|l| l["from"] == name);
            let failed = own["unstable"]["from"] == name;
            assert!(answered || failed, "{} {name}", own["id"]);
        }
    }
}

/// Some options of `connections` with all their limits.
fn listed(mut options: Value) -> Value {
    let mut input: Value = serde_json::from_str(ALONE).unwrap();
    options["all_limits"] = json!(true);
    input["analyses"][0]["options"] = options;
    solved(&input)["connections"].take()
}

fn limit(row: &Value, name: &str, index: Option<usize>) -> Value {
    let mut all = list(&row["limits"]).iter();
    let found =
        all.find(|l| l["limit"] == name && l.get("index") == index.map(|i| json!(i)).as_ref());
    found
        .unwrap_or_else(|| panic!("no {name} in {row}"))
        .clone()
}

#[test]
fn a_plate_that_bends_compares_moments_per_width() {
    let found = listed(json!({"base_plates": [{"id": "B", "method": "elastic",
        "plate": {"size": [0.4, 0.4], "thickness": 0.02}, "modulus": 1e10,
        "bending": {"column": [0.2, 0.2], "stress": 250e6},
        "actions": [{"id": "down", "force": [0, 0, -400e3]}]}]}));
    let own = limit(&found["base_plates"][0]["actions"][0], "plate", Some(0));
    assert_eq!(own["unit"], "N·m/m");
    // 2.5 MPa on an overhang of 100 mm, against a plate of 20 mm.
    near(number(&own["demand"]), 2.5e6 * 0.1 * 0.1 / 2.0);
    near(number(&own["strength"]), 250e6 * 0.02 * 0.02 / 4.0);
}

#[test]
fn the_parts_of_a_limit_are_what_each_effect_uses_alone() {
    let found = listed(json!({
        "sections": [{"id": "S", "slabs": [[-0.15, 0.15, 0.008]], "web": 0.008,
            "buckling": {"length": 0.3, "thickness": 0.008, "edges": ["simple", "free"],
                "modulus": 200e9, "shear_modulus": 80e9, "stress": 345e6,
                "rule": {"curve": {"kind": "exponential", "base": 0.6, "limit": 1.4, "elastic": 0.8},
                    "factors": {"yield_stress": 1, "stiffness": 1, "strength": 0.9}}},
            "actions": [{"id": "both", "shear": 150e3, "moment": 20e3},
                {"id": "bent", "moment": 20e3}, {"id": "cut", "shear": 150e3}]}],
        "tube_joints": [{"id": "K", "width": 0.2, "gap": 0.05, "thickness": 0.009, "stress": 400e6,
            "branches": [{"size": [0.1, 0.1], "angle": 2.2}, {"size": [0.12, 0.1], "angle": 0.8}],
            "actions": [{"id": "both", "forces": [200e3, -215e3]},
                {"id": "first", "forces": [200e3, 0]}, {"id": "second", "forces": [0, -215e3]}]}]
    }));
    for (piece, whole, parts) in [
        (
            "sections",
            "buckling",
            [("buckling_normal", None), ("buckling_shear", None)],
        ),
        (
            "tube_joints",
            "plate",
            [("plate_branch", Some(0)), ("plate_branch", Some(1))],
        ),
    ] {
        let rows = &found[piece][0]["actions"];
        for (i, (name, index)) in parts.into_iter().enumerate() {
            let part = limit(&rows[0], name, index);
            let alone = number(&limit(&rows[i + 1], whole, None)["utilization"]);
            let used = number(&part["utilization"]);
            assert!(
                (used / alone - 1.0).abs() < 1e-5,
                "{name}: {used} is not {alone}"
            );
            assert_ne!(part["unit"], "1");
            assert!(number(&part["demand"]) > 1.0);
        }
    }
}
