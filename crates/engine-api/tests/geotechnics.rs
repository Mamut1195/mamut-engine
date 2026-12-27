//! `slopes`, `liquefaction`, `sheetWalls`, and `siteResponse` against accounts by hand; see
//! `provenance/ENG-GEO-018.md`.
use engine_api::{run, validate, CancelToken, Results, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};
use std::f64::consts::PI;

const PHI: f64 = std::f64::consts::FRAC_PI_6;
const FIXTURES: [&str; 4] = [
    include_str!("../fixtures/input/valid/slopes.json"),
    include_str!("../fixtures/input/valid/liquefaction.json"),
    include_str!("../fixtures/input/valid/sheet-walls.json"),
    include_str!("../fixtures/input/valid/site-response.json"),
];

fn document(method: &str, options: &Value) -> Value {
    let mut input: Value = serde_json::from_str(FIXTURES[0]).unwrap();
    input["analyses"] = json!([{"method": method, "options": options}]);
    input
}

fn solve(method: &str, options: &Value, status: Status) -> Value {
    let input = document(method, options).to_string();
    let outcome = run(&input, &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, status, "{}", outcome.document);
    serde_json::from_str(&outcome.document).unwrap()
}

/// `run` and `validate` reject it with the same code and words.
fn rejected(method: &str, options: &Value, code: &str, words: &str) {
    let found = solve(method, options, Status::Invalid);
    let report = validate(&document(method, options).to_string()).unwrap();
    assert_eq!(report[0].code, code, "{report:?}");
    for text in [report[0].cause.clone(), found["diagnostics"].to_string()] {
        assert!(text.contains(words), "{text}\nhas no\n{words}");
    }
}

/// A copy with another value at a path.
fn with(options: &Value, path: &str, value: Value) -> Value {
    let mut changed = options.clone();
    match changed.pointer_mut(path) {
        Some(place) => *place = value,
        None => {
            let (parent, key) = path.rsplit_once('/').unwrap();
            changed.pointer_mut(parent).unwrap()[key] = value;
        }
    }
    changed
}

fn without(options: &Value, parent: &str, key: &str) -> Value {
    let mut changed = options.clone();
    let place = changed.pointer_mut(parent).unwrap();
    assert!(place.as_object_mut().unwrap().remove(key).is_some());
    changed
}

fn near(actual: &Value, expected: f64, tolerance: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs(),
        "{actual} is not {expected}"
    );
}

/// Results of the example of a method in SI and in other units.
fn both(fixture: usize, units: UnitSystem) -> [Results; 2] {
    let mut input: Value = serde_json::from_str(FIXTURES[fixture]).unwrap();
    let analysis = input["analyses"][0].take();
    [UnitSystem::Si, units].map(|units| {
        let mut s = Structure::space().with_units(units);
        s.allow_experimental();
        s.run(analysis.clone()).unwrap()
    })
}

fn same(own: f64, size: f64, si: f64) {
    near(&json!(own * size), si, 1e-12);
}

/// Cut 5 m high at 1:2 in clay of 30 kPa and 18 kN/m³, with a circle through its toe.
fn clay() -> Value {
    json!({
        "soils": [{"id": "clay", "unit_weight": 18e3, "undrained_strength": 30e3}],
        "slopes": [{"id": "cut", "regions": [{"soil": "clay", "outline":
                [[-20, -10], [40, -10], [40, 5], [10, 5], [0, 0], [-20, 0]]}],
            "states": [{"id": "still"}], "methods": ["fellenius", "bishop", "spencer"],
            "surfaces": [{"id": "toe", "center": [3, 12], "radius": math::sqrt(153.0)}],
            "slices": 400, "critical_acceleration": true}]
    })
}

