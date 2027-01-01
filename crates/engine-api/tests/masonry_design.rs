//! `masonry_design` against equilibrium by hand, and against `masonry` with the forces copied
//! from the results; see `provenance/ENG-MPO-002.md`.
use engine_api::{run, CancelToken, Status};
use engine_core::math;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::f64::consts::PI;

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

/// A wall of shells with its ties as columns and beams, two stories, on a slant in the plan, and
/// another of one member.
const CONFINED: &str = include_str!("../fixtures/input/valid/masonry-confinement.json");

fn confined<'a>(document: &'a Value, wall: &str, story: Option<&str>) -> &'a Value {
    let mut all = list(&document["masonry_design"]["walls"]).iter();
    let found = all.find(|w| w["wall"] == wall && w["story"].as_str() == story);
    &found.unwrap()["confinement"]
}

/// Largest pull and push of ties at −2.525, −0.525, and 2.475 m from the middle of the wall, from
/// `[N, V, M]` of a section and its height over that of the story, with M pulling the end.
fn by_hand(states: &[([f64; 3], f64)]) -> [[f64; 2]; 3] {
    let mut most = [[0.0_f64; 2]; 3];
    for &([n, v, m], up) in states {
        // Shares of 1, 2.5, and 1.5 m in 5 m; their resultant is 2.5 cm before the middle.
        let couple = (m + 0.025 * n) / 5.0;
        let lift = v.abs() * 2.5 / 5.0;
        let (first, last) = if v > 0.0 {
            (up * lift, (1.0 - up) * lift)
        } else {
            ((1.0 - up) * lift, up * lift)
        };
        let ties = [
            0.2 * n - couple + first,
            0.5 * n + lift,
            0.3 * n + couple + last,
        ];
        for (most, tie) in most.iter_mut().zip(ties) {
            // Pressed at the end where a strut lands, with all its lift.
            *most = [most[0].max(tie), most[1].max(lift - tie)];
        }
    }
    most
}

/// Only the loads of the floors above, against every force of the ties.
#[test]
fn ties_of_a_cracked_story_take_the_forces_of_the_whole_wall() {
    let document = solved(&parse(CONFINED));
    // Weights of a floor at 0, 1, 2, 3.5, and 5 m, and its push.
    let weight = 110e3;
    let lean = 2.525 * weight - (20.0 + 2.0 * 25.0 + 3.5 * 30.0 + 5.0 * 15.0) * 1e3;
    let mut states = vec![];
    for (gravity, quake) in [(1.35, 0.0), (1.0, 1.0), (1.0, -1.0)] {
        let n = -2.0 * gravity * weight;
        let v = quake * 150e3;
        let base = 2.0 * gravity * lean - quake * (90e3 * 2.5 + 60e3 * 5.0);
        states.push(([n, v, base], 0.0));
        states.push(([n, v, base + v * 2.5], 1.0));
    }
    let found = confined(&document, "eje A", Some("P1"));
    assert_eq!(found["state"], "diagonal");
    let strength = 1.2e5 * 5.25 * 0.15 / 1.5;
    let cracking = strength * math::sqrt(1.0 + 220e3 / (5.25 * 0.15) / 1.2e5);
    near(number(&found["cracking"]["strength"]), cracking, 1e-9);
    near(
        number(&found["cracking"]["utilization"]),
        150e3 / cracking,
        1e-9,
    );
    let hand = by_hand(&states);
    near(hand[0][0], 51e3, 1e-9);
    near(hand[2][0], 49e3, 1e-9);
    // M / b and the share of the axial force at the foot: 575 / 5 + 44, and 475 / 5 + 66 kN.
    near(hand[0][1], 159e3, 1e-9);
    near(hand[2][1], 161e3, 1e-9);
    // Four bars of 71 mm², with 0.9, and with 0.65 · 0.8 the block over the whole outline.
    let pull = 0.9 * 4.0 * 71e-6 * 420e6;
    for (i, (tie, [tension, compression])) in list(&found["ties"]).iter().zip(hand).enumerate() {
        assert_eq!(tie["tie"], ["K1", "K2", "K3"][i]);
        if tension > 0.0 {
            near(number(&tie["tension"]["force"]), tension, 1e-9);
            near(number(&tie["tension"]["utilization"]), tension / pull, 1e-9);
        } else {
            assert!(tie["tension"].is_null(), "{tie}");
        }
        near(number(&tie["compression"]["force"]), compression, 1e-9);
        // Half of the push of the larger panel beside it, of 60 and 90 kN.
        let push = [30e3, 45e3, 45e3][i];
        near(number(&tie["shear"]["force"]), push, 1e-9);
        let arm = [0.16, 0.16, 0.24][i];
        let steel = 64e-6 * 210e6 / 0.05 * arm;
        let strength = f64::min(8e3 + steel, 5e6 * 0.15 * arm / 2.0);
        near(number(&tie["shear"]["strength"]), strength, 1e-9);
    }
    let panels = list(&found["panels"]);
    assert_eq!(panels.len(), 2);
    for (panel, (shear, length)) in panels.iter().zip([(60e3, 2.0), (90e3, 3.0)]) {
        near(number(&panel["shear"]), shear, 1e-9);
        let strut = shear / length * math::sqrt(length * length + 6.25);
        near(number(&panel["strut"]), strut, 1e-9);
        near(number(&panel["beam_tension"]["force"]), shear, 1e-9);
        near(
            number(&panel["beam_tension"]["utilization"]),
            shear / pull,
            1e-9,
        );
        near(number(&panel["beam_shear"]["force"]), 75e3 / 2.0, 1e-9);
    }
    // 60 kN do not crack the story above.
    let above = confined(&document, "eje A", Some("P2"));
    assert_eq!(above["state"], "uncracked");
    assert!(above["ties"].is_null() && above["panels"].is_null());
    let share = 60e3 / (strength * math::sqrt(1.0 + 110e3 / (5.25 * 0.15) / 1.2e5));
    near(number(&above["cracking"]["utilization"]), share, 1e-9);
}

/// One member, whose case of wind lifts it without cracking it: every case finds its joints open.
#[test]
fn a_lifted_wall_hangs_from_its_ties() {
    let input = parse(CONFINED);
    let document = solved(&input);
    let found = confined(&document, "aislado", None);
    assert_eq!(found["state"], "lifted");
    assert!(number(&found["cracking"]["utilization"]) < 1.0);
    // 50 kN up and 20 down, and 8 kN at 2.8 m, with the ties 1.75 m apart.
    let (pull, lift) = (30e3, 8e3 * 2.8 / 1.75);
    let couple = (8e3 * 2.8 - pull * 0.025) / 1.75;
    let ties = list(&found["ties"]);
    near(
        number(&ties[0]["tension"]["force"]),
        pull / 2.0 + couple,
        1e-9,
    );
    // At the top, where there is no moment, the other one is 2.5 cm closer to the pull.
    let other = pull * (0.5 + 0.025 / 1.75);
    near(number(&ties[1]["tension"]["force"]), other, 1e-9);
    near(pull / 2.0 - couple + lift, other, 1e-9);
    // Without `push_on_ties`, both take the whole push.
    near(number(&ties[1]["shear"]["force"]), 8e3, 1e-9);
    assert!(ties[1]["shear"]["utilization"].is_null());
    let panel = &found["panels"][0];
    near(number(&panel["beam_shear"]["force"]), lift, 1e-9);
}

/// Just under and just over the shear that cracks it, and with the wall turned end for end, as a
/// strip of shells does when its axis goes down, or with the other local axis.
#[test]
fn a_wall_cracks_at_its_shear_from_any_source() {
    let mut input = parse(CONFINED);
    input["combinations"] = json!([]);
    let only = |wall: Value| {
        let mut wall = wall;
        wall["strength"] = json!(["E"]);
        wall
    };
    let wall = only(input["masonry_design"]["walls"][1].clone());
    input["masonry_design"]["walls"] = json!([wall]);
    let last = list(&input["cases"][1]["loads"]).len() - 1;
    let push = |input: &mut Value, forces: [f64; 3]| {
        let values: Vec<_> = ["Ux", "Uy", "Uz"]
            .iter()
            .zip(forces)
            .map(|(dof, value)| json!({"dof": dof, "value": value}))
            .collect();
        input["cases"][1]["loads"][last]["values"] = json!(values);
    };
    let (n, area) = (40e3, 0.3);
    let limit = 1.2e5 * area / 1.5 * math::sqrt(1.0 + n / area / 1.2e5);
    push(&mut input, [limit * 0.9999, 0.0, -n]);
    let under = solved(&input);
    let under = confined(&under, "aislado", None);
    assert_eq!(under["state"], "uncracked");
    near(number(&under["cracking"]["utilization"]), 0.9999, 1e-9);
    let forces = |input: &Value| -> Vec<[f64; 2]> {
        let document = solved(input);
        let found = confined(&document, "aislado", None);
        assert_eq!(found["state"], "diagonal");
        let of = |tie: &Value, key: &str| tie[key]["force"].as_f64().unwrap_or(0.0);
        let ties = list(&found["ties"]).iter();
        ties.map(|t| [of(t, "tension"), of(t, "compression")])
            .collect()
    };
    let v = limit * 1.0001;
    push(&mut input, [v, 0.0, -n]);
    let over = forces(&input);
    let couple = (v * 2.8 + n * 0.025) / 1.75;
    near(over[0][0], couple - n / 2.0, 1e-9);
    near(over[1][1], couple + n / 2.0, 1e-9);
    // Its local z along the length, which then goes toward +X too.
    let member = list(&input["model"]["members"]).len() - 1;
    let mut turned = input.clone();
    turned["model"]["members"][member]["orientation"] = json!([1, 0, 0]);
    turned["masonry_design"]["walls"][0]["in_plane"] = json!("z");
    for (a, b) in forces(&turned).iter().flatten().zip(over.iter().flatten()) {
        near(*a, *b, 1e-9);
    }
    // The member goes down: with z as before, its local y goes the other way.
    let mut down = input.clone();
    down["model"]["members"][member]["nodes"] = json!([27, 26]);
    down["masonry_design"]["walls"][0]["confinement"]["ties"] =
        json!([{"id": "K5", "at": -0.85}, {"id": "K4", "at": 0.9}]);
    let down = forces(&down);
    for (a, b) in down.iter().rev().flatten().zip(over.iter().flatten()) {
        near(*a, *b, 1e-9);
    }
}

