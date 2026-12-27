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

#[test]
fn a_layout_measures_its_bolts_and_welds() {
    let limits = json!({"least_spacing": 0.07, "row_spacing": {"least": 0.06, "most": 0.06},
        "column_spacing": {"least": 0.08}, "weld_length": {"least": 0.1, "most": 0.15},
        "least_weld_spacing": 0.03,
        "edges": [{"ends": [[-0.05, -0.04], [0.2, -0.04]], "least": 0.04, "most": 0.03},
            {"ends": [[-0.05, -0.04], [-0.05, 0.2]], "least_weld": 0.01}]});
    let grid = json!({"count": [2, 3], "spacing": [0.06, 0.07], "center": [0.03, 0.07]});
    let paths = [
        json!([[-0.03, 0], [-0.03, 0.2]]),
        json!([[0.1, 0], [0.1, 0.1]]),
    ];
    let mut own = limits.clone();
    own["id"] = json!("own");
    own["grid"] = grid.clone();
    own["welds"] = json!([{"path": paths[0]}, {"path": paths[1]}]);
    let mut other = limits;
    other["id"] = json!("other");
    other["group"] = json!("both");
    let stiffness = json!({"shear": 1e8, "axial": 1e8});
    let weld = |path: &Value| json!({"path": path, "throat": 0.005, "stiffness": stiffness});
    let group = json!({"id": "both", "method": "elastic",
        "bolts": [{"grid": grid, "diameter": 0.02, "stiffness": stiffness}],
        "welds": [weld(&paths[0]), weld(&paths[1])]});
    // An edge cannot be both: that is refused before anything else.
    let text = refused(json!({"layouts": [own]}));
    assert!(
        text.contains("layout own: the `least` of a size cannot pass"),
        "{text}"
    );
    for layout in [&mut own, &mut other] {
        layout["edges"][0]["least"] = json!(0.03);
        layout["edges"][0]["most"] = json!(0.04);
    }
    let found = solved(json!({"layouts": [own, other], "groups": [group]}));
    assert_eq!(found["layouts"][0]["sizes"], found["layouts"][1]["sizes"]);
    assert_eq!(found["unmet"], json!(["own", "other"]));
    let own = &found["layouts"][0];
    let names = ["least_spacing", "least_column_spacing", "most_weld_length"];
    assert_eq!(own["unmet"], json!(names));
    let sizes = own["sizes"].as_array().unwrap();
    let expected = [
        ("least_spacing", 0.06, Some(false)),
        ("least_row_spacing", 0.06, Some(true)),
        ("most_row_spacing", 0.06, Some(true)),
        ("least_column_spacing", 0.07, Some(false)),
        ("most_column_spacing", 0.07, None),
        ("least_edge", 0.04, Some(true)),
        ("most_edge", 0.04, Some(true)),
        ("least_weld_edge", 0.04, None),
        ("least_edge", 0.05, None),
        ("least_weld_edge", 0.02, Some(true)),
        ("least_weld_length", 0.1, Some(true)),
        ("most_weld_length", 0.2, Some(false)),
        ("least_weld_spacing", 0.13, Some(true)),
    ];
    assert_eq!(sizes.len(), expected.len());
    for (size, (name, value, meets)) in sizes.iter().zip(expected) {
        assert_eq!(size["size"], name);
        near(number(&size["value"]), value);
        assert_eq!(size["meets"].as_bool(), meets, "{size}");
    }
    assert_eq!(sizes[7]["welds"], json!([0]));
    assert_eq!(sizes[8]["edge"], 1);

    let text = refused(
        json!({"layouts": [{"id": "turned", "row_spacing": {"most": 0.1},
        "points": [[0, 0], [0.05, 0.05]]}]}),
    );
    assert!(text.contains("`angle` of the rows"), "{text}");
    let text = refused(json!({"layouts": [{"id": "none"}]}));
    assert!(text.contains("give a `group`"), "{text}");
}

/// A layout of a structure needs no check, and a check on one is a mistake.
#[test]
fn a_structure_has_layouts_too() {
    let text = include_str!("../fixtures/input/valid/connection-design.json");
    let mut input: Value = serde_json::from_str(text).unwrap();
    input["connection_design"]["pieces"]["layouts"] =
        json!([{"id": "far", "points": [[0, 0], [0.2, 0]], "row_spacing": {"most": 0.15}}]);
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let found: Value = serde_json::from_str(&outcome.document).unwrap();
    assert_eq!(found["connections"]["unmet"], json!(["far"]), "{found}");
    input["connection_design"]["checks"][0]["piece"] = json!("far");
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert!(outcome.document.contains("piece far has no forces"));
}

