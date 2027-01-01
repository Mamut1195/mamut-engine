//! `piles` against values worked by hand; see `provenance/ENG-GEO-017.md`.
use engine_api::{
    localize_document, run, validate, CancelToken, Lang, Status, Structure, UnitSystem,
};

use engine_core::math;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/piles.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn document(options: &Value) -> Value {
    let mut input = fixture();
    input["analyses"][0]["options"] = options.clone();
    input
}

fn outcome(input: &Value, status: Status) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, status, "{}", outcome.document);
    serde_json::from_str(&outcome.document).unwrap()
}

fn found(options: &Value) -> Value {
    outcome(&document(options), Status::Ok)
}

fn near(actual: &Value, expected: f64, tolerance: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1e-9),
        "{actual} is not {expected}"
    );
}

fn close(actual: &Value, expected: f64) {
    near(actual, expected, 1e-9);
}

/// Square pile of 0.4 m in clay with su = 50 kPa and linear curves. Its shaft holds 40 kN/m, and
/// its toe 72 kN.
fn plain() -> Value {
    json!({
        "soils": [{"id": "clay", "layers": [{"thickness": 40, "unit_weight": 18e3,
            "undrained_strength": [50e3, 50e3], "tension_ratio": 0.8,
            "alpha": {"adhesion": 0.5, "bearing_factor": 9},
            "p_y": {"kind": "points", "points": [[0, 0, 0], [0.1, 1e6, 1e6]]},
            "t_z": {"kind": "points", "points": [[0, 0], [0.01, 1]]}}]}],
        "piles": [{"id": "P", "soil": "clay", "length": 20, "width": 0.4, "perimeter": 1.6,
            "toe_area": 0.16, "area": 0.16, "modulus": 30e9, "inertia": math::powi(0.4, 4) / 12.0,
            "loads": [{"id": "push", "axial": 100e3, "lateral": 20e3, "moment": 30e3},
                {"id": "pull", "axial": -90e3}, {"id": "side", "lateral": 20e3, "moment": 30e3}],
            "capacities": [{"id": "alpha", "shaft": ["alpha"], "toe": "alpha"}]}]
    })
}

#[test]
fn a_pile_alone_against_closed_forms() {
    let mut options = plain();
    options["soils"][0]["water_depth"] = json!(4);
    options["soils"][0]["water_unit_weight"] = json!(10e3);
    options["soils"][0]["layers"][0]["saturated_unit_weight"] = json!(19e3);
    let pile = &mut options["piles"][0];
    pile["unit_weight"] = json!(24e3);
    pile["capacities"][0]["resistance_factors"] = json!({"shaft": 0.6, "toe": 0.5, "tension": 0.5});
    pile["neutral_plane"] = json!({"capacity": "alpha", "loads": ["push"]});
    pile["lateral"] = json!({"loads": ["side"]});
    pile["broms"] = json!({"ground": "clay", "strength": 50e3, "yield_moment": 1e9,
        "head": "fixed", "resistance_factor": 0.5});
    let result = found(&options)["piles"][0].take();

    let capacity = &result["capacities"][0];
    let weight = 0.16 * (24e3 * 20.0 - 10e3 * 16.0);
    close(&capacity["shaft"], 800e3);
    close(&capacity["toe"], 72e3);
    close(&capacity["weight"], weight);
    let compression = 0.6 * 800e3 + 0.5 * 72e3 - weight;
    close(&capacity["compression"], compression);
    close(&capacity["tension"], 0.5 * 640e3 + weight);
    close(
        &capacity["in_compression"]["utilization"],
        100e3 / compression,
    );
    assert_eq!(capacity["in_tension"]["from"], "pull");

    // 100 + 40·z = 72 + 40·(20 − z).
    let plane = &result["neutral_planes"][0];
    close(&plane["depth"], 9.65);
    close(&plane["largest_force"], 100e3 + 40e3 * 9.65);

    // Hetényi, for a long pile with a force and the moment of a force above its head.
    let (k, h, m) = (1e7, 20e3, 30e3);
    let ei = 30e9 * math::powi(0.4, 4) / 12.0;
    let beta = math::sqrt(math::sqrt(k / (4.0 * ei)));
    let lateral = &result["lateral"][0];
    let y = 2.0 * h * beta / k + 2.0 * m * beta * beta / k;
    near(&lateral["displacement"], y, 2e-4);
    let slope = -2.0 * h * beta * beta / k - 4.0 * m * beta * beta * beta / k;
    near(&lateral["slope"], slope, 2e-4);
    near(&lateral["head_moment"], m, 1e-8);
    assert!(lateral["moment"].as_f64().unwrap() > m);

    let broms = &result["broms"];
    assert_eq!(broms["failure_mode"], "short");
    close(&broms["resisted"], 0.5 * 9.0 * 50e3 * 0.4 * (20.0 - 0.6));
}

