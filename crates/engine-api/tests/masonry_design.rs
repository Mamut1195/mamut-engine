//! `masonry_design` against equilibrium by hand, and against `masonry` with the forces copied
//! from the results; see `provenance/ENG-MPO-002.md`.
use engine_api::{run, CancelToken, Status};
use engine_core::math;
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
