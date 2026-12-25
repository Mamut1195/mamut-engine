//! `masonry_design` against equilibrium by hand, and against `masonry` with the forces copied
//! from the results; see `provenance/ENG-MPO-002.md`.
use engine_api::{run, CancelToken, Status};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const FIXTURE: &str = include_str!("../fixtures/input/valid/masonry-design.json");
const NAMES: [&str; 3] = ["1.35G", "G+1.5W", "G-1.5W"];

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn solved(input: &Value) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let document = parse(&outcome.document);
    let fine = matches!(outcome.status, Status::Ok | Status::Warning);
    assert!(fine, "{:?} {}", outcome.status, document["diagnostics"]);
    document
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().unwrap()
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn near(a: f64, b: f64, relative: f64) {
    assert!(
        (a - b).abs() <= relative * b.abs().max(1e-6),
        "{a} is not {b}"
    );
}

fn named<'a>(all: &'a Value, key: &str, name: &Value) -> &'a Value {
    let mut all = list(all).iter();
    all.find(|v| v[key] == *name).unwrap()
}

fn wall<'a>(document: &'a Value, id: &str) -> &'a Value {
    named(&document["masonry_design"]["walls"], "wall", &json!(id))
}

fn results<'a>(document: &'a Value, name: &str) -> &'a Value {
    &named(&document["combinations"], "id", &json!(name))["results"]
}

/// The method `masonry` with some lists.
fn masonry(input: &Value, options: Value) -> Value {
    let mut options = options;
    options["masonries"] = input["masonry_design"]["masonries"].clone();
    let input = json!({"schema": "engine-input/1", "units": "SI",
        "model": {"axes": "Z-up", "nodes": [], "members": [], "sections": [], "laws": [],
            "supports": [], "masses": []},
        "cases": [], "combinations": [],
        "analyses": [{"method": "masonry", "options": options}],
        "options": {"allow_experimental": true}});
    solved(&input)["masonry"].clone()
}

/// A wall alone in cantilever: forces of its base, blocks of stress, and factors.
#[test]
fn a_cantilever_is_in_equilibrium() {
    let document = solved(&parse(FIXTURE));
    let (l, t, h) = (1.6, 0.25, 2.8);
    let weight = 1800.0 * 9.80665 * l * t * h;
    let n = 120e3 + weight;
    let (v, m) = (1.5 * 22e3, 1.5 * 22e3 * h);
    let found = wall(&document, "cantilever");
    let check = |name: &str| named(&found["checks"], "check", &json!(name));
    let toe = check("toe_crushing");
    let block = n / (3.2e6 * t);
    near(number(&toe["demand"]), m, 1e-9);
    near(number(&toe["strength"]), 0.65 * n * (l - block) / 2.0, 1e-9);
    near(
        number(&check("rocking")["strength"]),
        0.9 * n * l / 2.0,
        1e-9,
    );
    near(number(&check("rocking")["position"]), 0.0, 1e-9);
    let sliding = check("sliding");
    near(number(&sliding["demand"]), v, 1e-9);
    // The base is cracked: 3 (l/2 − M/N) is left in compression.
    let own = number(&sliding["strength"]) / 0.6;
    if number(&sliding["position"]) == 0.0 {
        let left = 3.0 * (l / 2.0 - own * h / n);
        near(own, 2e5 * t * left + 0.4 * n, 1e-9);
    }
    let axial = check("axial");
    assert_eq!(axial["from"], "1.35G");
    near(number(&axial["demand"]), 1.35 * n, 1e-9);
    near(number(&axial["strength"]), 0.65 * 3.2e6 * l * t, 1e-9);
    assert!(found["left_out"].is_null(), "{}", found["left_out"]);
    let used = list(&found["checks"])
        .iter()
        .map(|c| number(&c["utilization"]));
    near(
        number(&found["governing"]["utilization"]),
        used.fold(0.0, f64::max),
        1e-12,
    );
}