/// Linear t-z and q-z curves: `EA·w'' = k·w` with a spring at the toe.
#[test]
fn settlement_and_loads_that_nothing_holds() {
    let mut options = plain();
    let pile = &mut options["piles"][0];
    pile["head_depth"] = json!(1);
    pile["loads"] = json!([{"id": "push", "axial": 100e3}, {"id": "pull", "axial": -90e3},
        {"id": "most", "axial": 900e3, "lateral": 1e9}]);
    pile["settlement"] = json!({"capacity": "alpha", "toe_curve": [[0, 0], [0.02, 1]],
        "toe_settlements": [0]});
    pile["lateral"] = json!({"head": "fixed", "loads": ["most"]});
    let result = found(&options)["piles"][0].take();
    let (ea, side, toe) = (0.16 * 30e9, 1.6 * 25e3 / 0.01, 72e3 / 0.02);
    let mu = math::sqrt(side / ea);
    let grow = math::exp(2.0 * mu * 20.0);
    let tanh = (grow - 1.0) / (grow + 1.0);
    let push = |toe: f64| {
        let ratio = toe / (ea * mu);
        ea * mu * (tanh + ratio) / (1.0 + ratio * tanh)
    };
    let states = &result["settlements"];
    near(&states[0]["settlement"], 100e3 / push(toe), 1e-7);
    // The toe does not pull, and the shaft answers with 0.8.
    let side = 0.8 * side;
    let mu = math::sqrt(side / ea);
    let grow = math::exp(2.0 * mu * 20.0);
    let pull = ea * mu * (grow - 1.0) / (grow + 1.0);
    near(&states[1]["settlement"], -90e3 / pull, 1e-7);
    assert_eq!(states[0]["largest_force_depth"], 1.0);
    for lost in [&states[2], &result["lateral"][0]] {
        assert_eq!(lost["from"], "most");
        let reason = lost["failure"].as_str().unwrap();
        assert!(reason.contains("hold"), "{reason}");
        assert!(lost.get("settlement").is_none() && lost.get("moment").is_none());
    }
    assert_eq!(result["settlement_curve"][0]["load"], 0.0);
}

/// Four piles at (±1, ±0.8) with the stiffness of numbers.
fn group() -> Value {
    json!({
        "soils": [{"id": "clay", "layers": [{"thickness": 40, "unit_weight": 18e3,
            "undrained_strength": [50e3, 50e3],
            "consolidation": {"volume_compressibility": 1e-7}}]}],
        "groups": [{"id": "G",
            "columns": [{"id": "C", "at": [0, 0, 0], "shape": {"size": [0.5, 0.5]}}],
            "heads": [{"id": "h", "axial": 200e6, "lateral": [{"displacement": 10e6}],
                "tension": "none", "resisted": {"compression": 800e3},
                "shape": {"diameter": 0.4}}],
            "piles": [{"id": "1", "head": "h", "at": [1, 0.8, 0]},
                {"id": "2", "head": "h", "at": [-1, 0.8, 0]},
                {"id": "3", "head": "h", "at": [-1, -0.8, 0]},
                {"id": "4", "head": "h", "at": [1, -0.8, 0]}],
            "cap": {"outline": [[1.5, 1.3], [-1.5, 1.3], [-1.5, -1.3], [1.5, -1.3]],
                "weight": 20e3, "middle": 0,
                "sections": [{"id": "x", "point": [0.25, 0], "normal": [1, 0]}],
                "punching": [{"id": "c", "column": "C", "distance": 0.35}]},
            "struts": {"height": 0.8},
            "block": {"soil": "clay", "size": [2.4, 2.0], "depth": 20,
                "capacity": {"strength": 50e3, "efficiency": 0.7, "resistance_factor": 0.5},
                "settlement": {"depth": 20, "spread": 0, "pressure_spread": 0.5, "bottom": 30}}}],
        "group_loads": [{"group": "G", "loads": [
            {"id": "even", "forces": [{"force": [0, 0, -2000e3]}], "weight_factor": 0},
            {"id": "wind", "forces": [{"force": [40e3, 30e3, -1800e3], "moment": [0, 400e3, 0]}]},
            {"id": "back", "forces": [{"force": [0, 0, -1000e3], "moment": [0, -800e3, 0]}],
                "weight_factor": 0},
            {"id": "over", "forces": [{"force": [0, 0, -500e3], "moment": [0, -800e3, 0]}],
                "weight_factor": 0}]}]
    })
}