#[test]
fn a_balance_finds_the_force_that_nobody_takes() {
    let forces = json!([
        {"force": [10e3, -20e3, 5e3], "at": [0.1, 0.2, -0.3], "moment": [100, 0, 0]},
        {"force": [-10e3, 20e3, 0]}]);
    // r × F = (0.2·5 − 0.3·20, −0.3·10 − 0.1·5, −0.1·20 − 0.2·10) kN·m.
    let moment = [-4.9e3, -3.5e3, -4e3];
    let mut whole = forces.clone();
    whole.as_array_mut().unwrap().push(
        // The rest, at another point: r × F = (0, −0.5·(−5), 0).
        json!({"force": [0, 0, -5e3], "at": [0.5, 0, 0],
            "moment": [-moment[0], -moment[1] - 2.5e3, -moment[2]]}),
    );
    let actions = json!([{"id": "open", "forces": forces}, {"id": "closed", "forces": whole}]);
    let found = solved(json!({"balances": [
        {"id": "node", "force": 1, "moment": 1, "actions": actions},
        {"id": "loose", "force": 5.1e3, "actions": actions},
        {"id": "free", "actions": actions}]}));
    let node = &found["balances"][0];
    for (i, own) in [0.0, 0.0, 5e3].into_iter().enumerate() {
        near(number(&node["actions"][0]["force"][i]), own);
        near(number(&node["actions"][0]["moment"][i]), moment[i]);
        assert!(number(&node["actions"][1]["moment"][i]).abs() < 1e-9);
    }
    assert_eq!(node["unmet"], json!(["open"]));
    assert_eq!(found["unmet"], json!(["node"]));
    assert!(found.get("governing").is_none());

    // A K joint has the same sums along its chord and across it.
    let (s, c) = engine_core::math::sin_cos(0.8);
    let branch = json!({"size": [0.1, 0.1], "angle": 0.8});
    let mut other = branch.clone();
    other["angle"] = json!(std::f64::consts::PI - 0.8);
    let found = solved(json!({
        "tube_joints": [{"id": "K", "width": 0.2, "thickness": 0.01, "stress": 300e6, "gap": 0.05,
            "branches": [branch, other], "actions": [{"id": "wind", "forces": [-200e3, 150e3]}]}],
        "balances": [{"id": "node", "actions": [{"id": "wind", "forces": [
            {"force": [-200e3 * c, -200e3 * s, 0]}, {"force": [-150e3 * c, 150e3 * s, 0]}]}]}]}));
    let (joint, node) = (
        &found["tube_joints"][0],
        &found["balances"][0]["actions"][0],
    );
    near(
        number(&node["force"][0]).abs(),
        number(&joint["actions"][0]["along"]).abs(),
    );
    near(
        number(&node["force"][1]),
        number(&joint["actions"][0]["out_of_balance"]),
    );
}

#[test]
fn bars_around_the_anchors_of_a_base_plate() {
    let cone = json!({"coefficient": 316, "depth_exponent": 1.5, "spread": 1.5, "edge_factor": 0.7,
        "cracking_factor": 1, "factor": 0.7, "narrow": false});
    let plate = |id: &str, bars: Option<Value>| {
        let mut own = json!({"id": id, "method": "elastic", "modulus": 1e11,
            "plate": {"size": [0.4, 0.4], "thickness": 0.03},
            "anchors": [{"grid": {"count": [2, 2], "spacing": [0.3, 0.3]}, "stiffness": 1e8,
                "strength": 150e3, "shear": {"strength": 80e3}}],
            "concrete": {"size": [0.8, 0.8], "thickness": 0.6, "strength": 25e6,
                "strength_exponent": 0.5},
            "anchorage": {"depth": 0.3, "tension_breakout": cone,
                "pryout": {"coefficient": 2, "factor": 0.7},
                "interaction": {"exponent": 1, "limit": 1.2, "steel": false}},
            "actions": [{"id": "lift", "force": [40e3, 0, 200e3]}]});
        if let Some(bars) = bars {
            own["anchorage"]["reinforcement"] = bars;
        }
        own
    };
    let shear = json!([{"direction": [1, 0], "strength": 25e3, "offset": 0.03, "arm": 0.3}]);
    let found = solved(json!({"base_plates": [
        plate("bare", None),
        plate("own", Some(json!({"tension": {"strength": 80e3}, "shear": shear}))),
        plate("shared", Some(json!({"tension": {"strength": 30e3, "reach": 0.11,
            "grid": {"count": [4, 2], "spacing": [0.1, 0.5]}}})))]}));
    let row = |i: usize| &found["base_plates"][i]["actions"][0];
    let use_of = |row: &Value, name: &str| {
        let mut all = row["limits"].as_array().unwrap().iter();
        all.find(|l| l["limit"] == name)
            .map(|l| number(&l["utilization"]))
    };
    // 200/4 and 40/4 kN on each anchor.
    let own = row(1);
    has(own, "anchor_reinforcement_tension", [50e3, 80e3], "N");
    has(own, "anchor_reinforcement_shear", [11e3, 25e3], "N");
    near(number(&own["reinforcement"]["shear"][0]), 11e3);
    near(number(&own["reinforcement"]["shear_left"]) + 1.0, 1.0);
    let cone_limit = "anchor_concrete_breakout_tension";
    assert!(use_of(row(0), cone_limit).is_some());
    assert!(use_of(own, cone_limit).is_none());
    // The pryout keeps its cone, and the interaction has the bars.
    let pryout = use_of(row(0), "anchor_pryout").unwrap();
    near(use_of(own, "anchor_pryout").unwrap(), pryout);
    let sheared = pryout.max(11.0 / 25.0);
    near(
        use_of(own, "anchor_interaction").unwrap(),
        (50.0 / 80.0 + sheared) / 1.2,
    );
    // Two bars at (±0.05, ±0.25) and (±0.15, ±0.25) near each anchor at (±0.15, ±0.15): only the
    // second one is within 0.11 m.
    let shared = &row(2)["reinforcement"];
    let bars: Vec<f64> = shared["bars"]
        .as_array()
        .unwrap()
        .iter()
        .map(number)
        .collect();
    for (i, bar) in bars.iter().enumerate() {
        let own = if [0, 3, 4, 7].contains(&i) { 50e3 } else { 0.0 };
        near(*bar + 1.0, own + 1.0);
    }
    near(number(&shared["offset"]) + 1.0, 1.0);
    has(row(2), "anchor_reinforcement_tension", [50e3, 30e3], "N");
    let governing = &found["base_plates"][2]["governing"];
    assert_eq!(governing["limit"], "anchor_reinforcement_tension");
    near(number(&governing["utilization"]), 5.0 / 3.0);

    let text = refused(json!({"base_plates": [plate("x", Some(json!({})))]}));
    assert!(text.contains("needs `tension`, `shear`, or both"), "{text}");
    let bars = json!({"tension": {"strength": 1, "points": [[0, 0]]}});
    let text = refused(json!({"base_plates": [plate("x", Some(bars))]}));
    assert!(text.contains("and their `reach`"), "{text}");
}