#[test]
fn circle_in_clay_and_its_critical_acceleration() {
    let radius = math::sqrt(153.0);
    let end = 3.0 + math::sqrt(153.0 - 49.0);
    // Moments about the center of the weight, and of the same weight pushed sideways.
    let (mut weight, mut push) = (0.0, 0.0);
    let step = end / 200_000.0;
    for i in 0..200_000 {
        let x = (f64::from(i) + 0.5) * step;
        let base = 12.0 - math::sqrt(153.0 - (x - 3.0) * (x - 3.0));
        let top = (0.5 * x).min(5.0);
        let own = 18e3 * (top - base) * step;
        weight += own * (x - 3.0);
        push += own * (12.0 - 0.5 * (top + base));
    }
    let angle = math::atan2(3.0, 12.0) + math::atan2(end - 3.0, 7.0);
    let resisted = 30e3 * radius * radius * angle;
    // A base in tension at the upper end, where the clay hangs.
    let found = solve("slopes", &clay(), Status::Warning);
    assert_eq!(found["diagnostics"][0]["code"], "API-W-GROUND-SOLUTION");
    let slope = &found["slopes"][0];
    let solutions = slope["solutions"].as_array().unwrap();
    assert_eq!(solutions.len(), 3);
    for (s, method) in solutions.iter().zip(["fellenius", "bishop", "spencer"]) {
        assert_eq!(
            (&s["method"], &s["surface"]),
            (&json!(method), &json!("toe"))
        );
        near(&s["factor"], resisted / weight, 1e-4);
        near(&s["critical_coefficient"], (resisted - weight) / push, 1e-4);
        near(&s["ends"][0][0], end, 1e-9);
    }
    assert_eq!(slope["lowest"][2]["factor"], solutions[2]["factor"]);
    assert_eq!(solutions[1]["doubts"][0]["kind"], "base_tension");
}

/// A level nail through that circle, 10 m under its center: 1 kN/m along it and 2 kN at its head.
#[test]
fn a_nail_holds_by_its_head() {
    let mut options = clay();
    options["slopes"][0]["critical_acceleration"] = json!(false);
    let bare = solve("slopes", &options, Status::Warning);
    options["slopes"][0]["anchor_forces"] = json!(true);
    rejected("slopes", &options, "ENG-E-0010", "needs `anchors`");
    options["slopes"][0]["anchors"] = json!([{"id": "n", "head": [4, 2], "end": [30, 2],
        "force": 20e3, "action": "active", "bond": {"length": 26, "resistance": 1e3},
        "head_strength": 2e3}]);
    let found = solve("slopes", &options, Status::Warning);
    let front = 3.0 + math::sqrt(53.0) - 4.0;
    let force = 2e3 + 1e3 * front;
    let [bare, found] = [&bare, &found].map(|f| &f["slopes"][0]["solutions"][1]);
    let pull = &found["anchors"][0];
    assert_eq!(
        (&pull["anchor"], &pull["limit"]),
        (&json!("n"), &json!("head"))
    );
    near(&pull["force"], force, 1e-12);
    near(&pull["beyond"], 26.0 - front, 1e-12);
    // The factor is that of the clay over what the weight pushes, less the pull by its arm.
    let end = 3.0 + math::sqrt(104.0);
    let resisted = 30e3 * 153.0 * (math::atan2(3.0, 12.0) + math::atan2(end - 3.0, 7.0));
    let pushed = resisted / bare["factor"].as_f64().unwrap();
    near(&found["factor"], resisted / (pushed - force * 10.0), 1e-9);
}

#[test]
fn search_and_refinement_go_with_the_surfaces_given() {
    let mut options = clay();
    options["slopes"][0]["critical_acceleration"] = json!(false);
    options["slopes"][0]["slices"] = json!(30);
    options["slopes"][0]["search"] = json!({"toe": [-4, 4], "crest": [9, 18], "divisions": 6,
        "refine_vertices": 6});
    let found = solve("slopes", &options, Status::Warning);
    let slope = &found["slopes"][0];
    let kinds = slope["solutions"].as_array().unwrap().iter();
    let kinds: Vec<_> = kinds.map(|s| s["kind"].as_str().unwrap()).collect();
    let expected = [
        "given", "given", "given", "critical", "critical", "critical", "refined",
    ];
    assert_eq!(kinds, expected);
    let factor = |i: usize| slope["solutions"][i]["factor"].as_f64().unwrap();
    assert!(factor(4) < factor(1) && factor(6) <= factor(5) * 1.01);
    assert_eq!(slope["lowest"][1]["kind"], "critical");
    assert_eq!(slope["solutions"][6]["points"].as_array().unwrap().len(), 6);
}

#[test]
fn long_slope_and_its_displacement() {
    let beta: f64 = 0.3;
    let mut options = json!({
        "infinite_slopes": [{"id": "sand", "inclination": beta, "depth": 2, "unit_weight": 18e3,
            "friction_angle": PHI}],
        "records": [{"id": "push", "step": 0.5, "accelerations": [4.0, 4.0]}], "gravity": 10.0});
    let critical = math::tan(PHI - beta);
    // Pushed for half a second, and then stopped by its friction.
    let rest = 10.0 * critical;
    let moved = (4.0 - rest) * 0.125 * 4.0 / rest;
    for (sign, reversed) in [(1.0, false), (-1.0, true)] {
        options["records"][0]["accelerations"] = json!([4.0 * sign, 4.0 * sign]);
        let found = solve("slopes", &options, Status::Ok)["infinite_slopes"][0].take();
        near(&found["factor"], math::tan(PHI) / math::tan(beta), 1e-12);
        near(&found["critical_coefficient"], critical, 1e-12);
        near(&found["displacements"][0]["displacement"], moved, 1e-9);
        assert_eq!(found["displacements"][0]["reversed"], reversed);
    }
}