/// The group gives the same as a strip of its shells when these are all that there is.
#[test]
fn a_strip_gives_the_same_ties_as_its_group() {
    let mut input = parse(FIXTURE);
    let ties =
        json!({"ties": [{"id": "A", "at": -0.7}, {"id": "B", "at": 0.1}, {"id": "C", "at": 0.7}]});
    let walls = &input["masonry_design"]["walls"];
    let mut group = walls[2].clone();
    let point = solved(&input)["stories"][0]["groups"][0]["bottom_point"].clone();
    group["origin"] = json!([point[0], point[1]]);
    group["confinement"] = ties.clone();
    // A soft masonry, so that the wind cracks it.
    input["masonry_design"]["masonries"][0]["tension"] = json!(1e4);
    let shells = input["model"]["groups"][0]["shells"].clone();
    let right = input["model"]["strips"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "right pier")
        .unwrap();
    let mut strip = right.clone();
    strip["id"] = json!("left");
    strip["shells"] = shells;
    for end in ["from", "to"] {
        strip[end][0] = point[0].clone();
    }
    input["model"]["strips"].as_array_mut().unwrap().push(strip);
    let mut wall = group.clone();
    for key in ["group", "along", "origin"] {
        wall.as_object_mut().unwrap().remove(key);
    }
    wall["id"] = json!("as a strip");
    wall["strip"] = json!("left");
    wall["in_plane"] = json!("z");
    let id = group["id"].as_str().unwrap().to_owned();
    input["masonry_design"]["walls"] = json!([group, wall]);
    let document = solved(&input);
    let group = confined(&document, &id, Some("ground floor"));
    let strip = confined(&document, "as a strip", None);
    assert_eq!(group["state"], "diagonal");
    for (a, b) in list(&group["ties"]).iter().zip(list(&strip["ties"])) {
        for key in ["tension", "compression", "shear"] {
            assert_eq!(a[key].is_null(), b[key].is_null(), "{a} {b}");
            if !a[key].is_null() {
                near(number(&a[key]["force"]), number(&b[key]["force"]), 1e-6);
            }
        }
    }
}

/// Every row of both extremes with the largest shear in both senses.
#[test]
fn a_spectrum_cracks_a_wall_both_ways() {
    let mut input = parse(CONFINED);
    let values = ["Ux", "Uy", "Uz"].map(|dof| json!({"dof": dof, "value": 12e3}));
    input["model"]["masses"] = json!([{"id": "m", "node": 27, "values": values}]);
    input["combinations"] = json!([]);
    let spectrum = json!([{"pairs": [[0.0, 3.0], [0.5, 3.0], [4.0, 0.2]], "damping": 0.05,
        "units": "periodSecondsAccelerationMetersPerSecondSquared",
        "interpolation": "linear", "extrapolation": "error"}]);
    input["analyses"] = json!([{"method": "responseSpectrum", "options": {"mode_count": 3,
        "mass_kind": "lumped", "modal_combination": "cqc", "directional_combination": "srss",
        "directional_factors": [1.0],
        "directions": [
            {"direction": [1.0, 0.0, 0.0], "residual_acceleration": 3.0, "spectra": spectrum}],
        "combinations": [{"id": "G+E", "static_loads": [{"case": "G", "factor": 1.0}],
            "spectrum_factor": 1.0}]}}]);
    let mut wall = input["masonry_design"]["walls"][1].clone();
    wall["strength"] = json!(["G+E"]);
    input["masonry_design"]["walls"] = json!([wall]);
    let document = solved(&input);
    let found = confined(&document, "aislado", None);
    assert_eq!(found["state"], "diagonal");
    let case = &document["seismic_combinations"][0];
    let member = list(&input["model"]["members"]).len();
    let stations =
        |side: &str| list(&named(&case[side]["members"], "id", &json!(member))["stations"]);
    let mut most = [0.0_f64; 2];
    for side in ["maximum", "minimum"] {
        for (i, station) in stations(side).iter().enumerate() {
            let shear =
                ["maximum", "minimum"].map(|s| number(&stations(s)[i]["forces_local"][1]).abs());
            let lift = shear[0].max(shear[1]) * 2.8 / 1.75;
            let up = number(&station["position"]);
            for row in list(&station["concurrent"]) {
                // Mz pulls the start of the wall.
                let (n, m) = (number(&row[0]), -number(&row[2]));
                let couple = (m + 0.025 * n) / 1.75;
                for first in [up, 1.0 - up] {
                    let ties = [
                        n / 2.0 - couple + first * lift,
                        n / 2.0 + couple + (1.0 - first) * lift,
                    ];
                    most = [most[0].max(ties[0]), most[1].max(ties[1])];
                }
            }
        }
    }
    for (tie, most) in list(&found["ties"]).iter().zip(most) {
        assert!(most > 0.0);
        near(number(&tie["tension"]["force"]), most, 1e-9);
        assert!(tie["tension"]["side"].is_string());
    }
}

#[test]
fn mistakes_of_the_ties_say_where_they_are() {
    let rejected = |i: usize, change: &dyn Fn(&mut Value), text: &str| {
        let mut input = parse(CONFINED);
        change(&mut input["masonry_design"]["walls"][i]);
        let report = format!("{:?}", engine_api::validate(&input.to_string()));
        assert!(report.contains(text), "{report}");
    };
    let tie = |key: &'static str, value: Value, text: &str| {
        rejected(
            0,
            &|w| w["confinement"]["ties"][1][key] = value.clone(),
            text,
        );
    };
    tie(
        "id",
        json!("K1"),
        "wall eje A: confinement: Duplicate tie K1",
    );
    tie("at", json!(3), "confinement: The ties go in order");
    tie(
        "section",
        json!("x"),
        "confinement: tie K2: section x is missing",
    );
    let ties = json!([{"id": "a", "at": -1}, {"id": "b", "at": 1.1}]);
    rejected(
        1,
        &|w| w["confinement"]["ties"] = ties.clone(),
        "tie b: `at` is out of the wall",
    );
    let one = json!([{"id": "a", "at": -1}]);
    rejected(
        1,
        &|w| w["confinement"]["ties"] = one.clone(),
        "a tie at each end",
    );
    rejected(
        1,
        &|w| w["confinement"]["beam"] = json!("x"),
        "`beam`: section x is missing",
    );
    rejected(
        1,
        &|w| w["confinement"]["push_on_ties"] = json!(1.5),
        "from 0 to 1",
    );
    rejected(1, &|w| w["tie"] = json!(1e3), "for a spandrel");
    rejected(
        1,
        &|w| w["origin"] = json!([0, 0]),
        "`origin` is only for a group",
    );
    let bare = |w: &mut Value| {
        w.as_object_mut().unwrap().remove("origin");
    };
    rejected(0, &bare, "needs `origin`");
}

/// Bars that stand on the ground, or on each other, with nothing else between them, so that every
/// cut is known by hand: foot, height, direction of local y, and the force on its top in each case.
type Standing<'a> = ([f64; 3], f64, [f64; 2], &'a [[f64; 3]]);