/// `[N, Vy, Vz, T, My, Mz]` of every place of a wall in a combination, from its source.
fn places(document: &Value, input: &Value, wall: &Value, name: &str) -> Vec<[f64; 6]> {
    let case = results(document, name);
    let row = |v: &Value| [0, 1, 2, 3, 4, 5].map(|i| number(&v[i]));
    if wall["group"].is_string() {
        let story = &input["model"]["stories"][0]["id"];
        let own = &named(&case["stories"], "id", story)["groups"];
        let own = named(own, "id", &wall["group"]);
        // [Fx, Fy, Fz, Mx, My, Mz] with x along the wall, and tension positive up.
        return ["bottom", "top"]
            .map(|level| {
                let [fx, fy, fz, mx, my, mz] = row(&own[level]);
                [fz, fx, fy, mz, mx, my]
            })
            .to_vec();
    }
    let own = match &wall["member"] {
        Value::Null => named(&case["strips"], "id", &wall["strip"]),
        id => named(&case["members"], "id", id),
    };
    let stations = list(&own["stations"]).iter();
    stations.map(|s| row(&s["forces_local"])).collect()
}

/// Each station is the base of a pier of `masonry` as tall as its moment over its shear.
#[test]
fn every_wall_is_the_same_as_its_piers_with_the_forces_copied() {
    let input = parse(FIXTURE);
    let document = solved(&input);
    for wall in list(&input["masonry_design"]["walls"]) {
        let found = self::wall(&document, wall["id"].as_str().unwrap());
        let (l, t) = (number(&wall["length"]), number(&wall["thickness"]));
        let tie = wall["tie"].as_f64().unwrap_or(0.0);
        let height = match wall["id"].as_str().unwrap() {
            "cantilever" | "between floors" => 2.8,
            "spandrel" => 1.0,
            _ => 2.0,
        };
        let mut material = named(
            &input["masonry_design"]["masonries"],
            "id",
            &wall["masonry"],
        )
        .clone();
        material["shape_by_ratio"] = json!(false);
        material["shape_factor"] = json!((height / l).clamp(1.0, 1.5));
        let mut copied = input.clone();
        copied["masonry_design"]["masonries"] = json!([material]);
        let (mut piers, mut forces) = (vec![], BTreeMap::new());
        for name in NAMES {
            for row in places(&document, &input, wall, name) {
                let (v, m) = if wall["in_plane"] == "z" {
                    (row[2].abs(), row[4].abs())
                } else {
                    (row[1].abs(), row[5].abs())
                };
                let n = tie - row[0];
                assert!(n > 0.0, "{n}");
                if v < 1.0 {
                    continue;
                }
                // Where the moment is zero, a pier needs some height all the same.
                let span = (m / v).max(1e-9);
                let id = piers.len().to_string();
                let mut pier = json!({"id": id, "masonry": wall["masonry"], "length": l,
                    "thickness": t, "height": span, "shear_span": span,
                    "demands": [{"id": "only", "compression": n, "shear": v}]});
                if let Some(added) = wall.get("reinforcement") {
                    pier["reinforcement"] = added.clone();
                }
                piers.push(pier);
                forces.insert(id, (v, m));
            }
        }
        if piers.is_empty() {
            // It only bends out of its plane.
            assert_eq!(wall["id"], "between floors");
            assert_eq!(found["governing"]["check"], "axial");
            continue;
        }
        let by_hand = masonry(&copied, json!({"piers": piers}));
        let mut worst: BTreeMap<&str, f64> = BTreeMap::new();
        for pier in list(&by_hand["piers"]) {
            let (v, _) = forces[pier["pier"].as_str().unwrap()];
            // Every mode is there a shear, and the moment over its strength is the same part.
            for (mode, strength) in pier["demands"][0]["modes"].as_object().unwrap() {
                let used = v / number(strength);
                let most = worst.entry(mode).or_insert(0.0);
                *most = most.max(used);
            }
        }
        assert_eq!(worst.len(), 4);
        for (mode, used) in worst {
            let own = named(&found["checks"], "check", &json!(mode));
            near(number(&own["utilization"]), used, 1e-9);
        }
    }
}