#[test]
fn errors_of_slopes_name_their_object() {
    let clay = clay();
    let reject = |options: &Value, code: &str, words: &str| {
        rejected("slopes", options, code, words);
    };
    let wet = json!({"line": [[-20, 0], [40, 3]], "unit_weight": 9810});
    reject(
        &with(&clay, "/slopes/0/states/0/water", wet),
        "ENG-E-0003",
        "slope cut: soil clay: `saturated_unit_weight` is missing, and state still has water",
    );
    reject(
        &with(
            &clay,
            "/slopes/0/surfaces/0",
            json!({"id": "p", "points": [[0, 0], [5, -1], [14, 5]]}),
        ),
        "ENG-E-0003",
        "surface p: `points` need `axis`",
    );
    reject(
        &with(&clay, "/slopes/0/surfaces/0/center", json!([3, 40])),
        "ENG-E-0010",
        "state still: surface toe",
    );
    reject(
        &with(
            &clay,
            "/slopes/0/search",
            json!({"toe": [-4, 9], "crest": [8, 18]}),
        ),
        "ENG-E-0010",
        "search: Slope: the ranges of the toe and of the crest overlap",
    );
    reject(
        &with(&clay, "/slopes/0/methods", json!(["bishop", "sarma"])),
        "ENG-E-0010",
        "method sarma is not",
    );
    let records = json!([{"id": "r", "step": 0.1, "accelerations": [1, 1]}]);
    reject(&with(&clay, "/records", records), "ENG-E-0003", "`gravity`");
}

/// Two metres of loose sand under water, with one SPT.
fn sand() -> Value {
    json!({"earthquakes": [{"id": "M7", "acceleration": 0.2, "magnitude": 7}],
        "profiles": [{"id": "P", "correlations": ["youd_spt"], "overburden_exponent": 0.8,
            "ground": {"water_depth": 1, "water_unit_weight": 10e3, "layers": [
                {"thickness": 1, "unit_weight": 17e3},
                {"thickness": 9, "unit_weight": 18e3, "saturated_unit_weight": 20e3}]},
            "layers": [{"id": "dry", "top": 0, "bottom": 1},
                {"id": "loose", "top": 4, "bottom": 6, "blows": 8}]}]})
}

#[test]
fn sand_by_youd_worked_by_hand() {
    let found = solve("liquefaction", &sand(), Status::Ok)["liquefaction"][0].take();
    let result = &found["results"][0];
    assert_eq!(result["layers"][0]["state"], "above_water");
    let layer = &result["layers"][1];
    let (total, effective) = (17e3 + 4.0 * 20e3, 17e3 + 4.0 * 10e3);
    near(&layer["total_stress"], total, 1e-12);
    near(&layer["effective_stress"], effective, 1e-12);
    let stress = 0.65 * 0.2 * total / effective * (1.0 - 0.00765 * 5.0);
    let n = 8.0 * math::sqrt(100e3 / effective);
    let curve = 1.0 / (34.0 - n) + n / 135.0 + 50.0 / math::powf(10.0 * n + 45.0, 2.0) - 0.005;
    let resistance = curve * math::powf(10.0, 2.24) / math::powf(7.0, 2.56);
    let factor = resistance / stress;
    near(&layer["stress_ratio"], stress, 1e-12);
    near(&layer["clean_sand"], n, 1e-12);
    near(&layer["factor"], factor, 1e-12);
    // (1 − F)·∫(10 − z/2)dz from 4 to 6 m.
    near(&result["potential_index"], (1.0 - factor) * 15.0, 1e-12);
    let strain = layer["volume_strain"].as_f64().unwrap();
    assert!(strain > 0.01 && strain < 0.06);
    near(&result["settlement"], 2.0 * strain, 1e-12);
    assert_eq!(found["lowest"][0]["layer"], "loose");
}

#[test]
fn soils_that_do_not_liquefy_have_a_text_and_no_factor() {
    let found = solve(
        "liquefaction",
        &serde_json::from_str::<Value>(FIXTURES[1]).unwrap()["analyses"][0]["options"],
        Status::Ok,
    );
    let states = |profile: usize| {
        let layers = &found["liquefaction"][profile]["results"][0]["layers"];
        let layers = layers.as_array().unwrap().iter();
        layers
            .map(|l| {
                assert_eq!(l["state"] == "sand", l.get("factor").is_some());
                l["state"].as_str().unwrap()
            })
            .collect::<Vec<_>>()
    };
    let borehole = ["above_water", "sand", "excluded", "sand", "too_dense"];
    assert_eq!(states(0), borehole);
    assert_eq!(states(1), ["sand", "sand", "clay"]);
}