#[test]
fn a_group_tells_the_load_that_governs() {
    let result = found(&group())["pile_groups"][0].take();
    // The cap weighs 156 kN: V/4 ± M/(4·1).
    let state = &result["loads"][1];
    close(&state["force"][2], -1956e3);
    close(&state["piles"][0]["axial"], 489e3 + 100e3);
    close(&state["piles"][1]["axial"], 489e3 - 100e3);
    close(&state["piles"][0]["shear"][0], 10e3);
    close(
        &state["piles"][0]["shear"][1].as_f64().map(f64::abs).into(),
        7.5e3,
    );

    // Its resultant is outside the piles, and these do not pull.
    let lost = &result["loads"][3];
    let reason = lost["failure"].as_str().unwrap();
    assert!(reason.contains("do not hold the cap"), "{reason}");
    assert!(lost.get("piles").is_none());

    let (first, second) = (&result["piles"][0], &result["piles"][1]);
    assert_eq!(first["compression"]["from"], "wind");
    close(&first["compression"]["utilization"], 589.0 / 800.0);
    assert_eq!(second["compression"]["from"], "even");
    close(&second["compression"]["demand"], 500e3);
    close(&first["shear"]["demand"], 12.5e3);
    assert!(first.get("tension").is_none());

    // Beyond the face: two piles, less the weight of 1.25 m by 2.6 m of cap.
    let section = &result["sections"][0];
    assert_eq!(section["bottom"]["from"], "wind");
    close(&section["width"], 2.6);
    let weight = 20e3 * 1.25 * 2.6;
    close(&section["bottom"]["shear"], 2.0 * 589e3 - weight);
    close(
        &section["bottom"]["moment"],
        2.0 * 589e3 * 0.75 - weight * 0.625,
    );
    let punching = &result["punching"][0];
    close(&punching["force"]["force"], -2000e3);
    assert_eq!(punching["moment"]["from"], "back");
    close(&punching["moment"]["moment"][1], -800e3);

    // R at (1, 0.8) under 0.8 m: a tie takes R·1/0.8 along x and R·0.8/0.8 along y.
    let tie = |piles: [&str; 2]| {
        let ties = result["ties"].as_array().unwrap();
        ties.iter().find(|t| t["piles"] == json!(piles)).unwrap()
    };
    // In "even", with 500 kN in each; in "wind" the sides at +x have 589 kN.
    close(&tie(["1", "2"])["force"], 500e3 / 0.8);
    close(&tie(["1", "4"])["force"], 589e3);
    assert_eq!(tie(["1", "4"])["from"], "wind");
    close(
        &result["struts"][1]["force"],
        500e3 * math::sqrt(1.0 + 0.64 + 0.64) / 0.8,
    );

    let block = &result["block"];
    close(&block["piles"], 0.7 * 4.0 * 800e3);
    let own = 2.0 * 4.4 * 20.0 * 50e3 + 4.8 * 50e3 * 9.0;
    close(&block["block"], 0.5 * own);
    close(&block["in_compression"]["resisted"], 0.7 * 4.0 * 800e3);
    // ∫ q·B·L·mv/((B + z)(L + z)) dz from 0 to 10 m.
    let sum = math::ln((2.4 / 12.4) / (2.0 / 12.0)) / 0.4;
    near(
        &block["settlement"]["settlement"],
        2000e3 * 1e-7 * sum,
        2e-3,
    );
}