/// The two piers of a wall with a hole carry all its loads, and their moments and axial forces
/// balance the overturning.
#[test]
fn piers_made_of_shells_balance_the_loads_above() {
    let input = parse(FIXTURE);
    let document = solved(&input);
    let walls = list(&input["masonry_design"]["walls"]);
    let own = |id: &str| walls.iter().find(|w| w["id"] == id).unwrap();
    let left = places(&document, &input, own("left pier"), "G+1.5W")[0];
    let right = places(&document, &input, own("right pier"), "G+1.5W")[0];
    let (shear, height) = (1.5 * 9.0 * 5e3, 3.0);
    // Local z of the strip goes along the wall.
    near(left[1] + right[2], shear, 1e-9);
    let weight = 2.0 * 9e3 + 7.0 * 18e3 + (12.0 - 2.0) * 0.25 * 1800.0 * 9.80665;
    near(left[0] + right[0], -weight, 1e-9);
    // About the global Y axis at the middle of the base. The strip has x up and z along the wall,
    // so its local y is −Y.
    let moment = left[5] - right[4] + 1.25 * (left[0] - right[0]);
    near(moment, shear * height, 1e-6);
}

/// Out of its plane, a wall between floors with a moment at its top and the wind.
#[test]
fn a_wall_between_floors_bends_as_its_strip() {
    let input = parse(FIXTURE);
    let document = solved(&input);
    let found = &wall(&document, "between floors")["out_of_plane"];
    let (l, h) = (1.6, 2.8);
    let weight = 1800.0 * 9.80665 * l * 0.25 * h;
    let mut worst = (0.0, Value::Null, "");
    for (name, gravity, wind) in [
        (NAMES[0], 1.35, 0.0),
        (NAMES[1], 1.0, 1.5),
        (NAMES[2], 1.0, -1.5),
    ] {
        let compression = gravity * (90e3 + weight / 2.0) / l;
        // The moment at the top and the wind bend toward the same side or not.
        let (moment, pressure) = (gravity * 2.7e3 / l, wind * 700.0 / l);
        let state = |sign: f64| {
            let slender = json!({"id": "strip", "masonry": "brick", "height": h, "thickness": 0.25,
                "eccentricities": [0, moment / compression], "factor": 0.6,
                "demands": [{"id": "only", "compression": compression,
                    "pressure": sign * pressure}]});
            masonry(&input, json!({"slender_walls": [slender]}))["slender_walls"][0]["demands"][0]
                ["state"]
                .clone()
        };
        // A moment about +X at the top bends the wall toward +Y, as a wind toward +Y does.
        let state = state(1.0);
        let used = number(&state["stress"]) / (0.6 * 3.2e6);
        if used > worst.0 {
            worst = (used, state, name);
        }
    }
    near(number(&found["utilization"]), worst.0, 1e-6);
    near(
        number(&found["state"]["stress"]),
        number(&worst.1["stress"]),
        1e-6,
    );
    assert_eq!(found["from"], worst.2);
}

/// Each diagonal takes the compression of its member, and its strength is that of `masonry`.
#[test]
fn diagonals_take_only_compression() {
    let input = parse(FIXTURE);
    let document = solved(&input);
    let infills = input["masonry_design"]["infills"].clone();
    let alone = &masonry(&input, json!({"infills": infills}))["infills"][0];
    let strength = number(&alone["strength"]);
    for (id, governs) in [(6, "G-1.5W"), (7, "G+1.5W")] {
        let found = named(&document["masonry_design"]["struts"], "member", &json!(id));
        let axial = NAMES.map(|name| {
            let members = &results(&document, name)["members"];
            number(&named(members, "id", &json!(id))["stations"][0]["forces_local"][0])
        });
        let most = axial.iter().fold(0.0, |m: f64, n| m.max(-n));
        near(number(&found["worst"]["force"]), most, 1e-9);
        near(
            number(&found["worst"]["utilization"]),
            most / strength,
            1e-9,
        );
        assert_eq!(found["worst"]["from"], governs);
        assert!(number(&found["tension"]) > 0.0);
        let share = 0.08 * 4.5e9 / (4.5e9 * 0.2 * number(&alone["width"]));
        near(number(&found["stiffness_share"]), share, 1e-9);
    }
}

