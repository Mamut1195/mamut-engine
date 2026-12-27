//! Base plates with shear and with anchors in concrete, against counts by hand; see
//! `provenance/ENG-ANC-001.md`, whose crate has the published examples.
use engine_api::{run, validate, CancelToken, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/base-plate-anchorage.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn document(options: &Value) -> Value {
    let mut input = fixture();
    input["analyses"][0]["options"] = options.clone();
    input["analyses"][0]["options"]["all_limits"] = json!(true);
    input
}

fn outcome(input: &Value, status: Status) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, status, "{}", outcome.document);
    serde_json::from_str(&outcome.document).unwrap()
}

fn solve(options: &Value) -> Value {
    outcome(&document(options), Status::Ok)["connections"].take()
}

#[track_caller]
fn near(actual: &Value, expected: f64, tolerance: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1e-9),
        "{actual} is not {expected}"
    );
}

fn check<'a>(action: &'a Value, limit: &str) -> &'a Value {
    let mut all = action["limits"].as_array().unwrap().iter();
    let found = all.find(|c| c["limit"] == limit);
    found.unwrap_or_else(|| panic!("{limit} is missing: {}", action["limits"]))
}

/// Four anchors at 0.15 m from the center, 0.2 m deep, near the right side of the concrete.
fn plate() -> Value {
    json!({"id": "P", "method": "elastic", "plate": {"size": [0.4, 0.4], "thickness": 0.02},
        "modulus": 5e10, "bending": {"column": [0.2, 0.2], "stress": 240e6},
        "anchors": [{"grid": {"count": [2, 2], "spacing": [0.3, 0.3]}, "stiffness": 2e8, "strength": 100e3,
            "prying": {"arm": 0.05, "overhang": 0.05, "lengths": [0.04, 0.03]},
            "shear": {"strength": 50e3, "interaction": 2,
                "bending": {"arm": 0.04, "restraint": 2, "moment": 800}}}],
        "concrete": {"outline": [[-2, -2], [0.35, -2], [0.35, 2], [-2, 2]], "thickness": 0.25,
            "strength": 25e6, "strength_exponent": 0.5},
        "anchorage": {"depth": 0.2,
            "tension_breakout": {"coefficient": 300, "depth_exponent": 1.5, "spread": 1.5, "edge_factor": 0.7,
                "cracking_factor": 1.25, "factor": 0.7, "narrow": false},
            "pullout": {"bearing_area": 1e-3, "coefficient": 8, "cracking_factor": 1.4, "factor": 0.7},
            "shear_breakout": {"laws": [{"coefficient": 117, "distance_exponent": 1.5}], "spread": 1.5,
                "edge_factor": 0.7, "thickness_exponent": 0.5, "parallel_factor": 2, "cracking_factor": 1,
                "factor": 0.7, "rows": "nearest", "narrow": false},
            "pryout": {"coefficient": 2, "factor": 0.7},
            "interaction": {"exponent": 1, "limit": 1.2, "steel": true}},
        "actions": [{"id": "up", "force": [40e3, 0, 200e3]}]})
}