/// With the curves of a pile, each head ends where that pile alone does under the same forces.
#[test]
fn the_curves_of_a_pile_give_the_stiffness() {
    let mut options = fixture()["analyses"][0]["options"].take();
    let head = &mut options["groups"][0]["heads"][0];
    head["axial_factor"] = json!(1);
    head["p_multipliers"] = json!([1, 1]);
    // It names the loads of its settlement.
    options["groups"][0]
        .as_object_mut()
        .unwrap()
        .remove("block");
    // In "wind-x" the second plane does not work.
    let load = options["group_loads"][0]["loads"][1].take();
    options["group_loads"][0]["loads"] = json!([load]);
    let group = found(&options)["pile_groups"][0].take();
    let state = &group["loads"][0]["piles"][0];

    let mut pile = options["piles"][0].take();
    for key in ["neutral_plane", "broms", "unit_weight"] {
        pile.as_object_mut().unwrap().remove(key);
    }
    pile["loads"] = json!([{"id": "same", "axial": state["axial"],
        "lateral": state["shear"][0], "moment": state["moment"][0]}]);
    pile["settlement"] = json!({"capacity": "static"});
    pile["lateral"] = json!({});
    let alone = found(&json!({"soils": options["soils"], "piles": [pile]}))["piles"][0].take();
    let value = |v: &Value| v.as_f64().unwrap();
    let settlement = value(&alone["settlements"][0]["settlement"]);
    near(&state["settlement"], settlement, 2e-3);
    let bent = &alone["lateral"][0];
    near(
        &state["displacement"][0],
        value(&bent["displacement"]),
        1e-4,
    );
    let governing = &group["piles"][0]["moment"];
    assert_eq!(governing["from"], "wind-x");
    near(&governing["demand"], value(&bent["moment"]).abs(), 1e-4);
}

#[test]
fn errors_name_the_object_and_the_field() {
    let bad = |mut options: Value, path: &str, value: Value, code: &str, words: &str| {
        let at = path.rsplit_once('/').unwrap();
        let place = options.pointer_mut(at.0).unwrap();
        if value.is_null() {
            place.as_object_mut().unwrap().remove(at.1);
        } else if let Some(list) = place.as_array_mut() {
            list[at.1.parse::<usize>().unwrap()] = value;
        } else {
            place[at.1] = value;
        }
        let input = document(&options);
        let found = outcome(&input, Status::Invalid);
        assert!(found.get("piles").is_none());
        let report = validate(&input.to_string()).unwrap();
        assert_eq!(report[0].code, code, "{report:?}");
        for text in [report[0].cause.clone(), found.to_string()] {
            assert!(text.contains(words), "{text}\nhas no\n{words}");
        }
    };
    let (wrong, lost) = ("ENG-E-0010", "ENG-E-0003");
    for (path, value, code, words) in [
        (
            "/piles/0/soil",
            json!("sand"),
            lost,
            "pile P: soil sand is missing",
        ),
        (
            "/piles/0/length",
            json!(50),
            wrong,
            "pile P: the toe, at 50 m, is deeper",
        ),
        (
            "/piles/0/capacities/0/shaft/0",
            json!("beta"),
            lost,
            "pile P: capacity alpha: layer 1: it has no data for `beta`",
        ),
        (
            "/soils/0/layers/0/tension_ratio",
            Value::Null,
            lost,
            "capacity alpha: load pull pulls: give `tension_ratio`",
        ),
        (
            "/piles",
            json!([]),
            wrong,
            "it needs `piles`, `groups`, or both",
        ),
    ] {
        bad(plain(), path, value, code, words);
    }
    for (path, value, code, words) in [
        (
            "/groups/0/heads/0/axial",
            Value::Null,
            lost,
            "group G: head h: it needs `axial`",
        ),
        (
            "/groups/0/piles/3/head",
            json!("x"),
            lost,
            "head x is not in `heads`",
        ),
        (
            "/groups/0/heads/0/shape",
            Value::Null,
            lost,
            "head h needs its `shape`",
        ),
        ("/group_loads/0/group", json!("H"), lost, "names group H"),
        (
            "/groups/0/block/depth",
            json!(41),
            wrong,
            "block: `depth` must be below",
        ),
    ] {
        bad(group(), path, value, code, words);
    }
    let mut curves = fixture()["analyses"][0]["options"].take();
    curves["groups"][0]["heads"][0]
        .as_object_mut()
        .unwrap()
        .remove("p_multipliers");
    let words = "group tower: head bored: it needs `lateral`, or `p_multipliers`";
    bad(
        curves,
        "/groups/0/heads/0/pinned",
        json!(false),
        lost,
        words,
    );
}