#[test]
fn errors_of_liquefaction_name_their_object() {
    let sand = sand();
    let reject = |options: &Value, code: &str, words: &str| {
        rejected("liquefaction", options, code, words);
    };
    reject(
        &with(
            &sand,
            "/profiles/0/correlations",
            json!(["youd_spt", "youd_cpt"]),
        ),
        "ENG-E-0003",
        "profile P: layer loose, earthquake M7: youd_cpt needs `tip`",
    );
    reject(
        &without(
            &sand,
            "/profiles/0/ground/layers/1",
            "saturated_unit_weight",
        ),
        "ENG-E-0003",
        "ground: layer 2: it is under water",
    );
    reject(
        &without(&sand, "/profiles/0", "ground"),
        "ENG-E-0003",
        "layer dry: it needs `total_stress` and `effective_stress`, or the `ground`",
    );
    reject(
        &with(&sand, "/profiles/0/layers/1/top", json!(0.5)),
        "ENG-E-0010",
        "layer loose: `top` must be below the layer above",
    );
    reject(
        &with(&sand, "/profiles/0/layers/1/fines", json!(12)),
        "ENG-E-0010",
        "fraction from 0 to 1",
    );
}

/// Dry sand with Ka = 1/3 and Kp = 3 at both sides.
fn wall() -> Value {
    json!({"walls": [{"id": "W",
        "layers": [{"thickness": 30, "unit_weight": 18e3, "friction_angle": PHI}],
        "methods": ["cantilever_blum", "free_earth"],
        "states": [
            {"id": "low", "conditions": {"excavation": 3}, "passive_factor": 1, "support_depth": 1},
            {"id": "high", "conditions": {"excavation": 5}, "passive_factor": 0.5, "support_depth": 1}],
        "stations": 4}]})
}

#[test]
fn walls_in_sand_by_hand() {
    let found = solve("sheetWalls", &wall(), Status::Ok)["sheet_walls"][0].take();
    // Blum: Ka·(H + t)³ = f·Kp·t³, and the largest moment where Ka·(H + x)² = f·Kp·x².
    for (i, (height, passive)) in [(3.0, 3.0), (5.0, 1.5)].into_iter().enumerate() {
        let blum = &found["equilibrium"][2 * i];
        let ratio: f64 = 3.0 * passive;
        near(
            &blum["embedment"],
            height / (math::powf(ratio, 1.0 / 3.0) - 1.0),
            1e-9,
        );
        let x = height / (math::sqrt(ratio) - 1.0);
        let cube = |v: f64| v * v * v;
        let moment = 18e3 / 6.0 * (cube(height + x) / 3.0 - passive * cube(x));
        near(&blum["largest_moment"]["depth"], height + x, 1e-9);
        near(&blum["largest_moment"]["moment"], moment, 1e-9);
        // Moments about the support, one metre deep, and then the forces.
        let free = &found["equilibrium"][2 * i + 1];
        let t = free["embedment"].as_f64().unwrap();
        let toe = height + t;
        let push = 18e3 / 2.0 * toe * toe / 3.0;
        let held = 18e3 / 2.0 * passive * t * t;
        near(
            &json!(push * (toe / 1.5 - 1.0)),
            held * (height + t / 1.5 - 1.0),
            1e-9,
        );
        near(&free["support_force"], push - held, 1e-9);
        let stations = free["stations"].as_array().unwrap();
        assert_eq!(stations.len(), 5);
        near(&stations[4]["depth"], toe, 1e-12);
        assert!(stations[4]["moment"].as_f64().unwrap().abs() < 1e-6 * push);
    }
    let governing = &found["governing"];
    assert_eq!(governing[0]["embedment_state"], "high");
    assert_eq!(
        governing[1]["support_force"],
        found["equilibrium"][3]["support_force"]
    );
}