#[test]
fn uplift_with_shear_toward_an_edge() {
    let found = solve(&json!({"base_plates": [plate()]}));
    let action = &found["base_plates"][0]["actions"][0];
    // Each anchor has 50 kN and pries, since the plate yields at the column.
    let plastic = 0.02 * 0.02 * 240e6 / 4.0;
    let prying: f64 = (50e3 * 0.05 - plastic * 0.04) / 0.05;
    let own = &action["anchor_forces"][3];
    assert!(prying > 10e3);
    // Past the strength of the plate, prying stops where the anchor line yields.
    let most = plastic * 0.03 / 0.05;
    let pull = 50e3 + prying.min(most);
    near(&own["tension"], pull, 1e-9);
    near(&own["prying"], prying.min(most), 1e-9);
    near(&own["shear"][0], 10e3, 1e-9);
    near(&action["state"]["anchors"][3], 50e3, 1e-9);
    near(
        &check(action, "prying")["strength"],
        plastic * 0.07 / 0.05,
        1e-9,
    );
    // The anchors bend their own part of the plate, and nothing presses it.
    assert_eq!(check(action, "plate")["demand"], 0.0);

    let rod = check(action, "anchor_combined");
    let along = pull / 100e3 + 10e3 * 0.04 / 2.0 / 800.0;
    near(&rod["utilization"], math::hypot(along, 0.2), 1e-9);
    near(&check(action, "anchor_bending")["demand"], 200.0, 1e-9);

    // Cone of 0.3 m to each side, cut 0.2 m from the right anchors.
    let cone = check(action, "anchor_concrete_breakout_tension");
    let area = (0.3 + 0.3 + 0.2) * (0.3 + 0.3 + 0.3);
    let single = 300.0 * 5e3 * math::powf(0.2, 1.5) * 1.25 * 0.7;
    let strength = single * area / 0.36 * (0.7 + 0.3 * 0.2 / 0.3);
    near(&cone["body"]["area"], area, 1e-9);
    near(&cone["strength"], strength, 1e-9);
    near(&cone["demand"], 4.0 * pull, 1e-9);
    assert_eq!(cone["anchors"], json!([0, 1, 2, 3]));
    near(
        &check(action, "anchor_pullout")["strength"],
        1e-3 * 8.0 * 25e6 * 1.4 * 0.7,
        1e-9,
    );
    // The right row takes 40 kN, 0.2 m from the side, in 0.25 m of concrete.
    let edge = check(action, "anchor_concrete_breakout_shear");
    let single = 117.0 * 5e3 * math::powf(0.2, 1.5) * 0.7;
    let strength_v = single * (0.9 * 0.25) / (4.5 * 0.04) * math::sqrt(0.3 / 0.25);
    assert_eq!(
        (&edge["index"], &edge["anchors"]),
        (&json!(1), &json!([1, 3]))
    );
    near(&edge["demand"], 40e3, 1e-9);
    near(&edge["strength"], strength_v, 1e-9);
    near(
        &check(action, "anchor_pryout")["strength"],
        2.0 * strength,
        1e-9,
    );
    let sum = 4.0 * pull / strength + 40e3 / strength_v;
    let both = check(action, "anchor_interaction");
    near(&both["utilization"], sum / 1.2, 1e-9);
    // What governs is the worst of the list.
    let all = action["limits"].as_array().unwrap().iter();
    let most = all.fold(0.0, |m: f64, c| m.max(c["utilization"].as_f64().unwrap()));
    near(&action["governing"]["utilization"], most, 1e-12);

    // The same concrete, with its corners in the other sense: the same side by its corners.
    let mut turned = plate();
    turned["concrete"]["outline"] = json!([[-2, 2], [0.35, 2], [0.35, -2], [-2, -2]]);
    let found = solve(&json!({"base_plates": [turned]}));
    let again = check(
        &found["base_plates"][0]["actions"][0],
        "anchor_concrete_breakout_shear",
    );
    assert_eq!(again["index"], 1);
    near(&again["strength"], strength_v, 1e-9);
    // Yield lines give the lengths of a long plate: 4 √(3 + 4 e/m) of work.
    // Stronger rods, so that the plate and the rod fail together.
    let mut long = plate();
    long["anchors"][0]["strength"] = json!(200e3);
    long["anchors"][0]["prying"]
        .as_object_mut()
        .unwrap()
        .remove("lengths");
    let found = solve(&json!({"base_plates": [long]}));
    let strength = &check(&found["base_plates"][0]["actions"][0], "prying")["strength"];
    let plate = 4.0 * math::sqrt(7.0) * plastic;
    let bolt = (plate * 0.05 / 2.0 + 200e3 * 0.05) / 0.1;
    assert!(bolt < plate && bolt < 200e3);
    near(strength, bolt, 1e-4);
}

#[test]
fn shear_by_friction_and_by_a_lug() {
    let shoe = |force: [f64; 3]| {
        json!({"id": "S", "method": "elastic", "plate": {"size": [0.4, 0.4], "thickness": 0.03},
            "modulus": 5e10, "friction": {"coefficient": 0.4},
            "actions": [{"id": "a", "force": force}]})
    };
    let found = solve(&json!({"base_plates": [shoe([30e3, 40e3, -200e3])]}));
    let action = &found["base_plates"][0]["actions"][0];
    near(&check(action, "friction")["utilization"], 50.0 / 80.0, 1e-9);
    // Without compression, nothing takes the shear.
    let found = solve(&json!({"base_plates": [shoe([1e3, 0.0, 0.0])]}));
    assert_eq!(found["unstable"], json!(["S"]));

    let mut own = shoe([100e3, 0.0, -100e3]);
    own["lugs"] = json!([{"direction": [1, 0], "width": 0.2, "thickness": 0.04, "top": 0.03, "depth": 0.13,
        "share": 1, "bearing_stress": 20e6, "stress": 240e6, "shear_stress": 140e6, "group": "W"}]);
    let weld = json!([{"path": [[0.02, -0.1], [0.02, 0.1]], "throat": 0.01, "strength": 200e6},
        {"path": [[-0.02, -0.1], [-0.02, 0.1]], "throat": 0.01, "strength": 200e6}]);
    let group = json!({"id": "W", "method": "elastic", "welds": weld});
    let found = solve(&json!({"groups": [group], "base_plates": [own]}));
    let action = &found["base_plates"][0]["actions"][0];
    // 40 kN by friction and 60 kN by the lug, at 0.08 m: the resultant moves 48 mm.
    near(&action["base_shear"]["friction"], 40e3, 1e-9);
    near(&action["base_shear"]["lugs"][0][0], 60e3, 1e-9);
    near(&action["state"]["compression_at"][0], 0.048, 1e-9);
    near(
        &check(action, "lug_bearing")["strength"],
        20e6 * 0.2 * 0.1,
        1e-9,
    );
    let bending = 60e3 * 0.08 / (0.2 * 0.04 * 0.04 / 4.0 * 240e6);
    near(&check(action, "lug_bending")["utilization"], bending, 1e-9);
    let shear = 60e3 / (0.2 * 0.04 * 140e6);
    near(
        &check(action, "lug_combined")["utilization"],
        bending + shear,
        1e-9,
    );
    // Two lines 40 mm apart: a couple of 120 kN, and half of the shear.
    let sent = &found["groups"][0]["actions"][0];
    check(sent, "weld");
    let force = math::hypot(60e3 * 0.08 / 0.04, 30e3) / 0.2;
    near(
        &sent["governing"]["utilization"],
        force / (0.01 * 200e6),
        1e-9,
    );
    assert_eq!(sent["piece"], "S");
    // Along its face, the lug takes nothing.
    let mut own = shoe([0.0, 100e3, -100e3]);
    own["lugs"] = json!([{"direction": [1, 0], "width": 0.2, "thickness": 0.04, "top": 0.03,
        "depth": 0.13, "share": 1}]);
    let found = solve(&json!({"base_plates": [own]}));
    assert_eq!(found["unstable"], json!(["S"]));
}