/// In kN and m.
#[test]
fn units_of_the_facade() {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.allow_experimental();
    let found = s.run(fixture()["analyses"][0].take()).unwrap();
    let si = outcome(&fixture(), Status::Ok);
    let same = |actual: f64, size: f64, value: &Value| {
        near(&json!(actual * size), value.as_f64().unwrap(), 1e-12);
    };
    let (pile, plain) = (&found.piles[0], &si["piles"][0]);
    same(
        pile.capacities[0].compression,
        1e3,
        &plain["capacities"][0]["compression"],
    );
    let state = pile.settlements[0].state.as_ref().unwrap();
    same(
        state.settlement,
        1.0,
        &plain["settlements"][0]["settlement"],
    );
    same(state.toe_load, 1e3, &plain["settlements"][0]["toe_load"]);
    let bent = pile.lateral[0].state.as_ref().unwrap();
    same(bent.moment, 1e3, &plain["lateral"][0]["moment"]);
    same(
        bent.stations[3].ground,
        1e3,
        &plain["lateral"][0]["stations"][3]["ground"],
    );
    let drag = pile.neutral_planes[0].state.as_ref().unwrap();
    same(
        drag.drag_force,
        1e3,
        &plain["neutral_planes"][0]["drag_force"],
    );
    let (group, plain) = (&found.pile_groups[0], &si["pile_groups"][0]);
    let state = group.loads[1].state.as_ref().unwrap();
    same(
        state.piles[0].moment[0],
        1e3,
        &plain["loads"][1]["piles"][0]["moment"][0],
    );
    let tie = &group.ties[0];
    same(tie.force, 1e3, &plain["ties"][0]["force"]);
    let used = group.piles[0].compression.as_ref().unwrap();
    same(
        used.resisted.unwrap(),
        1e3,
        &plain["piles"][0]["compression"]["resisted"],
    );
}