/// Every row of a spectrum with the largest shear of its two extremes.
#[test]
fn a_spectrum_compares_every_row() {
    let mut input = parse(FIXTURE);
    let top = &input["model"]["members"][0]["nodes"][1];
    let values = ["Ux", "Uy", "Uz"].map(|dof| json!({"dof": dof, "value": 12e3}));
    input["model"]["masses"] = json!([{"id": "m", "node": top, "values": values}]);
    input["combinations"] = json!([]);
    let spectrum = json!([{"pairs": [[0.0, 1.0], [0.5, 1.0], [4.0, 0.2]], "damping": 0.05,
        "units": "periodSecondsAccelerationMetersPerSecondSquared",
        "interpolation": "linear", "extrapolation": "error"}]);
    input["analyses"] = json!([{"method": "responseSpectrum", "options": {"mode_count": 3,
        "mass_kind": "lumped", "modal_combination": "cqc", "directional_combination": "srss",
        "directional_factors": [1.0, 0.3],
        "directions": [
            {"direction": [1.0, 0.0, 0.0], "residual_acceleration": 1.0, "spectra": spectrum},
            {"direction": [0.0, 1.0, 0.0], "residual_acceleration": 1.0, "spectra": spectrum}],
        "combinations": [{"id": "G+E", "static_loads": [{"case": "G", "factor": 1.0}],
            "spectrum_factor": 1.0}]}}]);
    let mut wall = input["masonry_design"]["walls"][0].clone();
    wall["strength"] = json!(["G+E"]);
    input["masonry_design"] = json!({"masonries": input["masonry_design"]["masonries"],
        "walls": [wall]});
    let document = solved(&input);
    let case = &document["seismic_combinations"][0];
    let (l, factor) = (1.6, 0.9);
    let mut worst: f64 = 0.0;
    for side in ["maximum", "minimum"] {
        for station in list(&named(&case[side]["members"], "id", &json!(1))["stations"]) {
            for row in list(&station["concurrent"]) {
                worst = worst.max(number(&row[2]).abs() / (-number(&row[0]) * l / 2.0 * factor));
            }
        }
    }
    let found = &self::wall(&document, "cantilever")["checks"];
    let rocking = named(found, "check", &json!("rocking"));
    near(number(&rocking["utilization"]), worst, 1e-9);
    assert!(rocking["side"].is_string() && worst > 0.0);
}

#[test]
fn mistakes_say_where_they_are() {
    let rejected = |change: &dyn Fn(&mut Value), text: &str| {
        let mut input = parse(FIXTURE);
        change(&mut input);
        let report = format!("{:?}", engine_api::validate(&input.to_string()));
        assert!(report.contains(text), "{report}");
    };
    let set = |i: usize, key: &'static str, value: Value| {
        move |d: &mut Value| d["masonry_design"]["walls"][i][key] = value.clone()
    };
    rejected(
        &set(0, "masonry", json!("stone")),
        "wall cantilever: masonry stone is missing",
    );
    rejected(
        &set(0, "strip", json!("spandrel")),
        "one of `member`, `strip`, and `group`",
    );
    rejected(&set(0, "member", json!(6)), "`struts`");
    rejected(&set(0, "strength", json!(["snow"])), "snow");
    rejected(&set(2, "group", json!("other")), "group other is missing");
    rejected(&set(2, "in_plane", json!("z")), "give `along`");
    rejected(&set(4, "tie", json!(-1)), "`tie`");
    rejected(
        &|d| d["masonry_design"]["infills"][0]["demands"] = json!([{"id": "a", "force": 1}]),
        "come from the analysis",
    );
    rejected(
        &|d| d["masonry_design"]["struts"][0]["infill"] = json!("x"),
        "infill x is missing",
    );
    rejected(
        &|d| d["options"] = json!({}),
        "`masonry_design` is experimental",
    );
}