#[test]
fn data_that_do_not_fit_say_what_to_change() {
    /// Takes out what a change left as null.
    fn without_nulls(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                fields.retain(|_, own| !own.is_null());
                fields.values_mut().for_each(without_nulls);
            }
            Value::Array(list) => list.iter_mut().for_each(without_nulls),
            _ => {}
        }
    }
    let rejected = |change: &dyn Fn(&mut Value), words: &str| {
        let mut own = plate();
        change(&mut own);
        without_nulls(&mut own);
        let input = document(&json!({"base_plates": [own]}));
        let report = validate(&input.to_string()).unwrap();
        assert!(report[0].cause.contains(words), "{report:?}");
        outcome(&input, Status::Invalid);
    };
    rejected(&|p| p["concrete"] = Value::Null, "needs the `concrete`");
    rejected(
        &|p| p["anchorage"]["shear_breakout"]["rows"] = Value::Null,
        "`each` or `nearest`",
    );
    rejected(
        &|p| p["anchorage"]["pullout"]["strength"] = json!(1e5),
        "`pullout` needs its `strength`, or",
    );
    rejected(
        &|p| p["anchorage"]["depth"] = json!(0.3),
        "deeper than the concrete",
    );
    rejected(
        &|p| p["anchors"][0]["strength"] = Value::Null,
        "needs the `strength` of the anchors",
    );
    rejected(
        &|p| p["anchors"][0]["shear"]["washer_group"] = json!("none"),
        "group none is missing",
    );
    rejected(
        &|p| {
            p["anchors"][0]["shear"] = Value::Null;
            p["anchorage"] = Value::Null;
        },
        "unless it has `friction`, `lugs`, or the `shear` of its anchors",
    );
    rejected(
        &|p| {
            p["anchors"][0]["shear"] = Value::Null;
            p["anchorage"] = Value::Null;
            p["friction"] = json!({"coefficient": 0.3});
            p["actions"][0]["moment"] = json!([0, 0, 1e3]);
        },
        "take a moment about z",
    );
}

/// The example has every limit, and the units change with each quantity.
#[test]
fn every_limit_in_other_units() {
    let input = fixture();
    let si = outcome(&input, Status::Ok)["connections"].take();
    let mut names = std::collections::BTreeSet::new();
    let pieces = ["base_plates", "groups"].map(|list| si[list].as_array().unwrap());
    for piece in pieces.into_iter().flatten() {
        for action in piece["actions"].as_array().unwrap() {
            for own in action["limits"].as_array().unwrap() {
                names.insert(own["limit"].as_str().unwrap().to_owned());
            }
        }
    }
    for name in [
        "pressure",
        "plate",
        "prying",
        "anchor",
        "anchor_shear",
        "anchor_bending",
        "anchor_combined",
        "anchor_concrete_breakout_tension",
        "anchor_pullout",
        "anchor_side_blowout",
        "anchor_bond",
        "anchor_concrete_breakout_shear",
        "anchor_pryout",
        "anchor_interaction",
        "friction",
        "lug_bearing",
        "lug_bending",
        "lug_shear",
        "lug_combined",
        "lug_breakout",
        "weld",
    ] {
        assert!(names.contains(name), "{name}");
    }
    let mut structure = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    structure.allow_experimental();
    let found = structure.run(input["analyses"][0].clone()).unwrap();
    let own = &found.connections.base_plates[0].actions[1];
    let bare = &si["base_plates"][0]["actions"][1];
    assert_eq!(own.limits.len(), bare["limits"].as_array().unwrap().len());
    for (a, b) in own.limits.iter().zip(bare["limits"].as_array().unwrap()) {
        let scale = if b["unit"] == "1" { 1.0 } else { 1e-3 };
        near(
            &json!(a.demand),
            b["demand"].as_f64().unwrap() * scale,
            1e-12,
        );
        near(&json!(a.utilization), a.demand / a.strength, 1e-12);
    }
    let force = &own.anchor_forces[0];
    let expected = bare["anchor_forces"][0]["tension"].as_f64().unwrap();
    near(&json!(force.tension), expected / 1e3, 1e-12);
}