#[test]
fn walls_by_stages_keep_their_supports_apart() {
    let mut options =
        serde_json::from_str::<Value>(FIXTURES[2]).unwrap()["analyses"][0]["options"].take();
    let found = solve("sheetWalls", &options, Status::Ok);
    let wall = &found["sheet_walls"][0];
    let stages = wall["stages"].as_array().unwrap();
    // A new support only has its preload.
    assert_eq!(
        stages[0]["supports"],
        json!([{"support": "top", "force": 50e3}])
    );
    let names = |i: usize| {
        let supports = stages[i]["supports"].as_array().unwrap().iter();
        supports
            .map(|s| s["support"].as_str().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (names(2), names(3)),
        (vec!["top", "low"], vec!["top", "slab"])
    );
    let peaks = &wall["peaks"];
    let moments = stages.iter().flat_map(|s| s["points"].as_array().unwrap());
    let most = moments.fold(0.0_f64, |m, p| m.max(p["moment"].as_f64().unwrap().abs()));
    near(&json!(peaks["moment"].as_f64().unwrap().abs()), most, 1e-12);
    let top = &peaks["supports"][0];
    near(
        &top["utilization"],
        top["force"].as_f64().unwrap() / 300e3,
        1e-12,
    );
    assert!(peaks["supports"][1].get("utilization").is_none());
    // Too short: the same request still gives the methods of limit equilibrium.
    options["walls"][0]["staged"]["length"] = json!(7.7);
    options["walls"][0]["staged"]["stages"][2]["remove"] = json!(["top", "low"]);
    options["walls"][0]["staged"]["stages"][3]["remove"] = json!([]);
    let found = solve("sheetWalls", &options, Status::Warning);
    let wall = &found["sheet_walls"][0];
    assert!(wall["reason"]
        .as_str()
        .unwrap()
        .contains("cannot hold the wall"));
    assert!(wall.get("stages").is_none() && wall["equilibrium"][0].get("toe").is_some());
}

#[test]
fn bottoms_piping_and_anchors_by_hand() {
    let found = solve(
        "sheetWalls",
        &json!({
            "bottoms": [{"id": "B", "excavation": 6, "width": 8, "length": 20, "unit_weight": 18e3,
                "surcharge": 10e3, "strength": 40e3, "side_strength": 25e3, "firm_depth": 4}],
            "piping": [{"id": "P", "head": 4, "embedment": 5, "saturated_unit_weight": 20e3,
                "water_unit_weight": 10e3}],
            "anchors": [{"id": "A", "depth": 1, "wedge_depth": 9, "friction_angle": PHI}]}),
        Status::Ok,
    );
    let bottom = &found["excavation_bottoms"][0];
    near(&bottom["bearing_factor"], 5.0 * 1.15 * 1.08, 1e-12);
    near(
        &bottom["bjerrum_eide"],
        5.0 * 1.15 * 1.08 * 40.0 / 118.0,
        1e-12,
    );
    near(
        &bottom["terzaghi"],
        5.7 * 40.0 * 4.0 / (118.0 * 4.0 - 25.0 * 6.0),
        1e-12,
    );
    near(
        &found["excavation_piping"][0]["exit_factor"],
        PI * 1.25,
        1e-12,
    );
    near(
        &found["anchor_lengths"][0]["free_length"],
        8.0 / math::sqrt(3.0),
        1e-12,
    );
}

/// Clay with su = 20 + 2·z kPa, 18 kN/m³, 10 kPa on it, excavated 6 m, and a support 1 m deep.
#[test]
fn walls_in_clay_that_gains_strength_by_hand() {
    let input: Value = serde_json::from_str(include_str!(
        "../fixtures/input/valid/sheet-walls-clay.json"
    ))
    .unwrap();
    let options = &input["analyses"][0]["options"];
    let found = solve("sheetWalls", options, Status::Ok)["sheet_walls"][0].take();
    // It pushes 18·z + 10 − 2·su = 14·(z − z0) kPa from z0 = 30/14 m to the bottom.
    let z0: f64 = 30.0 / 14.0;
    let push = 14e3 / 2.0 * (6.0 - z0) * (6.0 - z0);
    // And under it holds 4·su − 118 = 10 + 8·t kPa.
    let free = &found["equilibrium"][0];
    let t = free["embedment"].as_f64().unwrap();
    let held = 1e3 * (50.0 * t + 25.0 * t * t + 8.0 / 3.0 * t * t * t);
    near(&json!(push * (4.0 + z0 / 3.0 - 1.0)), held, 1e-9);
    near(
        &free["support_force"],
        push - 1e3 * (10.0 * t + 4.0 * t * t),
        1e-9,
    );
    let last = free["pressure"].as_array().unwrap().last().unwrap();
    near(&last["at_bottom"], -1e3 * (10.0 + 8.0 * t), 1e-9);
    assert_eq!(found["stages"].as_array().unwrap().len(), 2);

    let layer = "/walls/0/layers/0/";
    let set = |name: &str, value: Value| with(options, &format!("{layer}{name}"), value);
    let reject = |options: Value, words: &str| {
        rejected("sheetWalls", &options, "ENG-E-0010", words);
    };
    reject(set("strength_gradient", json!(-700)), "layer 1: with this");
    reject(set("active", json!({"coefficient": 1})), "divide the layer");
    let mut drained = set("friction_angle", json!(0.5));
    drained = without(&drained, "/walls/0/layers/0", "undrained_strength");
    reject(drained, "`strength_gradient` is for `undrained_strength`");
}

#[test]
fn errors_of_walls_name_their_object() {
    let wall = wall();
    let reject = |options: &Value, code: &str, words: &str| {
        rejected("sheetWalls", options, code, words);
    };
    reject(
        &without(&wall, "/walls/0/states/1", "support_depth"),
        "ENG-E-0003",
        "wall W: state high: free_earth needs `support_depth`",
    );
    reject(
        &with(&wall, "/walls/0/states/0/conditions/water_behind", json!(1)),
        "ENG-E-0003",
        "`water_unit_weight` is missing",
    );
    let staged = json!({"length": 8, "stiffness": 1e7, "mesh": 0.5, "stages": [
        {"id": "dig", "conditions": {"excavation": 3}, "remove": ["strut"]}]});
    let staged = with(&wall, "/walls/0/staged", staged);
    reject(
        &staged,
        "ENG-E-0003",
        "staged: layer 1: `staged` needs its `at_rest`",
    );
    let staged = with(&staged, "/walls/0/layers/0/at_rest", json!(0.5));
    let staged = with(&staged, "/walls/0/layers/0/subgrade", json!(2e7));
    reject(
        &staged,
        "ENG-E-0003",
        "stage dig: no previous stage places support strut",
    );
    // Not an error of the data: this wall never balances in the ground given.
    let mut weak = with(&wall, "/walls/0/layers/0/thickness", json!(6));
    weak["walls"][0]["methods"] = json!(["cantilever_blum", "free_earth"]);
    let found = solve("sheetWalls", &weak, Status::Warning)["sheet_walls"][0].take();
    assert!(found["equilibrium"][2]["reason"]
        .as_str()
        .unwrap()
        .contains("does not balance"));
    assert_eq!(found["governing"][0]["embedment_state"], "low");
}

/// 20 m of soil at 200 m/s without damping, over elastic rock.
fn site() -> Value {
    json!({"columns": [{"id": "C",
            "layers": [{"id": "soil", "thickness": 20, "density": 1900, "velocity": 200, "damping": 0}],
            "rock": {"kind": "elastic", "density": 2400, "velocity": 1200}}],
        "records": [
            {"id": "own", "step": 0.02, "accelerations": [0, 1, -0.5, 0.8, 0, 0], "place": "outcrop", "strain_ratio": 0.65},
            {"id": "double", "step": 0.02, "accelerations": [0, 1, -0.5, 0.8, 0, 0], "place": "outcrop", "strain_ratio": 0.65, "factor": 2}],
        "frequencies": [1.0, 2.5, 4.0], "histories": true})
}

#[test]
fn column_against_its_exact_transfer() {
    let found = solve("siteResponse", &site(), Status::Ok)["site_response"][0].take();
    let [own, double] = [&found["records"][0], &found["records"][1]];
    let impedance = 1900.0 * 200.0 / (2400.0 * 1200.0);
    for (i, frequency) in [1.0, 2.5, 4.0].into_iter().enumerate() {
        let (sin, cos) = math::sin_cos(2.0 * PI * frequency * 20.0 / 200.0);
        let size = 1.0 / math::hypot(cos, impedance * sin);
        near(&own["amplification"][i], size, 1e-9);
    }
    let peak = own["surface_acceleration"].as_f64().unwrap();
    near(&double["surface_acceleration"], 2.0 * peak, 1e-9);
    assert_eq!(
        own["layers"][0]["acceleration"],
        own["surface_acceleration"]
    );
    assert_eq!(own["accelerations"].as_array().unwrap().len(), 6);
    assert_eq!(found["largest"]["record"], "double");
}

#[test]
fn errors_of_site_response_and_a_soil_that_does_not_settle() {
    let site = site();
    let reject = |options: &Value, code: &str, words: &str| {
        rejected("siteResponse", options, code, words);
    };
    let curved = without(&site, "/columns/0/layers/0", "damping");
    reject(
        &curved,
        "ENG-E-0010",
        "column C: layer soil: it needs `curve` or `damping`",
    );
    let curved = with(&curved, "/columns/0/layers/0/curve", json!("sand"));
    reject(&curved, "ENG-E-0003", "layer soil: curve sand is missing");
    reject(
        &without(&site, "/columns/0/rock", "velocity"),
        "ENG-E-0003",
        "an elastic `rock` needs `velocity`",
    );
    let curve = json!([{"id": "sand", "points": [[1e-7, 1, 0.01], [1e-4, 0.3, 0.2]]}]);
    let curved = with(&curved, "/curves", curve);
    let found = solve(
        "siteResponse",
        &with(&curved, "/max_iterations", json!(1)),
        Status::Warning,
    );
    let record = &found["site_response"][0]["records"][0];
    assert!(record["reason"].as_str().unwrap().contains("do not settle"));
    let found = solve("siteResponse", &curved, Status::Ok);
    let layer = &found["site_response"][0]["records"][0]["layers"][0];
    assert!(layer["modulus"].as_f64().unwrap() < 0.99 * 1900.0 * 200.0 * 200.0);
}

#[test]
fn these_methods_need_an_empty_model() {
    for (method, options) in [
        ("slopes", clay()),
        ("liquefaction", sand()),
        ("sheetWalls", wall()),
        ("siteResponse", site()),
    ] {
        let mut input = document(method, &options);
        input["cases"] = json!([{"name": "G", "loads": []}]);
        let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
        assert_eq!(outcome.status, Status::Invalid);
        assert!(
            outcome.document.contains("empty structural model"),
            "{}",
            outcome.document
        );
    }
}

#[test]
fn units_of_slopes_and_liquefaction() {
    let [si, own] = both(0, UnitSystem::NewtonMillimeter);
    let (a, b) = (&own.slopes[1], &si.slopes[1]);
    let critical = |s: &engine_api::Slope| {
        let found = s.solutions.iter().find(|s| s.kind == "critical");
        found.unwrap().clone()
    };
    let (x, y) = (critical(a), critical(b));
    same(x.radius.unwrap(), 1e-3, y.radius.unwrap());
    same(x.depth.unwrap(), 1e-3, y.depth.unwrap());
    assert_eq!(x.factor, y.factor);
    let moved = |r: &Results| r.infinite_slopes[0].displacements[0].displacement;
    same(moved(&own), 1e-3, moved(&si));

    let [si, own] = both(1, UnitSystem::KilonewtonMeter);
    let (a, b) = (
        &own.liquefaction[0].results[0],
        &si.liquefaction[0].results[0],
    );
    same(
        a.layers[1].effective_stress.unwrap(),
        1e3,
        b.layers[1].effective_stress.unwrap(),
    );
    assert_eq!(
        (a.settlement, a.layers[1].normalized),
        (b.settlement, b.layers[1].normalized)
    );
}

#[test]
fn units_of_walls_and_site_response() {
    let [si, own] = both(2, UnitSystem::KilonewtonMeter);
    let (a, b) = (&own.sheet_walls[0], &si.sheet_walls[0]);
    let (x, y) = (&a.equilibrium[0], &b.equilibrium[0]);
    assert_eq!(x.toe, y.toe);
    same(x.support_force.unwrap(), 1e3, y.support_force.unwrap());
    let moment = |e: &engine_api::SheetWallEquilibrium| e.largest_moment.as_ref().unwrap().moment;
    same(moment(x), 1e3, moment(y));
    same(x.pressure[1].at_bottom, 1e3, y.pressure[1].at_bottom);
    same(a.governing[0].shear, 1e3, b.governing[0].shear);
    let (p, q) = (a.peaks.as_ref().unwrap(), b.peaks.as_ref().unwrap());
    same(p.moment, 1e3, q.moment);
    same(p.supports[0].force, 1e3, q.supports[0].force);
    same(a.stages[1].soil[9].behind, 1e3, b.stages[1].soil[9].behind);

    let [si, own] = both(3, UnitSystem::NewtonMillimeter);
    let (a, b) = (
        &own.site_response[0].records[0],
        &si.site_response[0].records[0],
    );
    same(
        a.surface_acceleration.unwrap(),
        1e-3,
        b.surface_acceleration.unwrap(),
    );
    same(a.accelerations[70], 1e-3, b.accelerations[70]);
    same(a.layers[0].stress, 1e6, b.layers[0].stress);
}

/// The pool of appendix G of EM 1110-2-1902 falls from 103 to 24 ft: 2.20, 1.52, and 1.44. The
/// input does not care about its units, here ft and lb.
#[test]
fn a_dam_in_its_states() {
    let pool = |level: f64| {
        json!({"line": [[-200, level], [500, level]],
        "unit_weight": 62.4})
    };
    let soil = json!({"id": "fill", "unit_weight": 135, "saturated_unit_weight": 135,
        "friction_angle": PHI,
        "consolidated_undrained": {"cohesion": 1200, "friction_angle": 16.0_f64.to_radians()}});
    let clay = json!({"id": "new", "unit_weight": 135, "saturated_unit_weight": 135,
        "undrained_strength": 3000});
    let options = json!({"soils": [soil, clay], "slopes": [{"id": "dam", "methods": ["bishop"],
        "regions": [{"soil": "fill", "outline": [[-200, -20], [500, -20], [500, 110], [312, 110],
            [222, 74], [0, 0], [-200, 0]]}],
        "states": [
            {"id": "built", "replacements": [{"soil": "fill", "by": "new"}]},
            {"id": "steady", "water": pool(103.0), "required_factor": 1.5},
            {"id": "fallen", "water": pool(24.0), "consolidated_in": "steady",
                "required_factor": 1.3}],
        "surfaces": [{"id": "circle", "center": [169.5, 210], "radius": 210}],
        "slices": 60, "forces": true}]});
    // Only the clay without water is pulled at its upper end.
    let found = solve("slopes", &options, Status::Warning);
    let slope = &found["slopes"][0];
    let [built, steady, fallen] = [0, 1, 2].map(|i| &slope["solutions"][i]);
    assert_eq!([steady.get("doubts"), fallen.get("doubts")], [None, None]);
    near(&steady["factor"], 2.20, 5e-3);
    near(&fallen["stages"]["before"], 2.20, 5e-3);
    near(&fallen["stages"]["undrained"], 1.52, 7e-3);
    near(&fallen["factor"], 1.44, 7e-3);
    assert_eq!(steady.get("stages"), None);
    let slices = fallen["slices"].as_array().unwrap();
    assert_eq!(slices[0].get("undrained"), None);
    let middle = &slices[slices.len() / 2];
    assert_eq!(
        (&middle["undrained"], &middle["pore"]),
        (&json!(true), &json!(0.0))
    );

    let states = slope["states"].as_array().unwrap();
    assert_eq!(states.len(), 2);
    assert_eq!(states[1]["state"], "fallen");
    near(
        &states[1]["utilization"],
        1.3 / fallen["factor"].as_f64().unwrap(),
        1e-12,
    );

    // The soil of a state is the same as another document with that soil.
    let mut other = with(&options, "/slopes/0/regions/0/soil", json!("new"));
    other["slopes"][0]["states"] = json!([{"id": "built"}]);
    let other = solve("slopes", &other, Status::Warning);
    assert_eq!(
        other["slopes"][0]["solutions"][0]["factor"],
        built["factor"]
    );

    let state = |i: usize, key: &str| format!("/slopes/0/states/{i}/{key}");
    for id in ["none", "fallen"] {
        let wrong = with(&options, &state(2, "consolidated_in"), json!(id));
        rejected("slopes", &wrong, "ENG-E-0003", "is not another state");
    }
    let wrong = without(&options, "/soils/0", "consolidated_undrained");
    rejected(
        "slopes",
        &wrong,
        "ENG-E-0003",
        "needs `consolidated_undrained`",
    );
    let wrong = with(&options, &state(0, "replacements/0/soil"), json!("sand"));
    rejected(
        "slopes",
        &wrong,
        "ENG-E-0010",
        "no region has the soil sand",
    );
    let wrong = with(&options, &state(0, "replacements/0/by"), json!("sand"));
    rejected("slopes", &wrong, "ENG-E-0003", "soil sand is missing");
}

#[test]
fn a_surcharge_off_the_ground_is_not_left_out() {
    let load = |from: f64, to: f64| {
        let load = json!([{"from": from, "to": to, "pressure": 10e3}]);
        with(&clay(), "/slopes/0/states/0/surcharges", load)
    };
    for (from, to) in [(100.0, 120.0), (40.0, 45.0), (-30.0, -20.0)] {
        rejected("slopes", &load(from, to), "ENG-E-0010", "off the ground");
    }
    // One that goes beyond the ground still loads it.
    solve("slopes", &load(10.0, 120.0), Status::Warning);
}

#[test]
fn a_slope_that_fails_lacks_only_its_critical_acceleration() {
    let weak = with(&clay(), "/soils/0/undrained_strength", json!(5e3));
    let found = solve("slopes", &weak, Status::Warning);
    for s in found["slopes"][0]["solutions"].as_array().unwrap() {
        assert!(s["factor"].as_f64().unwrap() < 1.0);
    }
    let said = found["diagnostics"].to_string();
    assert!(said.contains("lack a critical coefficient"), "{said}");
    assert!(!said.contains("lack a factor"), "{said}");
}