#[test]
fn a_ribbed_end_plate_takes_moment_and_axial_force() {
    let plate = |id: &str, more: Value| {
        let mut own = json!({"id": id, "width": 0.229, "gage": 0.146, "flange": [0.582, 0.602],
            "outer": 0.673, "inner": [0.531], "axis": 0.296, "thickness": 0.02, "stress": 300e6,
            "actions": [{"id": "wind", "moment": 300e3, "axial": 100e3}]});
        for (key, value) in more.as_object().unwrap() {
            own[key] = value.clone();
        }
        own
    };
    let flange = json!({"id": "flange", "width": 0.3, "gage": 0.146, "rows": [0.673, 0.531],
        "axis": 0.296, "thickness": 0.02, "stress": 300e6,
        "actions": [{"id": "push", "moment": 300e3, "axial": -100e3},
            {"id": "up", "moment": -50e3, "axial": 20e3}]});
    let found = solved(json!({"column_flanges": [flange], "end_plates": [
        plate("bare", json!({})), plate("ribbed", json!({"stiffener": {"end": 0.717}}))]}));
    let strength = |i: usize| number(&found["end_plates"][i]["strength"]);
    assert!(strength(1) > 1.1 * strength(0));
    let row = &found["end_plates"][1]["actions"][0];
    has(row, "plate", [329.6e3, strength(1)], "N·m");
    let flange = &found["column_flanges"][0];
    let own = number(&flange["strength"]);
    has(
        &flange["actions"][0],
        "flange_bending",
        [270.4e3, own],
        "N·m",
    );
    has(&flange["actions"][1], "flange_bending", [0.0, own], "N·m");

    for (more, says) in [
        (json!({"axis": null}), "needs `axis`"),
        (
            json!({"actions": [{"id": "pull", "moment": 1e3, "axial": 1e5}]}),
            "both flanges",
        ),
        (
            json!({"actions": [{"id": "up", "moment": -1e3}]}),
            "cannot be negative",
        ),
        (
            json!({"stiffener": {"end": 0.6}}),
            "from the edge of the end plate",
        ),
    ] {
        let mut wrong = plate("plate", more);
        if wrong["axis"].is_null() {
            wrong.as_object_mut().unwrap().remove("axis");
        }
        let text = refused(json!({"end_plates": [wrong]}));
        assert!(text.contains(says), "{text}");
    }

    // A splice sends its web, with its axial force, to a piece that knows its axis.
    let mut taker = plate("plate", json!({"actions": []}));
    let mut splice = json!({"id": "splice", "sharing": "elastic",
        "section": {"depth": 0.5, "widths": [0.2, 0.2], "flanges": [0.016, 0.016], "web": 0.01},
        "sends": [{"part": "web", "to": ["plate"]}],
        "actions": [{"id": "wind", "axial": 60e3, "moment": 200e3}]});
    let found = solved(json!({"splices": [splice], "end_plates": [taker]}));
    let web = &found["splices"][0]["actions"][0]["web"];
    let row = &found["end_plates"][0]["actions"][0];
    let demand = number(&web["moment"]) + 0.296 * number(&web["axial"]);
    has(row, "plate", [demand, strength(0)], "N·m");
    assert!(row.get("left_out").is_none(), "{row}");
    taker.as_object_mut().unwrap().remove("axis");
    splice["id"] = json!("other");
    let found = solved(json!({"splices": [splice], "end_plates": [taker]}));
    let row = &found["end_plates"][0]["actions"][0];
    has(row, "plate", [number(&web["moment"]), strength(0)], "N·m");
    near(number(&row["left_out"]["axial"]), number(&web["axial"]));
}