fn standing(bars: &[Standing<'_>]) -> Value {
    let mut input = parse(CONFINED);
    let node = input["model"]["nodes"][0].clone();
    let member = input["model"]["members"][0].clone();
    let support = input["model"]["supports"][0].clone();
    let mut points: Vec<[f64; 3]> = vec![];
    let (mut members, mut loads) = (vec![], vec![vec![]; bars[0].3.len()]);
    for (i, &(foot, height, [x, y], forces)) in bars.iter().enumerate() {
        let ends = [foot, [foot[0], foot[1], foot[2] + height]].map(|point| {
            let found = points.iter().position(|p| *p == point);
            found.unwrap_or_else(|| {
                points.push(point);
                points.len() - 1
            }) + 1
        });
        let mut own = member.clone();
        own["id"] = json!(i + 1);
        own["nodes"] = json!(ends);
        own["section"] = json!("muro");
        own["orientation"] = json!([-y, x, 0]);
        members.push(own);
        for (loads, force) in loads.iter_mut().zip(forces) {
            let values = ["Ux", "Uy", "Uz"].iter().zip(force);
            let values: Vec<_> = values.map(|(d, v)| json!({"dof": d, "value": v})).collect();
            loads.push(json!({"node": ends[1], "values": values}));
        }
    }
    let put = |mut base: Value, key: &str, values: [Value; 2]| {
        base["id"] = values[0].clone();
        base[key] = values[1].clone();
        base
    };
    let nodes = points.iter().enumerate();
    input["model"]["nodes"] = nodes
        .clone()
        .map(|(i, p)| put(node.clone(), "coordinates", [json!(i + 1), json!(p)]))
        .collect();
    input["model"]["supports"] = nodes
        .filter(|(_, p)| p[2] == 0.0)
        .map(|(i, _)| {
            put(
                support.clone(),
                "node",
                [json!(format!("s{i}")), json!(i + 1)],
            )
        })
        .collect();
    input["model"]["members"] = json!(members);
    for key in ["shells", "stories", "groups"] {
        input["model"].as_object_mut().unwrap().remove(key);
    }
    let cases = loads.into_iter().enumerate();
    input["cases"] = cases
        .map(|(i, loads)| json!({"name": CASES[i], "loads": loads}))
        .collect();
    input["combinations"] = json!([]);
    input["masonry_design"]["walls"] = json!([]);
    input
}

const CASES: [&str; 3] = ["a", "b", "c"];

/// A confined wall with ties at some distances from its middle; those with a name are shared.
fn with_ties(source: Value, length: f64, ties: &[(f64, &str)]) -> Value {
    let mut wall = source;
    wall["masonry"] = json!("tabique");
    wall["length"] = json!(length + 0.15);
    wall["thickness"] = json!(0.15);
    wall["strength"] = json!(CASES);
    let ties = ties.iter().enumerate().map(|(i, (at, name))| {
        let mut tie = json!({"id": format!("K{i}"), "at": at});
        if !name.is_empty() {
            tie["shared"] = json!(name);
        }
        tie
    });
    wall["confinement"] = json!({"ties": ties.collect::<Vec<_>>()});
    wall
}

/// The largest pull and push of each shared tie; zero for none.
fn whole(document: &Value) -> Vec<[f64; 2]> {
    let ties = list(&document["masonry_design"]["shared_ties"]).iter();
    let found = ties.map(|tie| {
        ["tension", "compression"].map(|key| {
            let own = &tie[key];
            if own.is_null() {
                return 0.0;
            }
            // What the record says that it adds.
            let walls: f64 = list(&own["walls"]).iter().map(number).sum();
            near(walls + number(&own["bars"]), number(&own["force"]), 1e-9);
            number(&own["force"])
        })
    });
    found.collect()
}

/// A corner of walls of 4 and 3 m, 2.8 m high, whose first tie is the same, in three cases that
/// push them both ways, together and against each other.
///
/// By hand, a wall with its load P in the middle and a push V away from the corner gives the tie
/// a pull V h / b − P / 2, and one toward it −P / 2. The strut then lands at the foot of the tie,
/// and there the push is P / 2 − V h / b in both cases; at its top it is P / 2.
#[test]
fn a_corner_takes_both_walls_and_its_bar_once() {
    let (height, loads) = (2.8, [50e3, 35e3]);
    let bar = [6e3, -15e3, 4e3];
    let by_hand = |pushes: [[f64; 3]; 2], cracked: [bool; 2]| {
        let mut most = [0.0_f64; 2];
        for case in 0..3 {
            let (mut pull, mut foot, mut top) = (bar[case], -bar[case], -bar[case]);
            for wall in (0..2).filter(|i| cracked[*i]) {
                let arm = pushes[wall][case] * height / [4.0, 3.0][wall];
                pull += arm.max(0.0) - loads[wall] / 2.0;
                foot += loads[wall] / 2.0 - arm;
                top += loads[wall] / 2.0;
            }
            most = [most[0].max(pull), most[1].max(foot).max(top)];
        }
        most
    };
    let solve = |pushes: [[f64; 3]; 2], held: [bool; 2]| {
        let [a, b] = [0, 1].map(|wall| {
            [0, 1, 2].map(|case| {
                let push = pushes[wall][case];
                let along = [[push, 0.0], [0.0, push]][wall];
                [along[0], along[1], -loads[wall]]
            })
        });
        let tie = bar.map(|n| [0.0, 0.0, n]);
        let mut input = standing(&[
            ([2.0, 0.0, 0.0], height, [1.0, 0.0], &a),
            ([0.0, 1.5, 0.0], height, [0.0, 1.0], &b),
            ([0.0, 0.0, 0.0], height, [1.0, 0.0], &tie),
        ]);
        input["model"]["stories"] = json!([{"id": "P1", "bottom": 0, "top": height}]);
        let members = |own: u32, held: bool| if held { vec![own, 3] } else { vec![own] };
        input["model"]["groups"] = json!([{"id": "A", "members": members(1, held[0])},
            {"id": "B", "members": members(2, held[1])}]);
        input["masonry_design"]["walls"] = json!([
            with_ties(
                json!({"id": "A", "group": "A", "along": [1, 0, 0], "origin": [2, 0]}),
                4.0,
                &[(-2.0, "corner"), (2.0, "")],
            ),
            // From its far end to the corner.
            with_ties(
                json!({"id": "B", "group": "B", "along": [0, -1, 0], "origin": [0, 1.5]}),
                3.0,
                &[(-1.5, ""), (1.5, "corner")],
            ),
        ]);
        solved(&input)
    };
    let strong = [[130e3, -120e3, 130e3], [110e3, -100e3, -100e3]];
    let weak = [10e3, -9e3, 8e3];
    for held in [[true, true], [true, false], [false, true], [false, false]] {
        for (pushes, cracked) in [
            (strong, [true, true]),
            ([strong[0], weak], [true, false]),
            ([weak, strong[1]], [false, true]),
            ([weak, weak], [false, false]),
        ] {
            let document = solve(pushes, held);
            let tie = &document["masonry_design"]["shared_ties"][0];
            assert_eq!(tie["members"], json!([3]));
            for (wall, cracked) in list(&tie["walls"]).iter().zip(cracked) {
                assert_eq!(wall["state"] == "diagonal", cracked, "{tie}");
                assert_eq!(wall["story"], "P1");
            }
            let hand = by_hand(pushes, cracked);
            for (found, hand) in whole(&document)[0].iter().zip(hand) {
                near(*found, hand, 1e-9);
            }
        }
    }
    // 91 − 25 + 102.67 − 17.5 + 6, in the case that pushes both walls away.
    let document = solve(strong, [true, true]);
    let tension = &document["masonry_design"]["shared_ties"][0]["tension"];
    near(number(&tension["force"]), 157_166.666_666_667, 1e-9);
    near(number(&tension["bars"]), -6e3, 1e-9);
    assert_eq!(tension["from"], "a");
    assert!(tension["side"].is_null() && tension["seismic"].is_null());
}

/// An interior tie of a wall of 2 and 3 m where a slanted wall starts and another one ends, one of
/// them a strip and the other a member that goes down.
#[test]
fn a_crossing_takes_every_wall_at_its_angle() {
    let pushes = [
        [140e3, -150e3, 130e3],
        [90e3, -80e3, -85e3],
        [95e3, 90e3, -100e3],
    ];
    let loads = [60e3, 30e3, 25e3];
    let bar = [-8e3, 12e3, 5e3];
    let toward = [[1.0, 0.0], [0.6, 0.8], [0.0, -1.0]];
    let forces = [0, 1, 2].map(|wall| {
        let [x, y] = toward[wall];
        pushes[wall].map(|push| [push * x, push * y, -loads[wall]])
    });
    let tie = bar.map(|n| [0.0, 0.0, n]);
    let mut input = standing(&[
        ([2.5, 0.0, 0.0], 2.5, toward[0], &forces[0]),
        ([2.75, 1.0, 0.0], 2.5, toward[1], &forces[1]),
        ([2.0, -1.5, 0.0], 2.5, toward[2], &forces[2]),
        ([2.0, 0.0, 0.0], 2.5, [1.0, 0.0], &tie),
    ]);
    let down = &mut input["model"]["members"][2];
    down["nodes"] = json!([down["nodes"][1], down["nodes"][0]]);
    input["model"]["stories"] = json!([{"id": "P1", "bottom": 0, "top": 2.5}]);
    input["model"]["strips"] = json!([{"id": "B", "members": [2], "from": [2.75, 1, 0],
        "to": [2.75, 1, 2.5], "orientation": [-0.8, 0.6, 0]}]);
    input["masonry_design"]["walls"] = json!([
        with_ties(
            json!({"id": "A", "group": "A", "along": [1, 0, 0], "origin": [2.5, 0]}),
            5.0,
            &[(-2.5, ""), (-0.5, "tee"), (2.5, "")],
        ),
        with_ties(
            json!({"id": "B", "strip": "B"}),
            2.5,
            &[(-1.25, "tee"), (1.25, "")]
        ),
        // Upside down, local y goes away from the tie.
        with_ties(
            json!({"id": "C", "member": 3}),
            3.0,
            &[(-1.5, ""), (1.5, "tee")]
        ),
    ]);
    for held in [true, false] {
        let members = if held { vec![1, 4] } else { vec![1] };
        input["model"]["groups"] = json!([{"id": "A", "members": members}]);
        let mut hand = [0.0_f64; 2];
        for case in 0..3 {
            let [a, b, c] = [0, 1, 2].map(|wall| pushes[wall][case]);
            // The tie has 2.5 of the 5 m. Its wall also shares the bar that its cut has.
            let own = if held { bar[case] / 2.0 } else { bar[case] };
            let lift = a.abs() * 2.5 / 5.0;
            let still = own - (loads[0] + loads[1] + loads[2]) / 2.0;
            let [b, c] = [b * 2.5 / 2.5, c * 2.5 / 3.0];
            let pull = still + lift + b.max(0.0) + c.max(0.0);
            // A strut of the long wall lands at each end.
            hand = [hand[0].max(pull), hand[1].max(-still).max(-still - b - c)];
        }
        let document = solved(&input);
        let found = whole(&document)[0];
        near(found[0], hand[0], 1e-9);
        near(found[1], hand[1], 1e-9);
        let states = &document["masonry_design"]["shared_ties"][0]["walls"];
        assert!(
            list(states).iter().all(|w| w["state"] == "diagonal"),
            "{states}"
        );
    }
}

/// A wall of one piece beside another with a horizontal tie half way up.
#[test]
fn a_tie_has_a_stretch_between_the_ends_of_its_walls() {
    let none = [[0.0; 3]; 2];
    let mut input = standing(&[
        (
            [2.0, 0.0, 0.0],
            2.8,
            [1.0, 0.0],
            &[130e3, -130e3].map(|v| [v, 0.0, -50e3]),
        ),
        ([0.0, 1.5, 0.0], 1.4, [0.0, 1.0], &none),
        (
            [0.0, 1.5, 1.4],
            1.4,
            [0.0, 1.0],
            &[110e3, -110e3].map(|v| [0.0, v, -35e3]),
        ),
    ]);
    let wall = |id: &str, member: u32, half: f64| {
        let ties = [(-half, "corner"), (half, "")];
        let mut wall = with_ties(json!({"id": id, "member": member}), 2.0 * half, &ties);
        wall["strength"] = json!(["a", "b"]);
        wall
    };
    let walls = json!([wall("A", 1, 2.0), wall("low", 2, 1.5), wall("high", 3, 1.5)]);
    input["masonry_design"]["walls"] = walls;
    let document = solved(&input);
    let ties = list(&document["masonry_design"]["shared_ties"]);
    assert_eq!(ties.len(), 2);
    for (tie, (bottom, top, wall)) in ties.iter().zip([(0.0, 1.4, "low"), (1.4, 2.8, "high")]) {
        assert_eq!(tie["walls"][1]["wall"], wall);
        for (end, z) in list(&tie["ends"]).iter().zip([bottom, top]) {
            for (found, hand) in list(end).iter().zip([0.0, 0.0, z]) {
                near(number(found), hand, 1e-9);
            }
        }
        assert!(tie["members"].is_null());
    }
    let [low, high] = [whole(&document)[0], whole(&document)[1]];
    let share = (50e3 + 35e3) / 2.0;
    near(low[0], 130e3 * 0.7 + 110e3 * 2.8 / 3.0 - share, 1e-9);
    near(high[0], 130e3 * 0.7 + 110e3 * 1.4 / 3.0 - share, 1e-9);
    // Half way up, only the strut of the higher wall lands on the tie.
    near(low[1], 130e3 * 0.7 + 110e3 * 2.8 / 3.0 + share, 1e-9);
    near(high[1], 110e3 * 1.4 / 3.0 + share, 1e-9);
}

/// Three walls of shells: a corner, and a wall that starts inside another and does not crack.
const SHARED: &str = include_str!("../fixtures/input/valid/masonry-shared-ties.json");
const HEIGHT: f64 = 2.5;

/// At both levels: the ties that balance the cut of each cracked wall, what the one that does not
/// crack keeps, and the moments out of their planes, against the loads alone.
#[test]
fn a_corner_of_shells_is_in_equilibrium() {
    let mut input = parse(SHARED);
    for wall in input["masonry_design"]["walls"].as_array_mut().unwrap() {
        wall["strength"] = json!(["G+E"]);
    }
    let document = solved(&input);
    let results = results(&document, "G+E");
    let shared = ["corner", "tee"].map(|name| {
        named(
            &document["masonry_design"]["shared_ties"],
            "tie",
            &json!(name),
        )
    });
    assert_eq!(shared[1]["walls"][1]["state"], "uncracked");
    let plus = |a: [f64; 3], b: [f64; 3]| [0, 1, 2].map(|i| a[i] + b[i]);
    // `[Fz, Mx, My]` about the origin of the plan of some `[Fz, Mx, My]` at a place.
    let moved = |[x, y]: [f64; 2], [n, mx, my]: [f64; 3]| [n, mx + y * n, my - x * n];
    // The same from `[N, My, Mz]` of a vertical bar or strip, by its local z.
    let global = |z: &Value, place: [f64; 2], station: &Value| {
        let [zx, zy] = [0, 1].map(|i| number(&z[i]));
        let [n, my, mz] = [0, 4, 5].map(|i| number(&station["forces_local"][i]));
        moved(place, [n, zy * my + zx * mz, zy * mz - zx * my])
    };
    let end = |list: &Value, level: usize| {
        let all = self::list(list);
        all[level * (all.len() - 1)].clone()
    };
    let strip = |id: &str, level: usize| {
        let own = named(&input["model"]["strips"], "id", &json!(id));
        let place = [0, 1].map(|i| number(&own["from"][i]));
        let found = named(&results["strips"], "id", &json!(id));
        let station = end(&found["stations"], level);
        let shear = number(&station["forces_local"][1]).abs();
        (global(&own["orientation"], place, &station), shear)
    };
    let bar = |tie: usize, place: [f64; 2], level: usize| {
        let id = end(&shared[tie]["members"], level);
        let own = named(&input["model"]["members"], "id", &id);
        let found = named(&results["members"], "id", &id);
        let station = end(&found["stations"], level);
        global(&own["orientation"], place, &station)
    };
    let mut hand = [f64::NEG_INFINITY; 2];
    for (level, key) in ["bottom", "top"].into_iter().enumerate() {
        let group = |owner: &Value, key: &str| {
            let groups = &owner["stories"][0]["groups"];
            named(groups, "id", &json!("A"))[key].clone()
        };
        let own = group(results, key);
        let point = group(&document, &format!("{key}_point"));
        let place = [0, 1].map(|i| number(&point[i]));
        let a = moved(place, [2, 3, 4].map(|i| number(&own[i])));
        let (b, push_b) = strip("B", level);
        let lift = [number(&own[0]).abs() * HEIGHT / 5.0, push_b * HEIGHT / 3.0];
        // Wall A has ties at 0, 2, and 5 m along X, and wall B at 0 and 3 m along Y.
        let couple = [(-a[2] - 2.5 * a[0]) / 5.0, (b[1] - 1.5 * b[0]) / 3.0];
        let [a0, a1, a2] = [0.2 * a[0] - couple[0], 0.5 * a[0], 0.3 * a[0] + couple[0]];
        let [b0, b1] = [b[0] / 2.0 - couple[1], b[0] / 2.0 + couple[1]];
        let bars = [bar(0, [0.0, 0.0], level), bar(1, [2.0, 0.0], level)];
        // Both walls push away from the corner, so their struts start at its top. Inside wall A
        // one lands at the foot and the other at the top.
        let corner = a0 + b0 - bars[0][0];
        hand[0] = hand[0].max(corner + level as f64 * (lift[0] + lift[1]));
        hand[1] = hand[1].max(a1 + lift[0]);
        // With the struts, the lines of the ties balance the whole corner.
        let mut sum = [0.0, a[1], b[2]];
        for (place, force) in [
            ([0.0, 0.0], corner),
            ([2.0, 0.0], a1),
            ([5.0, 0.0], a2),
            ([0.0, 3.0], b1),
        ] {
            sum = plus(sum, moved(place, [force, 0.0, 0.0]));
        }
        sum = plus(sum, strip("C", level).0);
        // Two cuts have each shared bar: its axial force is already out at the corner.
        sum = plus(sum, [0.0, -bars[0][1], -bars[0][2]]);
        sum = plus(sum, bars[1].map(|v| -v));
        let mut loads = [0.0_f64; 3];
        for load in list(&input["cases"]).iter().flat_map(|c| list(&c["loads"])) {
            let node = named(&input["model"]["nodes"], "id", &load["node"]);
            let [x, y] = [0, 1].map(|i| number(&node["coordinates"][i]));
            let [fx, fy, fz] = ["Ux", "Uy", "Uz"].map(|dof| {
                let mut values = list(&load["values"]).iter();
                let found = values.find(|v| v["dof"] == dof);
                found.map_or(0.0, |v| number(&v["value"]))
            });
            // Every load is at the top.
            let arm = HEIGHT * (1.0 - level as f64);
            loads = plus(loads, moved([x, y], [fz, -arm * fy, arm * fx]));
        }
        for (found, load) in sum.into_iter().zip(loads) {
            assert!(
                (found - load).abs() < 1e-3,
                "{key}: {sum:?} is not {loads:?}"
            );
        }
    }
    for (tie, hand) in shared.iter().zip(hand) {
        near(number(&tie["tension"]["force"]), hand, 1e-9);
        near(
            number(&tie["tension"]["utilization"]),
            hand / (0.9 * 4.0 * 71e-6 * 420e6),
            1e-9,
        );
    }
}

/// `responseSpectrum` with a flat spectrum in some directions, and one combination with the loads of
/// `case`. All the mass moves in the modes asked for or in the residual.
fn shaken(
    input: &mut Value,
    masses: &[(&Value, &str, f64)],
    modes: usize,
    directions: &[([f64; 3], f64)],
    (method, secondary): (&str, Option<f64>),
    case: &str,
) {
    let masses = masses.iter().enumerate().map(|(i, (node, dof, mass))| {
        json!({"id": format!("m{i}"), "node": node, "values": [{"dof": dof, "value": mass}]})
    });
    input["model"]["masses"] = masses.collect();
    input["combinations"] = json!([]);
    for wall in input["masonry_design"]["walls"].as_array_mut().unwrap() {
        wall["strength"] = json!(["earthquake"]);
    }
    let all = directions.iter().map(|(direction, acceleration)| {
        json!({"direction": direction, "residual_acceleration": acceleration,
            "spectra": [{"pairs": [[0.0, acceleration], [9.0, acceleration]], "damping": 0.05,
                "units": "periodSecondsAccelerationMetersPerSecondSquared",
                "interpolation": "linear", "extrapolation": "error"}]})
    });
    let mut options = json!({"mode_count": modes, "mass_kind": "lumped",
        "modal_combination": "cqc", "directional_combination": method,
        "directional_factors": vec![1.0; directions.len()],
        "directions": all.collect::<Vec<_>>(),
        "combinations": [{"id": "earthquake", "static_loads": [{"case": case, "factor": 1.0}],
            "spectrum_factor": 1.0}]});
    if let Some(secondary) = secondary {
        options["secondary_factor"] = json!(secondary);
    }
    input["analyses"] = json!([{"method": "responseSpectrum", "options": options}]);
}

/// With one mass in one direction the earthquake is a force of either sign on it, so the largest
/// forces are those of two static cases.
#[test]
fn a_spectrum_gives_the_forces_of_its_worst_sense() {
    let (mass, acceleration) = (60e3, 3.0);
    for (dof, direction) in [("Ux", [1.0, 0.0, 0.0]), ("Uy", [0.0, 1.0, 0.0])] {
        let mut input = parse(SHARED);
        input["masonry_design"]["shared_ties_detail"] = json!(true);
        let corner = list(&input["model"]["nodes"])
            .iter()
            .find(|n| {
                let at = list(&n["coordinates"]).iter().map(number);
                at.eq([0.0, 0.0, HEIGHT])
            })
            .unwrap()["id"]
            .clone();
        input["cases"][1]["loads"] = json!([{"node": corner, "values": [
            {"dof": dof, "value": mass * acceleration}]}]);
        for wall in input["masonry_design"]["walls"].as_array_mut().unwrap() {
            wall["strength"] = json!(["G+E", "G-E"]);
        }
        let real = solved(&input);
        let one = [(direction, acceleration)];
        let masses = [(&corner, dof, mass)];
        shaken(&mut input, &masses, 1, &one, ("srss", None), "G");
        let found = solved(&input);
        let of = |document: &Value| document["masonry_design"]["shared_ties"].clone();
        let (real, found) = (of(&real), of(&found));
        assert_eq!(list(&real).len(), 2);
        for (real, found) in list(&real).iter().zip(list(&found)) {
            for (key, side) in [("tension", "maximum"), ("compression", "minimum")] {
                let (real, own) = (number(&real[key]["force"]), &found[key]);
                assert_eq!(own["side"], side);
                near(number(&own["force"]), real, 1e-9);
                assert!(number(&own["seismic"]) > 0.0);
                let walls: f64 = list(&own["walls"]).iter().map(number).sum();
                near(walls + number(&own["bars"]), real, 1e-9);
                assert_eq!(found["cases"][0][key], *own);
            }
        }
    }
}

/// Two walls that stand alone, each with a mass of its own at the top: a mode for each of them.
///
/// By hand, its push is `V = m d S`, and both pull the tie with `a = V h / b`. The modes add as
/// `a² + b² + 2 ρ a b`, so the sense of the earthquake, which puts a sign on `a b`, counts.
#[test]
fn a_spectrum_adds_the_walls_of_a_tie_mode_by_mode() {
    let (height, loads, acceleration) = (2.8, [50e3, 35e3], 5.0);
    let solve = |masses: [f64; 2], directions: &[([f64; 3], f64)], method| {
        let still = |load: f64| [[0.0, 0.0, load]];
        let mut input = standing(&[
            ([2.0, 0.0, 0.0], height, [1.0, 0.0], &still(-loads[0])),
            ([0.0, 1.5, 0.0], height, [0.0, 1.0], &still(-loads[1])),
            ([0.0, 0.0, 0.0], height, [1.0, 0.0], &still(6e3)),
        ]);
        input["masonry_design"]["walls"] = json!([
            with_ties(
                json!({"id": "A", "member": 1}),
                4.0,
                &[(-2.0, "corner"), (2.0, "")]
            ),
            with_ties(
                json!({"id": "B", "member": 2}),
                3.0,
                &[(-1.5, "corner"), (1.5, "")]
            ),
        ]);
        let tops = [json!(2), json!(4)];
        let masses = [(&tops[0], "Ux", masses[0]), (&tops[1], "Uy", masses[1])];
        shaken(&mut input, &masses, 2, directions, method, "a");
        solved(&input)
    };
    // Half of each load is on the tie, and the strut lifts its top: see the corner above.
    let rest = (loads[0] + loads[1]) / 2.0 - 6e3;
    let check = |document: &Value, [pulls, pushes]: [f64; 2]| {
        let [pull, push] = whole(document)[0];
        near(pull, pulls - rest, 1e-9);
        near(push, pushes + rest, 1e-9);
        let own = &document["masonry_design"]["shared_ties"][0];
        near(number(&own["tension"]["seismic"]), pulls, 1e-9);
        assert!(own["cases"].is_null());
    };
    let masses = [30e3, 24e3];
    let arms = |[x, y]: [f64; 2]| {
        [
            masses[0] * x * acceleration * height / 4.0,
            masses[1] * y * acceleration * height / 3.0,
        ]
    };
    for (x, y) in [(0.6, 0.8), (0.6, -0.8), (-0.8, 0.6)] {
        let one = [([x, y, 0.0], acceleration)];
        let document = solve(masses, &one, ("srss", None));
        let [a, b] = arms([x, y]);
        // Each mode is one wall, and the correlation is that of both, with the same damping.
        let modes = list(&document["modes"]).iter();
        let w: Vec<f64> = modes.map(|m| number(&m["angular_frequency"])).collect();
        let r = w[0] / w[1];
        let (z, one) = (0.05, 1.0 - r * r);
        let across = 8.0 * z * z * (1.0 + r) * math::powf(r, 1.5);
        let rho = across / (one * one + 4.0 * z * z * r * (1.0 + r) * (1.0 + r));
        assert!(rho > 0.01, "{rho}");
        // At the foot the push is linear. A wall pushed toward the tie does not take its pull from
        // the other one, because its strut changes of diagonal.
        let sum = math::sqrt(a * a + b * b + 2.0 * rho * a * b);
        check(&document, [sum.max(a.abs()).max(b.abs()), sum]);
    }
    // Each direction moves one wall.
    let both = [
        ([1.0, 0.0, 0.0], acceleration),
        ([0.0, 1.0, 0.0], acceleration),
    ];
    let [a, b] = arms([1.0, 1.0]);
    for (method, peak) in [
        (("srss", None), math::sqrt(a * a + b * b)),
        (("percentage", Some(0.3)), (a + 0.3 * b).max(b + 0.3 * a)),
        (("weightedSum", None), a + b),
    ] {
        check(&solve(masses, &both, method), [peak; 2]);
    }
    // The second wall does not crack, and gives nothing.
    let document = solve([masses[0], 2e3], &both, ("srss", None));
    let states = &document["masonry_design"]["shared_ties"][0]["walls"];
    assert!(states[0]["state"] == "diagonal" && states[1]["state"] == "uncracked");
    let [pull, push] = whole(&document)[0];
    near(pull, a - loads[0] / 2.0 + 6e3, 1e-9);
    near(push, a + loads[0] / 2.0 - 6e3, 1e-9);
}

/// The corner of 4 and 3 m, 2.8 m high, with 30 kN on its tie, in four cases: the force of each
/// of them, and not only that of the worst.
#[test]
fn a_shared_tie_has_the_force_of_each_case() {
    let (height, push) = (2.8, [130e3, 110e3]);
    let senses = [[1.0, 1.0], [1.0, -1.0], [-1.0, 1.0]];
    let along = |wall: usize| {
        senses.map(|s| {
            let mut force = [0.0; 3];
            force[wall] = s[wall] * push[wall];
            force
        })
    };
    let bar = [[0.0, 0.0, -30e3]; 3];
    let (a, b) = (along(0), along(1));
    let mut input = standing(&[
        ([2.0, 0.0, 0.0], height, [1.0, 0.0], &a),
        ([0.0, 1.5, 0.0], height, [0.0, 1.0], &b),
        ([0.0, 0.0, 0.0], height, [1.0, 0.0], &bar),
    ]);
    input["combinations"] = json!([{"id": "-X-Y", "terms": [{"case": "a", "factor": -1},
        {"case": "b", "factor": 1}, {"case": "c", "factor": 1}]}]);
    let wall = |id: &str, member: u32, half: f64| {
        let ties = [(-half, "corner"), (half, "")];
        let mut wall = with_ties(json!({"id": id, "member": member}), 2.0 * half, &ties);
        wall["strength"] = json!(["a", "b", "c", "-X-Y"]);
        wall
    };
    input["masonry_design"]["walls"] = json!([wall("A", 1, 2.0), wall("B", 2, 1.5)]);
    let bare = solved(&input)["masonry_design"].clone();
    input["masonry_design"]["shared_ties_detail"] = json!(true);
    let mut document = solved(&input)["masonry_design"].clone();
    let cases = document["shared_ties"][0]["cases"].take();
    document["shared_ties"][0]
        .as_object_mut()
        .unwrap()
        .remove("cases");
    // Asking for them changes nothing else.
    assert_eq!(document, bare);
    let (x, y): (f64, f64) = (130e3 * 0.7, 110e3 * 2.8 / 3.0);
    // A wall that pushes the tie does it at its foot, and at its top only the 30 kN are left.
    let hand: [(&str, f64, f64); 4] = [
        ("a", x + y - 30e3, 30e3),
        ("b", x - 30e3, y + 30e3 - x),
        ("c", y - 30e3, (x + 30e3 - y).max(30e3)),
        ("-X-Y", 0.0, x + y + 30e3),
    ];
    assert_eq!(list(&cases).len(), hand.len());
    for (case, (name, pull, push)) in list(&cases).iter().zip(hand) {
        assert_eq!(case["from"], name);
        for (key, hand) in [("tension", pull), ("compression", push)] {
            assert_eq!(case[key].is_null(), hand == 0.0, "{case}");
            if hand > 0.0 {
                near(number(&case[key]["force"]), hand, 1e-9);
            }
        }
    }
}

/// Above the end of a low wall, the tie only has the other one. That one is a group of one story,
/// without a cut there, and the low wall pulls it up at that height.
#[test]
fn a_tie_has_the_force_of_one_wall_above_the_end_of_the_other() {
    let (low, height) = (1.13, 2.8);
    let mut input = standing(&[
        ([2.0, 0.0, 0.0], low, [1.0, 0.0], &[[0.0, 0.0, 40e3]]),
        (
            [2.0, 0.0, low],
            height - low,
            [1.0, 0.0],
            &[[130e3, 0.0, -60e3]],
        ),
        ([0.0, 1.5, 0.0], low, [0.0, 1.0], &[[0.0, 160e3, -10e3]]),
    ]);
    input["model"]["stories"] = json!([{"id": "P1", "bottom": 0, "top": height}]);
    input["model"]["groups"] = json!([{"id": "A", "members": [1, 2]}]);
    let source = json!({"id": "A", "group": "A", "along": [1, 0, 0], "origin": [2, 0]});
    let mut walls = [
        with_ties(source, 4.0, &[(-2.0, "corner"), (2.0, "")]),
        with_ties(
            json!({"id": "B", "member": 3}),
            3.0,
            &[(-1.5, "corner"), (1.5, "")],
        ),
    ];
    walls.iter_mut().for_each(|w| w["strength"] = json!(["a"]));
    input["masonry_design"]["walls"] = json!(walls);
    assert_eq!(
        list(&solved(&input)["masonry_design"]["shared_ties"]).len(),
        1
    );
    input["masonry_design"]["shared_ties_detail"] = json!(true);
    let document = solved(&input);
    let ties = list(&document["masonry_design"]["shared_ties"]);
    assert_eq!(ties.len(), 2);
    for (tie, (ends, count)) in ties.iter().zip([([0.0, low], 2), ([low, height], 1)]) {
        for (point, z) in list(&tie["ends"]).iter().zip(ends) {
            near(number(&point[2]), z, 1e-9);
        }
        assert_eq!(list(&tie["walls"]).len(), count);
    }
    // 130 · 2.8 / 4 less half of 60 kN, or of the 20 kN that are left below.
    let found = whole(&document);
    near(found[0][0], 91e3 - 10e3 + 160e3 * low / 3.0 - 5e3, 1e-9);
    near(found[1][0], 61e3, 1e-9);
    near(found[1][1], 30e3, 1e-9);
    // The strip that reads that height is only for the design.
    assert!(!document.to_string().contains("masonry_design.walls"));
    assert!(document["cases"][0]["strips"].is_null());
}

#[test]
fn a_wall_cracks_between_its_floors_for_its_shared_tie() {
    // Only the middle of wall A has shear, where its group has no cut and wall B stands beside it.
    let mut input = standing(&[
        ([2.0, 0.0, 0.0], 1.0, [1.0, 0.0], &[[-130e3, 0.0, 0.0]]),
        ([2.0, 0.0, 1.0], 1.0, [1.0, 0.0], &[[130e3, 0.0, 0.0]]),
        ([2.0, 0.0, 2.0], 0.8, [1.0, 0.0], &[[0.0, 0.0, -60e3]]),
        ([0.0, 1.5, 0.0], 1.0, [0.0, 1.0], &[[0.0, 0.0, 0.0]]),
        ([0.0, 1.5, 1.0], 1.0, [0.0, 1.0], &[[0.0, 160e3, -10e3]]),
    ]);
    input["model"]["stories"] = json!([{"id": "P1", "bottom": 0, "top": 2.8}]);
    input["model"]["groups"] = json!([{"id": "A", "members": [1, 2, 3]}]);
    let source = json!({"id": "A", "group": "A", "along": [1, 0, 0], "origin": [2, 0]});
    let mut walls = [
        with_ties(source, 4.0, &[(-2.0, "corner"), (2.0, "")]),
        with_ties(
            json!({"id": "B", "member": 5}),
            3.0,
            &[(-1.5, "corner"), (1.5, "")],
        ),
    ];
    walls.iter_mut().for_each(|w| w["strength"] = json!(["a"]));
    input["masonry_design"]["walls"] = json!(walls);
    input["masonry_design"]["shared_ties_detail"] = json!(true);
    let document = solved(&input);
    assert_eq!(wall(&document, "A")["confinement"]["state"], "uncracked");
    let ties = list(&document["masonry_design"]["shared_ties"]);
    assert_eq!(ties.len(), 3);
    for tie in ties {
        assert_eq!(tie["walls"][0]["state"], "diagonal");
    }
    // The moment of 130 kN over 1 m in 4 m, and 1 m of the height of its strut over 2.8 in the same.
    let hand = 130e3 / 4.0 + 130e3 / 4.0 - 30e3 + 160e3 / 3.0 - 5e3;
    near(whole(&document)[1][0], hand, 1e-9);
}

#[test]
fn mistakes_of_a_shared_tie_say_where_they_are() {
    let rejected = |change: &dyn Fn(&mut Value), text: &str| {
        let mut input = parse(SHARED);
        change(&mut input);
        let report = format!("{:?}", engine_api::validate(&input.to_string()));
        assert!(report.contains(text), "{report}");
    };
    // Walls A, B, and C, and the ties of B.
    let wall = |i: usize, change: &'static dyn Fn(&mut Value)| {
        move |d: &mut Value| change(&mut d["masonry_design"]["walls"][i])
    };
    rejected(
        &wall(1, &|w| {
            w["confinement"]["ties"][0]["shared"] = json!("other")
        }),
        "shared tie corner: it needs two walls",
    );
    rejected(
        &wall(1, &|w| {
            w["confinement"]["ties"][1]["shared"] = json!("corner")
        }),
        "wall B: confinement: Duplicate shared tie corner",
    );
    rejected(
        &wall(1, &|w| w["confinement"]["ties"][0]["at"] = json!(-1.4)),
        "shared tie corner: walls A and B put it in different places, 0.100 m apart",
    );
    rejected(
        &wall(1, &|w| w["strength"] = json!(["G+E"])),
        "shared tie corner: walls A and B need the same `strength`",
    );
    rejected(
        &wall(1, &|w| {
            w["confinement"]["ties"][0]["section"] = json!("castillo ancho")
        }),
        "shared tie corner: sections castillo and castillo ancho do not resist the same",
    );
    rejected(
        &|d| d["model"]["strips"][0]["positions"] = json!([0, 0.5]),
        "shared tie corner: strip B needs `positions`",
    );
    let shell = |d: &mut Value| {
        let first = d["model"]["groups"][0]["shells"][0].clone();
        let own = d["model"]["strips"][0]["shells"].as_array_mut().unwrap();
        own.push(first);
    };
    rejected(&shell, "shared tie corner: walls A and B both have element");
}