/// Block of 20 MPa and bars of 420 MPa: a pile of 0.4 m with 4 bars of 300 mm², and a metre of
/// cap of 0.8 m with 2000 mm² at 0.72 m from the top.
fn materials() -> Value {
    let strength = json!({"crushing": 0.003});
    json!({
        "concretes": [{"id": "c", "service_modulus": 25e9,
            "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.85}}],
        "steels": [{"id": "s", "service_modulus": 200e9,
            "curve": {"kind": "elastic_plastic", "modulus": 200e9, "yield_stress": 420e6}}],
        "sections": [
            {"id": "pile", "concrete": "c", "shape": {"kind": "rectangle", "width": 0.4, "height": 0.4},
                "bars": [{"steel": "s", "area": 3e-4, "layout": {"kind": "points",
                    "points": [[-0.14, -0.14], [0.14, -0.14], [0.14, 0.14], [-0.14, 0.14]]}}],
                "strength": strength, "shear": {"plain": {"y": 50e3, "z": 50e3}}},
            {"id": "cap", "concrete": "c", "shape": {"kind": "rectangle", "width": 0.8, "height": 1},
                "bars": [{"steel": "s", "area": 5e-4, "layout": {"kind": "points",
                    "points": [[-0.36, -0.32], [-0.12, -0.32], [0.12, -0.32], [0.36, -0.32]]}}],
                "strength": strength, "service": {}, "shear": {"plain": {"z": 500e3}}}]
    })
}

#[test]
fn the_concrete_of_a_group_against_its_loads() {
    let mut options = group();
    options["concrete_design"] = materials();
    let g = &mut options["groups"][0];
    g["heads"][0]["tension"] = json!("same");
    let around = |what: &str, id: &str| {
        json!({what: id, "punching": {"corners": "square", "moment_shares": [0, 0],
            "perimeters": [{"distance": 0.35, "depth": 0.7, "strength": 1e6}]}})
    };
    g["concrete"] = json!({"strength": ["even", "wind", "over"], "service": ["even"],
        "cuts": [{"cut": "x", "section": "cap", "shear_distance": 0.3}],
        "punching": [around("column", "C"), around("pile", "1")],
        "ties": {"area": 0.002, "strength": 420e6, "anchorage": {"available": 0.3, "needed": 0.5}},
        "struts": {"strut_stress": 12e6, "pile_stress": 10e6, "column_stress": 15e6,
            "tie_height": 0.1}});
    // The section of a pile has nothing for service.
    let error = outcome(
        &document(&{
            let mut wrong = options.clone();
            wrong["groups"][0]["concrete"]["piles"] = json!([{"head": "h", "section": "pile"}]);
            wrong
        }),
        Status::Invalid,
    );
    let text = "group G: concrete: section of head h: section pile has nothing for `service`";
    assert!(error.to_string().contains(text), "{error}");

    options["groups"][0]["concrete"]["strength"] = json!(["even"]);
    let result = found(&options)["pile_groups"][0]["concrete"].take();
    let cut = &result["cuts"][0];
    let moment = 2.0 * 500e3 * 0.75 / 2.6;
    let bending = &cut["bending"][0];
    assert_eq!(bending["face"], "bottom");
    close(&bending["moment"], moment);
    let steel = 0.002 * 420e6;
    let resisted = steel * (0.72 - steel / 20e6 / 2.0);
    near(&bending["resisted"], resisted, 1e-6);
    near(&bending["utilization"], moment / resisted, 1e-6);
    close(&cut["shear"]["utilization"], 1000e3 / 2.6 / 500e3);
    assert!(cut["steel_stress"]["stress"].as_f64().unwrap() > moment / (0.002 * 0.72));

    let [column, pile] = [0, 1].map(|i| &result["punching"][i]);
    close(&column["length"], 4.8);
    close(&column["shear"], -2000e3);
    close(&column["utilization"], 2000e3 / (4.8 * 0.7) / 1e6);
    assert_eq!(pile["pile"], "1");
    close(&pile["shear"], 500e3);
    let tie = &result["ties"][0];
    close(&tie["demand"], 625e3);
    close(&tie["utilization"], 625e3 / 840e3);
    let anchorage = &result["anchorages"][0];
    close(&anchorage["resisted"], 0.6 * 840e3);
    close(&anchorage["utilization"], 625e3 / (0.6 * 840e3));

    // 500 kN in each pile, at (1, 0.8) under 0.8 m.
    let (pile, column) = (std::f64::consts::PI * 0.04, 0.25);
    let nodes = result["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 5);
    assert_eq!(
        (&nodes[0]["pile"], &nodes[4]["column"]),
        (&json!("1"), &json!("C"))
    );
    close(&nodes[0]["demand"], 500e3 / pile);
    close(&nodes[4]["demand"], 2000e3 / column);
    close(&nodes[4]["utilization"], 2000e3 / column / 15e6);
    let (out, long) = (math::sqrt(1.64), math::sqrt(1.64 + 0.64));
    let (sin, cos) = (0.8 / long, out / long);
    let below = 500e3 / sin / (pile * sin + 0.4 * 0.1 * cos);
    let above = 2000e3 / (column * sin * sin);
    let strut = &result["struts"][0];
    assert_eq!(strut["end"], if below > above { "pile" } else { "column" });
    close(&strut["demand"], below.max(above));
    close(&strut["utilization"], below.max(above) / 12e6);
    for (change, text) in [
        (json!({}), "it needs `strut_stress`"),
        (json!({"pile_stress": 0}), "strictly positive"),
        (
            json!({"pile_stress": 1e6, "tie_height": -1}),
            "`tie_height`",
        ),
    ] {
        let mut wrong = options.clone();
        wrong["groups"][0]["concrete"]["struts"] = change;
        let error = outcome(&document(&wrong), Status::Invalid).to_string();
        assert!(error.contains(text), "{error}");
    }

    let mut piles = |load: &str| {
        options["groups"][0]["concrete"] = json!({"strength": [load],
            "piles": [{"head": "h", "section": "pile"}]});
        found(&options)["pile_groups"][0]["concrete"]["piles"].take()
    };
    // V/4 ± M/4 leaves two piles pulling 75 kN, and the bars take them.
    let over = piles("over");
    for i in [0, 3] {
        close(&over[i]["strength"]["force"][0], 75e3);
        near(
            &over[i]["strength"]["utilization"],
            75e3 / (1.2e-3 * 420e6),
            1e-6,
        );
    }
    // 10 kN and 7.5 kN.
    close(&piles("wind")[0]["plain"]["utilization"], 17.5 / 50.0);
}

/// With the curves of a pile, the section is compared at the largest moment along it.
#[test]
fn the_concrete_is_compared_along_the_pile() {
    let mut options = fixture()["analyses"][0]["options"].take();
    options["concrete_design"] = materials();
    let head = options["groups"][0]["heads"][0]["id"].clone();
    options["groups"][0]["concrete"] = json!({"strength": ["wind-x"],
        "piles": [{"head": head, "section": "pile"}]});
    let input = document(&options);
    let result = outcome(&input, Status::Ok)["pile_groups"][0].take();
    let value = |v: &Value| v.as_f64().unwrap();
    let (mut deep, state) = (0, &result["loads"][1]);
    for (i, pile) in result["concrete"]["piles"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let worst = &pile["strength"];
        let [n, my, mz] = [0, 1, 2].map(|k| value(&worst["force"][k]));
        // Below the head, with the axial force of the head or without it.
        let axial = value(&state["piles"][i]["axial"]);
        assert!(
            n == 0.0 || (n + axial).abs() < 1e-6 * axial.abs(),
            "{n} {axial}"
        );
        let moment = math::hypot(my, mz);
        assert!(
            moment > 0.0 && moment <= value(&result["piles"][i]["moment"]["demand"]) * 1.000001
        );
        deep += usize::from(value(&worst["position"]) > 0.0);
    }
    assert!(deep > 0);
}

/// The critical load of `pile_bending` in `engine-geo`, here with the units and the slenderness.
#[test]
fn a_pile_out_of_the_ground_buckles() {
    let mut options = plain();
    let pile = &mut options["piles"][0];
    // EI = 60 MN·m², 5 m out and 12 m in a ground of 20 MN/m².
    pile["inertia"] = json!(60e6 / 30e9);
    pile["head_depth"] = json!(-5);
    pile["length"] = json!(17);
    pile["buckling"] = json!({"ground_displacement": 0.01, "loads": ["push", "pull"]});
    options["soils"][0]["layers"][0]["p_y"]["points"] = json!([[0, 0, 0], [0.1, 2e6, 2e6]]);
    let result = found(&options);
    let buckling = &result["piles"][0]["buckling"];
    let critical = 3131674.7357488577;
    near(&buckling["critical_load"], critical, 1e-5);
    let length = std::f64::consts::PI * math::sqrt(60e6 / critical);
    near(&buckling["effective_length"], length, 1e-5);
    let radius = math::sqrt(60e6 / 30e9 / 0.16);
    near(&buckling["slenderness"], length / radius, 1e-5);
    near(&buckling["loads"][0]["ratio"], 100e3 / critical, 1e-5);
    assert_eq!(buckling["loads"][1]["ratio"], 0.0);

    let analysis = json!({"method": "piles", "options": options.clone()});
    let mut s = Structure::space().with_units(UnitSystem::NewtonMillimeter);
    s.allow_experimental();
    let other = s.run(analysis).unwrap().piles[0].buckling.clone().unwrap();
    near(&json!(other.effective_length), 1e3 * length, 1e-5);

    options["piles"][0]["buckling"]["spring"] = json!(1e6);
    let error = outcome(&document(&options), Status::Invalid).to_string();
    assert!(
        error.contains("buckling") && error.contains("`spring`"),
        "{error}"
    );
}

/// Square pile of 0.4 m and 20 m in clay with su = 40 kPa: 64 kN/m and 57.6 kN at the toe.
fn adhering(loads: Value) -> Value {
    let mut options = plain();
    let layer = &mut options["soils"][0]["layers"][0];
    layer["undrained_strength"] = json!([40e3, 40e3]);
    layer["tension_ratio"] = json!(1);
    layer["alpha"]["adhesion"] = json!(1);
    layer["t_z"] = json!({"kind": "clay", "peak": 0.004, "residual": 1});
    options["piles"][0]["loads"] = loads;
    options
}

#[test]
fn ground_that_hangs_needs_its_friction() {
    let mut options = adhering(json!([{"id": "dead", "axial": 300e3}]));
    options["piles"][0]["settlement"] = json!({"capacity": "alpha", "ground": [[0, 0.4], [20, 0]]});
    let result = found(&options);
    let state = &result["piles"][0]["settlements"][0];
    // 300 + 64·z = 57.6 + 64·(20 − z) with all the friction at work, which the curves almost reach.
    let plane = (57.6 + 1280.0 - 300.0) / 128.0;
    near(&state["neutral_plane"], plane, 1e-3);
    let force = state["largest_force"].as_f64().unwrap();
    let most = 300e3 + 64e3 * plane;
    assert!(force < most && force > 0.99 * most, "{force} vs {most}");
    let layer = options["soils"][0]["layers"][0].as_object_mut().unwrap();
    layer.remove("tension_ratio");
    let error = outcome(&document(&options), Status::Invalid).to_string();
    assert!(error.contains("ENG-E-0003") && error.contains("give `tension_ratio` in every layer"));
    // Ground that stays does not hang.
    options["piles"][0]["settlement"]["ground"] = json!([[0, 0], [20, 0]]);
    found(&options);
}

/// Four piles that hold 1337.6 kN each, by their curves, against one of them alone.
#[test]
fn a_group_with_more_than_its_piles_hold_fails() {
    let most = 4.0 * 1337.6e3;
    let loads: Vec<Value> = [0.9, 0.99, 1.01, 1.7]
        .iter()
        .map(|part| json!({"id": format!("{part}"), "axial": part * most / 4.0}))
        .collect();
    let mut options = adhering(json!(loads));
    options["piles"][0]["settlement"] = json!({"capacity": "alpha"});
    options["piles"][0]["lateral"] = json!({"loads": ["0.9"]});
    options["piles"][0]["loads"][0]["lateral"] = json!(1e9);
    options["piles"][0]["neutral_plane"] = json!({"capacity": "alpha", "loads": ["1.7"]});
    let corners = [[1, 1], [-1, 1], [-1, -1], [1, -1]].iter().enumerate();
    let piles: Vec<Value> = corners
        .map(|(i, [x, y])| json!({"id": format!("{i}"), "head": "h", "at": [x, y, 0]}))
        .collect();
    options["groups"] = json!([{"id": "G", "columns": [{"id": "C", "at": [0, 0, 0]}],
        "heads": [{"id": "h", "pile": "P", "axial_factor": 1, "capacity": "alpha",
            "tension": "same", "lateral": [{"displacement": 1e7}]}],
        "piles": piles,
        "block": {"soil": "clay", "size": [2.4, 2.4], "depth": 20,
            "capacity": {"strength": 40e3, "efficiency": 1}}}]);
    let push = |part: f64, moment: f64| {
        json!({"id": format!("{part} {moment}"),
            "forces": [{"force": [0, 0, -part * most], "moment": [0, moment, 0]}]})
    };
    options["group_loads"] = json!([{"group": "G", "loads": [push(0.9, 0.0), push(0.99, 0.0),
        push(1.01, 0.0), push(1.7, 300e3), push(-0.99, 0.0), push(0.5, 2800e3)]}]);
    let input = document(&options);
    let text = run(&input.to_string(), &CancelToken::new(), |_| {}).document;
    let result: Value = serde_json::from_str(&text).unwrap();
    let alone = &result["piles"][0]["settlements"];
    let group = &result["pile_groups"][0];
    for i in 0..2 {
        let settlement = alone[i]["settlement"].as_f64().unwrap();
        near(&group["loads"][i]["displacement"][2], -settlement, 1e-3);
    }
    for i in 2..6 {
        let reason = group["loads"][i]["failure"].as_str().unwrap_or_default();
        assert!(
            reason.contains("the piles move without end"),
            "{i}: {reason}"
        );
    }
    // The block has every load, also those that the piles do not hold.
    assert_eq!(group["block"]["in_compression"]["from"], "1.7 300000");
    near(&group["block"]["in_compression"]["utilization"], 1.7, 1e-9);

    let spanish = localize_document(&text, Lang::Es).unwrap();
    for words in ["the ground", "the permanent load", "the pile"] {
        assert!(text.contains(words) && !spanish.contains(words), "{words}");
    }
    assert!(spanish.contains("los pilotes se mueven sin fin"));
}