// ---------------------------------------------------------------- infills that push their frame

const PUSH: &str = include_str!("../fixtures/input/valid/masonry-infill-push.json");

/// Clear panel of 5.60 × 3.25 m in a bay of 6 × 3.5.
const PANEL: [f64; 2] = [5.6, 3.25];
const EA: f64 = 3e9 * 0.06;

fn six(value: &Value) -> [f64; 6] {
    [0, 1, 2, 3, 4, 5].map(|i| number(&value[i]))
}

/// Axial force of a member of two nodes, positive in tension.
fn axial(case: &Value, id: u32) -> f64 {
    number(&named(&case["members"], "id", &json!(id))["stations"][0]["forces_local"][0])
}

fn strut<'a>(case: &'a Value, id: &str) -> (&'a Value, f64) {
    let found = named(&case["struts"], "id", &json!(id));
    (&found["member"], number(&found["force"]))
}

/// The pinned frame of the request: all of the couple goes to the column that is pushed, and
/// all of the shear to one foot, in both senses.
#[test]
fn a_pair_of_halves_is_one_strut() {
    let mut input = parse(PUSH);
    let design = ["concrete_design", "masonry_design"];
    for key in design {
        input.as_object_mut().unwrap().remove(key);
    }
    for member in input["model"]["members"].as_array_mut().unwrap() {
        member["element"] = json!("truss3d.linear");
        member.as_object_mut().unwrap().remove("orientation");
    }
    for section in input["model"]["sections"].as_array_mut().unwrap() {
        let properties = section["properties"].as_array_mut().unwrap();
        properties.retain(|p| p["name"] == "A");
    }
    for support in input["model"]["supports"].as_array_mut().unwrap() {
        support["restrained"] = json!(["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]);
    }
    let node = |id: u32| json!({"id": format!("held {id}"), "node": id, "restrained": ["Uy", "Rx", "Ry", "Rz"]});
    for id in [3, 4] {
        input["model"]["supports"]
            .as_array_mut()
            .unwrap()
            .push(node(id));
    }
    input["cases"] = json!([{"name": "E", "loads": [{"node": 3,
        "values": [{"dof": "Ux", "value": 80e3}]}]}]);
    input["combinations"] = json!([{"id": "-2E", "terms": [{"case": "E", "factor": -2}]}]);
    let document = solved(&input);
    let couple = 80e3 * 3.5 / 6.0;
    let diagonal = 80e3 * math::hypot(6.0, 3.5) / 6.0;
    let check = |case: &Value, pulled: u32, idle: [u32; 2], works: u32, foot: usize, times: f64| {
        near(axial(case, pulled), times * couple, 1e-9);
        for id in idle {
            assert!(axial(case, id).abs() < 1e-6 * couple);
        }
        let (member, force) = strut(case, "bay");
        assert_eq!(*member, works);
        near(force, times * diagonal, 1e-9);
        let across = |i: usize| number(&case["nodes"][i]["reactions"][0]);
        near(across(foot).abs(), times * 80e3, 1e-9);
        assert!(across(1 - foot).abs() < 1e-3);
    };
    check(&document["cases"][0], 1, [2, 4], 5, 1, 1.0);
    check(results(&document, "-2E"), 2, [1, 5], 4, 0, 2.0);
    // Without the pair, each half takes about one half, and the couple is the same.
    input["model"].as_object_mut().unwrap().remove("struts");
    let halves = solved(&input);
    let [pulled, pushed] = [1, 2].map(|id| axial(&halves["cases"][0], id));
    near(pulled - pushed, couple, 1e-9);
    near(pulled, couple / 2.0, 2e-2);
}

/// Two bays with different columns: the frame without diagonals, pushed by the struts at its
/// nodes, has the same displacements and forces, and each strut follows the sway of its bay.
#[test]
fn the_frame_is_in_equilibrium_with_its_struts() {
    let mut input = parse(PUSH);
    for key in ["concrete_design", "masonry_design"] {
        input.as_object_mut().unwrap().remove(key);
    }
    let all = json!(["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]);
    let model = &mut input["model"];
    let add = |model: &mut Value, key: &str, value: Value| {
        model[key].as_array_mut().unwrap().push(value);
    };
    for (id, z) in [(5, 0.0), (6, 3.5)] {
        add(
            model,
            "nodes",
            json!({"id": id, "dim": "D3", "coordinates": [10.0, 0.0, z], "dofs": all}),
        );
    }
    add(
        model,
        "supports",
        json!({"id": "c", "node": 5, "restrained": all}),
    );
    for (id, nodes, section, up) in [
        (6, [5, 6], "40x40", [1, 0, 0]),
        (7, [4, 6], "beam", [0, 0, 1]),
    ] {
        add(
            model,
            "members",
            json!({"id": id, "nodes": nodes, "section": section,
            "law": "concrete", "orientation": up}),
        );
    }
    for (id, nodes) in [(8, [6, 2]), (9, [5, 4])] {
        add(
            model,
            "members",
            json!({"id": id, "nodes": nodes, "section": "half",
            "law": "masonry", "element": "truss3d.linear"}),
        );
    }
    add(model, "struts", json!({"id": "next", "members": [8, 9]}));
    // A diagonal that gets warm has its own change of length besides that of the pair.
    input["cases"][0]["temperature_loads"] =
        json!([{"member": 4, "alpha_per_kelvin": 1e-5, "delta_t_kelvin": 10}]);
    input["load_envelopes"] = json!([{"id": "all", "of": ["G", "E", "G+E", "G-E"], "stations": 5}]);
    let document = solved(&input);
    let coordinates = |id: u32| {
        let node = named(&input["model"]["nodes"], "id", &json!(id));
        [0, 2].map(|i| number(&node["coordinates"][i]))
    };
    let (g, e) = (&input["cases"][0], &input["cases"][1]);
    for (name, factors) in [("G", [1.0, 0.0]), ("E", [0.0, 1.0]), ("G-E", [1.0, -1.0])] {
        let own = list(&document["cases"]).iter().find(|c| c["case"] == name);
        let case = own.unwrap_or_else(|| results(&document, name));
        let mut alone = input.clone();
        let removed = alone.as_object_mut().unwrap();
        removed.remove("load_envelopes");
        alone["model"].as_object_mut().unwrap().remove("struts");
        let members = alone["model"]["members"].as_array_mut().unwrap();
        members.retain(|m| m["section"] != "half");
        let mut loads = Vec::new();
        for (id, pair) in [("bay", [4, 5]), ("next", [8, 9])] {
            let (member, force) = strut(case, id);
            let idle = pair.into_iter().find(|i| *member != *i).unwrap();
            assert!(axial(case, idle).abs() < 1e-9 * force.max(1e3));
            near(-axial(case, member.as_u64().unwrap() as u32), force, 1e-9);
            // E·A of a half over its length, times how much more one shortens than the other.
            let mut change = [0.0; 2];
            for (change, id) in change.iter_mut().zip(pair) {
                let nodes = &named(&input["model"]["members"], "id", &json!(id))["nodes"];
                let [a, b] = [0, 1].map(|i| nodes[i].as_u64().unwrap() as u32);
                let (p, q) = (coordinates(a), coordinates(b));
                let length = math::hypot(q[0] - p[0], q[1] - p[1]);
                let along = [0, 1].map(|i| (q[i] - p[i]) / length);
                let moved = |id: u32| {
                    let node = named(&case["nodes"], "id", &json!(id));
                    along[0] * number(&node["displacements"][0])
                        + along[1] * number(&node["displacements"][2])
                };
                *change = EA * (moved(b) - moved(a)) / length;
                if id == 4 {
                    *change -= factors[0] * EA * 1e-4;
                }
                if *member == id {
                    for (node, sign) in [(a, -1.0), (b, 1.0)] {
                        loads.push(json!({"node": node, "values": [
                            {"dof": "Ux", "value": sign * force * along[0]},
                            {"dof": "Uz", "value": sign * force * along[1]}]}));
                    }
                }
            }
            near((change[0] - change[1]).abs(), force, 1e-8);
        }
        let mut own = g.clone();
        own.as_object_mut().unwrap().remove("temperature_loads");
        alone["cases"] = json!([own, e, {"name": "S", "loads": loads}]);
        alone["combinations"] = json!([{"id": "all", "terms": [
            {"case": "G", "factor": factors[0]}, {"case": "E", "factor": factors[1]},
            {"case": "S", "factor": 1}]}]);
        let alone = solved(&alone);
        let alone = results(&alone, "all");
        let size = 2e5;
        for member in list(&alone["members"]) {
            let same = named(&case["members"], "id", &member["id"]);
            for (a, b) in list(&member["end_forces_local"])
                .iter()
                .zip(list(&same["end_forces_local"]))
            {
                assert!(
                    (number(a) - number(b)).abs() < 1e-8 * size,
                    "{name} {a} {b}"
                );
            }
        }
        for node in list(&alone["nodes"]) {
            let same = named(&case["nodes"], "id", &node["id"]);
            for (a, b) in six(&node["displacements"])
                .into_iter()
                .zip(six(&same["displacements"]))
            {
                assert!((a - b).abs() < 1e-11, "{name} {a} {b}");
            }
        }
    }
    // The cases of the pairs are nowhere, and the envelope takes the corrected forces.
    assert_eq!(list(&document["cases"]).len(), 2);
    let envelope = &document["load_envelopes"][0]["members"][1]["stations"];
    for (at, station) in list(envelope).iter().enumerate() {
        let all = ["G", "E", "G+E", "G-E"].map(|name| {
            let own = list(&document["cases"]).iter().find(|c| c["case"] == name);
            let case = own.unwrap_or_else(|| results(&document, name));
            let rows = list(&case["members"][1]["stations"]);
            let row = rows
                .iter()
                .find(|s| number(&s["position"]) == at as f64 / 4.0);
            number(&row.unwrap()["forces_local"][0])
        });
        let most = all.into_iter().fold(f64::NEG_INFINITY, f64::max);
        let text = station.to_string();
        let found = number(&station["maximum"]["rows"][0][0]);
        assert!((found - most).abs() < 1e-3, "{text} {most}");
    }
}

/// Clear part of a member with both ends fixed and the strut as a load of the analysis, N in
/// global axes: `[Vy, Vz, My, Mz]` at even places from end to end.
fn loaded(
    input: &Value,
    id: u32,
    clear: [f64; 2],
    load: [f64; 2],
    force: [f64; 3],
    count: usize,
) -> Vec<[f64; 4]> {
    let member = named(&input["model"]["members"], "id", &json!(id));
    let ends = [0, 1].map(|i| {
        let node = named(&input["model"]["nodes"], "id", &member["nodes"][i]);
        [0, 1, 2].map(|k| number(&node["coordinates"][k]))
    });
    let sides = [0, 1, 2].map(|k| ends[1][k] - ends[0][k]);
    let length = math::sqrt(sides.iter().map(|s| s * s).sum::<f64>());
    let all = json!(["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]);
    let size = clear[1] - clear[0];
    let node = |id: u32, x: f64| {
        let at = [0, 1, 2].map(|k| ends[0][k] + x / length * sides[k]);
        json!({"id": id, "dim": "D3", "coordinates": at, "dofs": all})
    };
    let mut alone = input.clone();
    for key in ["concrete_design", "masonry_design"] {
        alone.as_object_mut().unwrap().remove(key);
    }
    // The second member, without loads, gives the analysis something to solve.
    let bar = |id: u32, nodes: [u32; 2]| {
        json!({"id": id, "nodes": nodes, "section": member["section"],
            "law": member["law"], "orientation": member["orientation"]})
    };
    alone["model"] = json!({"axes": "Z-up",
        "nodes": [node(1, clear[0]), node(2, clear[1]), node(3, clear[1] + 1.0)],
        "members": [bar(1, [1, 2]), bar(2, [2, 3])],
        "sections": input["model"]["sections"], "laws": input["model"]["laws"], "masses": [],
        "supports": [{"id": "a", "node": 1, "restrained": all},
            {"id": "b", "node": 2, "restrained": all}]});
    let each = force.map(|f| f / (load[1] - load[0]));
    alone["cases"] = json!([{"name": "S", "loads": [], "member_trapezoidal_loads": [{"member": 1,
        "start": (load[0] - clear[0]) / size, "end": (load[1] - clear[0]) / size,
        "force_per_length_start": each, "force_per_length_end": each}]}]);
    alone["combinations"] = json!([]);
    alone["load_envelopes"] = json!([{"id": "e", "of": ["S"], "stations": count}]);
    let found = solved(&alone);
    let stations = list(&found["load_envelopes"][0]["members"][0]["stations"]).iter();
    let row = |s: &Value| [1, 2, 4, 5].map(|i| number(&s["maximum"]["rows"][i][i]));
    stations.map(row).collect()
}

/// Bay at 30° from X, with a column and the beam drawn from the other end and other local axes.
fn turned(input: &mut Value) {
    let (c, s) = (math::cos(PI / 6.0), 0.5);
    for node in input["model"]["nodes"].as_array_mut().unwrap() {
        let x = number(&node["coordinates"][0]);
        node["coordinates"][0] = json!(x * c);
        node["coordinates"][1] = json!(x * s);
    }
    for case in input["cases"].as_array_mut().unwrap() {
        for load in case["loads"].as_array_mut().unwrap() {
            if load["values"][0]["dof"] == "Ux" {
                let value = number(&load["values"][0]["value"]);
                load["values"] = json!([{"dof": "Ux", "value": value * c},
                    {"dof": "Uy", "value": value * s}]);
            }
        }
    }
    let members = input["model"]["members"].as_array_mut().unwrap();
    members[0]["orientation"] = json!([c, s, 0.0]);
    members[1]["orientation"] = json!([-c, -s, 0.0]);
    members[1]["nodes"] = json!([4, 2]);
    members[2]["nodes"] = json!([4, 3]);
    let frame = input["concrete_design"]["infill_pushes"][0]["frame"]
        .as_array_mut()
        .unwrap();
    frame[1]["clear"] = json!([0.25, 3.5]);
}

/// The push on each member is that of the strut, as a load of the analysis, in both senses. The
/// one that leans on the head of a column leans on the foot of the other, and both push outward.
#[test]
fn an_infill_pushes_as_a_load_beside_the_corners() {
    for turn in [false, true] {
        let mut input = parse(PUSH);
        let [mut foot, mut head] = [[0.0, 0.0, 0.0], [6.0, 0.0, 0.0]];
        if turn {
            turned(&mut input);
            (foot, head) = ([0.0; 3], [6.0 * math::cos(PI / 6.0), 3.0, 0.0]);
        }
        let out = [0, 1, 2].map(|k| (head[k] - foot[k]) / 6.0);
        // Steps of 25 mm in the columns and 50 mm in the beam.
        let counts = [141, 141, 121];
        for (check, count) in input["concrete_design"]["members"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(counts)
        {
            check["stations"] = json!({"count": count});
        }
        let document = solved(&input);
        let d = math::hypot(PANEL[0], PANEL[1]);
        let strut_width = 0.8;
        let (tilt, turned_by) = (math::atan2(PANEL[1], PANEL[0]), math::asin(strut_width / d));
        let seats = [
            strut_width / math::cos(tilt - turned_by),
            strut_width / math::sin(tilt + turned_by),
        ];
        // The diagonal that works, and the ends where it leans: the head of column 1 or its foot.
        for (name, works) in [("G+E", 5), ("G-E", 4)] {
            let case = results(&document, name);
            let (member, force) = strut(case, "bay");
            assert_eq!(*member, works);
            let (across, up) = (force * PANEL[0] / d, force * PANEL[1] / d);
            let first = works == 5;
            // Distance from the foot of the columns and from the first column along the beam.
            let column = |top: bool| {
                if top {
                    [3.25 - seats[0], 3.25]
                } else {
                    [0.0, seats[0]]
                }
            };
            let beam = if first {
                [0.2, 0.2 + seats[1]]
            } else {
                [5.8 - seats[1], 5.8]
            };
            let pushes = [
                (
                    1,
                    [0.0, 3.25],
                    column(first),
                    out.map(|c| -c * across),
                    false,
                ),
                (
                    2,
                    [0.0, 3.25],
                    column(!first),
                    out.map(|c| c * across),
                    turn,
                ),
                (3, [0.2, 5.8], beam, [0.0, 0.0, up], turn),
            ];
            for (k, (id, clear, load, force, backward)) in pushes.into_iter().enumerate() {
                let whole = if id == 3 { 6.0 } else { 3.5 };
                let step = whole / (counts[k] - 1) as f64;
                let flip = |[a, b]: [f64; 2]| {
                    if backward {
                        [whole - b, whole - a]
                    } else {
                        [a, b]
                    }
                };
                let (clear, load) = (flip(clear), flip(load));
                let places = ((clear[1] - clear[0]) / step + 1.5) as usize;
                let hand = loaded(&input, id, clear, load, force, places);
                let checks = &document["concrete_members"];
                let record = named(checks, "member", &json!(id));
                let analysis = named(&case["members"], "id", &json!(id));
                let size = math::hypot(force[2], math::hypot(force[0], force[1]));
                for (i, hand) in hand.iter().enumerate() {
                    let at = (clear[0] + i as f64 * step) / whole;
                    let mut own = list(&record["stations"]).iter();
                    let station = own
                        .find(|s| s["from"] == name && (number(&s["position"]) - at).abs() < 1e-9);
                    let station = station.unwrap();
                    let part = &station["infills"][0];
                    assert_eq!(part["id"], "bay");
                    let found = [&part["shear"], &part["moment"]]
                        .map(|v| [number(&v[0]), number(&v[1])])
                        .concat();
                    for (a, b) in found.iter().zip(hand) {
                        assert!((a - b).abs() < 1e-9 * size, "{name} {id} {at}: {a} {b}");
                    }
                    // What the check compares has both, and the shear goes on to the nodes.
                    let mut rows = list(&analysis["stations"]).iter();
                    let same = rows.find(|s| (number(&s["position"]) - at).abs() < 1e-9);
                    let row = six(&same.unwrap()["forces_local"]);
                    let total = [
                        number(&station["shear"]["shear"][0]),
                        number(&station["shear"]["shear"][1]),
                        number(&station["force"][1]),
                        number(&station["force"][2]),
                    ];
                    for (i, k) in [1, 2, 4, 5].into_iter().enumerate() {
                        assert!((total[i] - row[k] - hand[i]).abs() < 1e-9 * size);
                    }
                }
                // Both shears that a member takes add up to its part of the strut.
                let ends = [&hand[0], &hand[hand.len() - 1]];
                let jump = [0, 1].map(|i| ends[0][i] - ends[1][i]);
                near(math::hypot(jump[0], jump[1]), size, 1e-9);
            }
        }
    }
}

/// The numbers of the request: 57.885 kN along the diagonal push 50.06 kN on each column and
/// 29.05 kN on the beam, and capacity design takes the strength of the strut to both sides.
#[test]
fn the_push_has_the_parts_of_the_strut() {
    let mut input = parse(PUSH);
    let masonry_strength = {
        let mut infill = input["masonry_design"]["infills"][0].clone();
        infill["frame"] = json!({"column_length": 3.25, "beam_length": 5.6, "overstrength": 1.0});
        let found = masonry(&input, json!({"infills": [infill]}));
        number(&found["infills"][0]["frame"]["force"])
    };
    input["concrete_design"]["infill_pushes"][0]["overstrength"] =
        json!(57.885e3 / masonry_strength);
    let document = solved(&input);
    for (i, sum) in [
        (0, 50.06e3),
        (1, 50.06e3),
        (2, 57.885e3 * 3.25 / math::hypot(5.6, 3.25)),
    ] {
        let stations = list(&document["concrete_members"][i]["stations"]);
        // None, one sense, and the other one.
        let mut senses = [0; 3];
        let mut ends: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for station in stations.iter().filter(|s| s["from"] == "G+E") {
            let Some(part) = station["infills"].get(0) else {
                senses[0] += 1;
                continue;
            };
            let shear = number(&part["shear"][1]);
            let side = if number(&station["position"]) == 0.0 {
                senses[1] += 1;
                format!("start {}", senses[1])
            } else if number(&station["position"]) == 1.0 {
                senses[2] += 1;
                format!("start {}", senses[2])
            } else {
                continue;
            };
            ends.entry(side).or_default().push(shear);
        }
        assert!(senses[0] > 0 && senses[1] == 2 && senses[2] == 2);
        for shears in ends.values() {
            near((shears[0] - shears[1]).abs(), sum, 1e-4);
        }
        // The heavier end changes with the sense.
        let first = |key: &str| ends[key][0].abs() > ends[key][1].abs();
        assert_ne!(first("start 1"), first("start 2"));
    }
}

/// Hinges at both ends of a column leave the push of a simply supported member.
#[test]
fn capacity_shear_adds_the_push_between_the_hinges() {
    let mut input = parse(PUSH);
    for section in input["concrete_design"]["sections"].as_array_mut().unwrap() {
        section["hinge"] = json!({"crushing": 0.003});
    }
    let sway = json!([{"id": "C1", "members": [1], "axis": "y", "strength": ["G-E"]}]);
    input["concrete_design"]["capacity_shears"] = sway;
    let with = solved(&input);
    let force = strut(results(&with, "G-E"), "bay").1;
    let d = math::hypot(PANEL[0], PANEL[1]);
    let tilt = math::atan2(PANEL[1], PANEL[0]) - math::asin(0.8 / d);
    let seat = 0.8 / math::cos(tilt);
    // It leans on the foot, over the hinge of x = 0.
    let hand = force * PANEL[0] / d * (1.0 - seat / 2.0 / 3.5);
    let found = &with["concrete_capacity_shears"][0];
    assert_eq!(number(&found["position"]), 0.0);
    near(number(&found["loads"]).abs(), hand, 1e-9);
    assert_eq!(found["infills"][0]["id"], "bay");
    let design = input["concrete_design"].as_object_mut();
    design.unwrap().remove("infill_pushes");
    input.as_object_mut().unwrap().remove("masonry_design");
    let without = &solved(&input)["concrete_capacity_shears"][0];
    near(
        number(&found["shear"]).abs() - number(&without["shear"]).abs(),
        hand,
        1e-9,
    );
}

/// With a spectrum the halves stay, the strut is the difference between their extremes, and it
/// leans to both sides. With one mode it is the same frame with its loads and a true strut, but
/// for the columns, which the halves shorten and stretch by the same.
#[test]
fn a_spectrum_pushes_to_both_sides() {
    let mut plane = parse(PUSH);
    for id in [3, 4] {
        let held = json!({"id": format!("held {id}"), "node": id, "restrained": ["Uy"]});
        let supports = plane["model"]["supports"].as_array_mut();
        supports.unwrap().push(held);
    }
    let mut input = plane.clone();
    input["model"].as_object_mut().unwrap().remove("struts");
    let mass = |id: u32, value: f64| {
        let values = ["Ux", "Uy", "Uz"].map(|dof| json!({"dof": dof, "value": value}));
        json!({"id": format!("m{id}"), "node": id, "values": values})
    };
    input["model"]["masses"] = json!([mass(3, 20e3), mass(4, 9e3)]);
    input["combinations"] = json!([]);
    let spectrum = json!([{"pairs": [[0.0, 3.0], [4.0, 3.0]], "damping": 0.05,
        "units": "periodSecondsAccelerationMetersPerSecondSquared",
        "interpolation": "linear", "extrapolation": "error"}]);
    let options = |modes: u32| {
        json!([{"method": "responseSpectrum", "options": {"mode_count": modes,
        "mass_kind": "lumped", "modal_combination": "cqc", "directional_combination": "srss",
        "directional_factors": [1.0], "directions": [{"direction": [1.0, 0.0, 0.0],
            "residual_acceleration": 0.0, "spectra": spectrum}],
        "combinations": [{"id": "S", "static_loads": [{"case": "G", "factor": 1.0}],
            "spectrum_factor": 1.0}]}}])
    };
    input["analyses"] = options(4);
    for check in input["concrete_design"]["members"].as_array_mut().unwrap() {
        check["strength"] = json!(["S"]);
    }
    let document = solved(&input);
    let case = &document["seismic_combinations"][0];
    let range = |id: u32| ["minimum", "maximum"].map(|side| axial(&case[side], id));
    let (a, b) = (range(4), range(5));
    let forces = [b[1] - a[0], a[1] - b[0]];
    let d = math::hypot(PANEL[0], PANEL[1]);
    let record = &document["concrete_members"][0];
    let analysis = |side: &str, x: f64| {
        let member = named(&case[side]["members"], "id", &json!(1));
        let mut rows = list(&member["stations"]).iter();
        let row = rows.find(|s| number(&s["position"]) == x).unwrap();
        number(&row["forces_local"][2])
    };
    // All the pairs of an extreme of the analysis with a sense of the strut are there.
    for side in ["maximum", "minimum"] {
        for (x, toward) in [(0.0, -1.0), (1.0, 1.0)] {
            let own = list(&record["stations"]).iter();
            let own = own.filter(|s| s["side"] == side && number(&s["position"]) == x);
            let own: Vec<_> = own.collect();
            assert_eq!(own.len(), 3);
            let ends = own.iter().filter(|s| !s["infills"].is_null());
            let mut sum: f64 = 0.0;
            for station in ends {
                let part = number(&station["infills"][0]["shear"][1]);
                near(
                    number(&station["shear"]["shear"][1]),
                    analysis(side, x) + part,
                    1e-9,
                );
                // Outward at either end.
                sum = sum.max(part * toward);
            }
            // The near end takes most of the strut that leans there.
            let force = if x == 0.0 { forces[0] } else { forces[1] };
            let whole = force * PANEL[0] / d;
            assert!(sum > 0.9 * whole && sum < whole, "{sum} {whole}");
        }
    }
    let worst = number(&record["stirrups"]["utilization"]);
    let most = list(&record["stations"])
        .iter()
        .map(|s| number(&s["shear"]["stirrups"]));
    near(worst, most.fold(0.0, f64::max), 1e-12);
    // Each mode as a static load, with its sense, in the frame with a true strut.
    input["analyses"] = options(1);
    input["cases"][0] = json!({"name": "G", "loads": []});
    let single = solved(&input);
    let case = &single["seismic_combinations"][0]["maximum"];
    let node = |id: u32| number(&named(&case["nodes"], "id", &json!(id))["displacements"][0]);
    let omega = single["modes"][0]["frequency_hz"].as_f64().unwrap() * 2.0 * PI;
    let force = |id: u32, mass: f64| {
        json!({"node": id, "values":
        [{"dof": "Ux", "value": mass * omega * omega * node(id)}]})
    };
    let mut still = plane;
    still["cases"] = json!([{"name": "G", "loads": [force(3, 20e3), force(4, 9e3)]}]);
    still["combinations"] = json!([{"id": "-G", "terms": [{"case": "G", "factor": -1}]}]);
    for check in still["concrete_design"]["members"].as_array_mut().unwrap() {
        check["strength"] = json!(["G", "-G"]);
    }
    let still = solved(&still);
    for i in 0..3 {
        let most = |d: &Value| {
            let all = list(&d["concrete_members"][i]["stations"]).iter();
            let shears = all.map(|s| number(&s["shear"]["shear"][1]).abs());
            shears.fold(0.0, f64::max)
        };
        let (spectrum, static_one) = (most(&single), most(&still));
        assert!(
            spectrum > 0.98 * static_one && spectrum < 1.1 * static_one,
            "{i}: {spectrum} {static_one}"
        );
    }
}

/// An interior column has an infill at each side, and both push it in the same sense of sway.
#[test]
fn a_column_between_two_infills_takes_both() {
    let mut input = parse(PUSH);
    let all = json!(["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]);
    let model = &mut input["model"];
    let add = |value: &mut Value, more: Value| value.as_array_mut().unwrap().push(more);
    for (id, z) in [(5, 0.0), (6, 3.5)] {
        add(
            &mut model["nodes"],
            json!({"id": id, "dim": "D3", "coordinates": [12.0, 0.0, z], "dofs": all}),
        );
    }
    add(
        &mut model["supports"],
        json!({"id": "c", "node": 5, "restrained": all}),
    );
    add(
        &mut model["members"],
        json!({"id": 6, "nodes": [5, 6], "section": "40x40", "law": "concrete",
            "orientation": [1, 0, 0]}),
    );
    add(
        &mut model["members"],
        json!({"id": 7, "nodes": [4, 6], "section": "beam", "law": "concrete",
            "orientation": [0, 0, 1]}),
    );
    for (id, nodes) in [(8, [2, 6]), (9, [5, 4])] {
        add(
            &mut model["members"],
            json!({"id": id, "nodes": nodes, "section": "half", "law": "masonry",
                "element": "truss3d.linear"}),
        );
    }
    add(
        &mut model["struts"],
        json!({"id": "next", "members": [8, 9]}),
    );
    add(
        &mut input["concrete_design"]["infill_pushes"],
        json!({"id": "next", "infill": "panel", "members": [8, 9], "frame": [
            {"members": [2], "clear": [0, 3.25]}, {"members": [6], "clear": [0, 3.25]}]}),
    );
    let document = solved(&input);
    let case = results(&document, "G+E");
    let d = math::hypot(PANEL[0], PANEL[1]);
    let stations = list(&document["concrete_members"][1]["stations"]);
    let parts = |x: f64| {
        let mut own = stations.iter();
        let own = own.find(|s| s["from"] == "G+E" && number(&s["position"]) == x);
        let infills = &own.unwrap()["infills"];
        ["bay", "next"].map(|id| number(&named(infills, "id", &json!(id))["shear"][1]))
    };
    let (foot, head) = (parts(0.0), parts(1.0));
    for (i, id) in ["bay", "next"].into_iter().enumerate() {
        let whole = strut(case, id).1 * PANEL[0] / d;
        near((foot[i] - head[i]).abs(), whole, 1e-9);
        // The first one leans on the foot, and the next one on the head, with the same sense.
        let (near_end, far) = if i == 0 { (foot, head) } else { (head, foot) };
        assert!(near_end[i] > 0.9 * whole && far[i] < 0.0);
    }
}

#[test]
fn mistakes_of_a_push_or_a_pair_say_where_they_are() {
    let rejected = |change: &dyn Fn(&mut Value), text: &str| {
        let mut input = parse(PUSH);
        change(&mut input);
        let report = format!("{:?}", engine_api::validate(&input.to_string()));
        assert!(report.contains(text), "{report}");
    };
    let push = |change: &'static dyn Fn(&mut Value)| {
        move |d: &mut Value| change(&mut d["concrete_design"]["infill_pushes"][0])
    };
    let place = "concrete_design.infill_pushes bay: ";
    let at = |text: &str| format!("{place}{text}");
    rejected(
        &push(&|p| p["infill"] = json!("other")),
        &at("infill other is missing"),
    );
    rejected(
        &|d| drop(d.as_object_mut().unwrap().remove("masonry_design")),
        &at("it needs `masonry_design`"),
    );
    rejected(
        &push(&|p| p["members"] = json!([4, 1])),
        &at("members 4 and 1 are not the two diagonals"),
    );
    rejected(
        &push(&|p| p["members"] = json!([3])),
        &at("member 3 is not a diagonal"),
    );
    rejected(
        &push(&|p| p["frame"][0]["members"] = json!([5])),
        &at("member 5 does not go along a side"),
    );
    rejected(
        &push(&|p| p["frame"][1]["members"] = json!([1])),
        &at("member 1 goes along the same side"),
    );
    rejected(
        &push(&|p| p["frame"][0]["clear"] = json!([0, 3.6])),
        &at("`clear` of member 1"),
    );
    rejected(
        &push(&|p| p["frame"][0]["clear"] = json!([0.5, 3.25])),
        &at("the infill has 3.250 m along member 1, and only 2.750 m"),
    );
    rejected(
        &|d| d["model"]["members"][0]["release_j"] = json!([false, true, false]),
        &at("member 1 has a hinge at an end"),
    );
    let pair = |change: &'static dyn Fn(&mut Value)| {
        move |d: &mut Value| {
            d.as_object_mut().unwrap().remove("concrete_design");
            d.as_object_mut().unwrap().remove("masonry_design");
            change(d);
        }
    };
    rejected(
        &pair(&|d| d["model"]["struts"][0]["members"] = json!([4, 3])),
        "model.struts bay: members 4 and 3 are not the two diagonals",
    );
    rejected(
        &pair(&|d| d["model"]["members"][3]["section"] = json!("beam")),
        "model.struts bay: its members need the same section",
    );
    rejected(
        &pair(&|d| {
            d["model"]["members"][3]["element"] = json!("frame3d.euler_elastic");
            d["model"]["members"][3]["orientation"] = json!([0, 0, 1]);
        }),
        "model.struts bay: member 4 needs the element truss3d.linear",
    );
    rejected(
        &pair(&|d| d["options"] = json!({})),
        "`model.struts` is experimental",
    );
    rejected(
        &pair(&|d| {
            d["analyses"] = json!([{"method": "pDeltaCombinations",
                "options": {"tolerance": 1e-8, "max_iterations": 20}}])
        }),
        "`model.struts` needs linearStatic",
    );
}
