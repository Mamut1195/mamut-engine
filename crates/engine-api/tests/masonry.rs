//! `masonry` against forces and strengths worked by hand; see `provenance/ENG-MPO-001.md`.
use engine_api::{run, validate, CancelToken, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/masonry.json");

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

fn solved(options: &Value) -> Value {
    outcome(&document(options), Status::Ok)["masonry"].take()
}

/// `run` and `validate` reject it with the same code and the same words.
fn rejected(options: &Value, code: &str, words: &str) {
    let input = document(options);
    let found = outcome(&input, Status::Invalid);
    assert!(found.get("masonry").is_none());
    let report = validate(&input.to_string()).unwrap();
    assert_eq!(report[0].code, code, "{report:?}");
    for text in [report[0].cause.clone(), found.to_string()] {
        assert!(text.contains(words), "{text}\nhas no\n{words}");
    }
}

#[track_caller]
fn near(actual: &Value, expected: f64, tolerance: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1e-9),
        "{actual} is not {expected}"
    );
}

#[track_caller]
fn close(actual: &Value, expected: f64) {
    near(actual, expected, 1e-9);
}

const E: f64 = 2e9;
const G: f64 = 0.8e9;
const T: f64 = 0.15;
const H: f64 = 2.5;

fn brick() -> Value {
    json!({"id": "brick", "unit_weight": 18e3, "modulus": E, "shear_modulus": G,
        "cohesion": 0.2e6, "friction": 0.4, "tension": 0.15e6, "crushing": 2.5e6,
        "factors": {"sliding": 0.6, "diagonal": 0.7, "toe_crushing": 0.8, "rocking": 0.9,
            "compression": 0.5, "corner": 0.55}})
}

fn wall(id: &str, start: [f64; 2], end: [f64; 2]) -> Value {
    json!({"id": id, "masonry": "brick", "start": start, "end": end, "thickness": T,
        "dead_load": 30e3, "live_load": 8e3})
}

/// One story: walls of 6 m and 3 m along y, 8 m apart, and two along x.
fn house() -> Value {
    json!({"masonries": [brick()], "buildings": [{"id": "house", "floor": "rigid",
        "stories": [{"height": H, "floor_area": 48, "extent": [[0, 0], [8, 6]], "walls": [
            wall("west", [0.0, 0.0], [0.0, 6.0]), wall("east", [8.0, 1.0], [8.0, 4.0]),
            wall("south", [0.0, 0.0], [8.0, 0.0]), wall("north", [0.0, 6.0], [8.0, 6.0])]}],
        "cases": [
            {"id": "still", "dead": 1, "live": 1, "lateral": [{"force": [0, 0], "at": [4, 3]}]},
            {"id": "quake", "dead": 0.9, "live": 0.25,
                "lateral": [{"force": [0, 90e3], "at": [4.5, 3]}]}]}]})
}

fn stiffness(length: f64) -> f64 {
    let inertia = T * length * length * length / 12.0;
    1.0 / (H * H * H / (3.0 * E * inertia) + H / (G * T * length * 5.0 / 6.0))
}

/// Strengths of a cantilever of the brick with their factors: sliding, diagonal, toe, rocking.
fn by_hand(length: f64, top: f64, weight: f64) -> [f64; 4] {
    let n = top + weight;
    let area = length * T;
    // Shear that the length left in compression holds, by halving.
    let slides = |v: f64| {
        let e = v * H / n;
        let left = if e <= length / 6.0 {
            length
        } else {
            3.0 * (length / 2.0 - e)
        };
        v > 0.2e6 * T * left.max(0.0) + 0.4 * n
    };
    let (mut low, mut high) = (0.0, 0.2e6 * area + n);
    for _ in 0..200 {
        let middle = (low + high) / 2.0;
        if slides(middle) {
            high = middle;
        } else {
            low = middle;
        }
    }
    let mean = (top + weight / 2.0) / area;
    [
        0.6 * low,
        0.7 * area * 0.15e6 / 1.5 * math::sqrt(1.0 + mean / 0.15e6),
        0.8 * n / 2.0 * (length - n / (2.5e6 * T)) / H,
        0.9 * n / 2.0 * length / H,
    ]
}

#[test]
fn rigid_building_by_hand() {
    let found = solved(&house());
    let building = &found["buildings"][0];
    let story = &building["stories"][0];
    let [west, east, along] = [6.0, 3.0, 8.0].map(stiffness);
    close(&story["walls"][1]["stiffness"], east);
    let x = east * 8.0 / (west + east);
    near(&story["center"][0], x, 1e-9);
    close(&story["center"][1], 3.0);
    let turning = west * x * x + east * (8.0 - x) * (8.0 - x) + 2.0 * along * 9.0;
    close(&story["torsional_stiffness"], turning);
    let torque = 90e3 * (4.5 - x);
    close(&story["cases"][1]["torque"], torque);
    close(&story["cases"][1]["displacement"][1], 90e3 / (west + east));
    close(&story["density"][0], 2.0 * 8.0 * T / 48.0);
    close(&story["density"][1], 9.0 * T / 48.0);
    // West: torsion takes shear away, and it is not counted.
    let forces = &story["walls"][0]["forces"][1];
    close(&forces["direct"], 90e3 * west / (west + east));
    close(&forces["torsion"], -west * x * torque / turning);
    assert_eq!(forces["shear"], forces["direct"]);
    // East governs.
    let shear = 90e3 * east / (west + east) + east * (8.0 - x) * torque / turning;
    let forces = &story["walls"][1]["forces"][1];
    close(&forces["shear"], shear);
    close(&forces["moment"], shear * H);
    let (top, weight) = (0.9 * 30e3 + 0.25 * 8e3, 0.9 * 18e3 * T * 3.0 * H);
    close(&forces["compression"][0], top + weight);
    close(&forces["compression"][1], top);
    let pier = &story["walls"][1]["piers"][0];
    let strengths = by_hand(3.0, top, weight);
    let names = ["sliding", "diagonal", "toe_crushing", "rocking"];
    for (name, strength) in names.iter().zip(strengths) {
        near(&pier["modes"][name], strength, 1e-8);
    }
    let least = strengths.iter().copied().fold(f64::INFINITY, f64::min);
    let mode = names[strengths.iter().position(|s| *s == least).unwrap()];
    near(&pier["utilization"], shear / least, 1e-8);
    assert_eq!(pier["from"], "quake");
    let governing = json!({"wall": "east", "pier": 0, "from": "quake", "mode": mode,
        "utilization": pier["utilization"]});
    assert_eq!(story["governing"], governing);
    assert_eq!(building["governing"]["story"], 0);

    // With a flexible floor, the load spreads over 8 m with its resultant at 4.5 m.
    let mut options = house();
    options["buildings"][0]["floor"] = json!("flexible");
    let found = solved(&options);
    let story = &found["buildings"][0]["stories"][0];
    assert!(story.get("center").is_none());
    close(&story["walls"][1]["forces"][1]["shear"], 90e3 * 4.5 / 8.0);
    close(&story["walls"][0]["forces"][1]["shear"], 90e3 * 3.5 / 8.0);
}

/// Two stories of the house, the upper one with half of the load.
fn two_stories() -> Value {
    let mut options = house();
    let building = &mut options["buildings"][0];
    let story = building["stories"][0].clone();
    building["stories"].as_array_mut().unwrap().push(story);
    for case in building["cases"].as_array_mut().unwrap() {
        let mut load = case["lateral"][0].clone();
        load["force"] = json!([0, load["force"][1].as_f64().unwrap() / 2.0]);
        case["lateral"].as_array_mut().unwrap().push(load);
    }
    options
}

#[test]
fn walls_pass_their_load_down_and_a_section_bends_them() {
    let mut options = two_stories();
    let mut design = fixture()["analyses"][0]["options"]["concrete_design"].take();
    let sections = design["sections"].as_array_mut().unwrap();
    sections.retain(|s| s["id"] == "confined-6");
    options["concrete_design"] = design.clone();
    options["buildings"][0]["stories"][0]["walls"][0]["reinforcement"] = json!([
        {"section": "confined-6", "ties": 9e3, "horizontal": 12e3, "dowels": 8e3, "limit": 90e3}]);
    let found = solved(&options);
    let [low, high] = [0, 1].map(|i| &found["buildings"][0]["stories"][i]["walls"][0]);
    let [below, above] = [low, high].map(|w| &w["forces"][1]);
    let value = |v: &Value| v.as_f64().unwrap();
    close(&below["moment_above"], value(&above["moment"]));
    close(
        &below["moment"],
        value(&above["moment"]) + H * value(&below["shear"]),
    );
    let floor = 0.9 * 30e3 + 0.25 * 8e3;
    close(
        &below["compression"][1],
        floor + value(&above["compression"][0]),
    );
    let pier = &low["piers"][0];
    assert!(
        pier["modes"].get("rocking").is_none()
            && high["piers"][0]["modes"].get("flexure").is_none()
    );
    let cracking = value(&pier["cracking"]);
    close(
        &pier["modes"]["diagonal"],
        0.7 * (cracking + 21e3).min(90e3),
    );
    // The moment of that shear is what `concreteSections` gives to the same section.
    let span = value(&below["moment"]) / value(&below["shear"]);
    let moment = value(&pier["modes"]["flexure"]) * span;
    let mut alone = design;
    alone["sections"][0]["strength"]["demands"] =
        json!([{"id": "d", "force": [-value(&pier["compression"][0]), 0, moment]}]);
    let mut input = document(&alone);
    input["analyses"][0]["method"] = json!("concreteSections");
    let section = outcome(&input, Status::Ok);
    let demand = &section["concrete_sections"][0]["strength"]["demands"][0];
    near(&demand["utilization"], 1.0, 1e-6);
}

/// A wall that the load lifts has nothing left, and says so without a number.
#[test]
fn lifted_pier_has_no_utilization() {
    let mut options = two_stories();
    let building = &mut options["buildings"][0];
    for story in building["stories"].as_array_mut().unwrap() {
        story["walls"][1]["openings"] = json!([{"from": 0.6, "to": 2.4, "head": 2.2}]);
        story["walls"][1]["dead_load"] = json!(0);
        story["walls"][1]["live_load"] = json!(0);
    }
    building["cases"][1]["lateral"][0]["force"] = json!([0, 300e3]);
    let found = solved(&options);
    let building = &found["buildings"][0];
    let governing = &building["governing"];
    assert!(governing.get("utilization").is_none(), "{governing}");
    assert_eq!(
        (&governing["wall"], &governing["from"]),
        (&json!("east"), &json!("quake"))
    );
    let pier = &building["stories"][0]["walls"][1]["piers"][0];
    assert!(pier["compression"][1].as_f64().unwrap() < 0.0);
    assert_eq!(pier["strength"], json!(0.0));
}

/// Everything else, once each, in SI and in kN and m.
#[test]
fn walls_infills_and_facades_by_hand() {
    let square = json!({"left": 0, "right": 0, "bottom": 0, "top": 0});
    let mut masonries = json!([brick()]);
    masonries[0]["factors"]["rocking"] = json!(0.5);
    let options = json!({"masonries": masonries,
        "piers": [{"id": "p", "masonry": "brick", "length": 1, "thickness": T, "height": 3,
            "fixed": true, "demands": [{"id": "a", "compression": 20e3, "shear": 2e3},
                {"id": "b", "compression": 20e3, "weight": 6e3, "shear": 5e3},
                {"id": "c", "compression": 90e3}]}],
        "perforated_walls": [{"id": "w", "masonry": "brick", "length": 5, "height": H,
            "thickness": T, "openings": [{"from": 2, "to": 3, "head": 2.1}],
            "demands": [{"id": "d", "shear": 20e3, "moment": 10e3}]}],
        "infills": [{"id": "i", "masonry": "brick", "length": 4, "height": 3, "thickness": T,
            "compression": 1.2e6, "corner": 9e9, "width_method": "mainstone",
            "column_stiffness": 2e7, "beam_stiffness": 3e7, "column_height": 3.4,
            "frame": {"column_length": 3, "beam_length": 4, "overstrength": 1.25},
            "demands": [{"id": "d", "force": 30e3}]}],
        "arches": [{"id": "a", "masonry": "brick", "span": 3, "thickness": T, "centroid": 0.5,
            "contact": 0.01, "gap": 0, "factor": 0.5,
            "demands": [{"id": "low", "pressure": 1e3}, {"id": "high", "pressure": 2e3}]}],
        "panels": [{"id": "p", "length": 3, "height": 3, "horizontal": 2e3, "vertical": 2e3,
            "sides": square, "factor": 0.9, "demands": [{"id": "d", "pressure": 2.4e3}]}],
        "slender_walls": [{"id": "s", "masonry": "brick", "height": H, "thickness": T,
            "eccentricities": [0, 0.01], "factor": 0.8, "demands": [
                {"id": "gravity", "compression": 50e3},
                {"id": "toward", "compression": 50e3, "pressure": 1e3},
                {"id": "away", "compression": 50e3, "pressure": -1e3}]}],
        "facades": [{"id": "f", "inset": 0, "courses": [
                {"between": [0, 3], "faces": [0, 0.4], "weight": 20e3}],
            "mechanisms": [{"id": "whole", "kind": "overturning", "demand": 0.1,
                    "curve": {"follow": [0.2, 1.5], "points": 3}},
                {"id": "held", "kind": "bending", "height": 1.5}]}]});
    let found = solved(&options);

    // Rocking of a fixed pier: half the length of both compressions, over the height.
    let pier = &found["piers"][0];
    close(
        &pier["demands"][1]["modes"]["rocking"],
        0.5 * (20e3 + 26e3) / 2.0 / 3.0,
    );
    assert_eq!(pier["demands"][1]["mode"], "rocking");
    assert_eq!(pier["worst"]["from"], "b");
    close(&pier["worst"]["utilization"], 5e3 / (0.5 * 46e3 / 6.0));
    assert!(pier["demands"][2].get("utilization").is_none());

    let open = &found["perforated_walls"][0];
    close(&open["solid_stiffness"], stiffness(5.0));
    assert!(open["stiffness"].as_f64().unwrap() < stiffness(5.0));
    let sum = |name: &str| -> f64 {
        let piers = open["demands"][0]["piers"].as_array().unwrap();
        piers.iter().map(|p| p[name].as_f64().unwrap()).sum()
    };
    near(&json!(sum("shear")), 20e3, 1e-9);
    // About the base: both moments and the couple of the piers, at 1 and 4 m.
    let piers = &open["demands"][0]["piers"];
    let couple = piers[1]["compression"].as_f64().unwrap() * 3.0;
    let ends: f64 = [0, 1]
        .map(|i| piers[i]["moments"][0].as_f64().unwrap())
        .iter()
        .sum();
    near(&json!(couple + ends), 20e3 * H + 10e3, 1e-9);

    let strut = &found["infills"][0];
    let lambda = math::powf(E * T * 0.96 / (4.0 * 2e7 * 3.0), 0.25);
    let width = 0.175 * math::powf(lambda * 3.4, -0.4) * 5.0;
    close(&strut["width"], width);
    close(&strut["lateral_stiffness"], E * width * T * 0.64 / 5.0);
    close(&strut["modes"]["compression"], 0.5 * 1.2e6 * width * T);
    close(
        &strut["modes"]["sliding"],
        0.6 * 0.2e6 * 4.0 * T / (0.8 - 0.4 * 0.6),
    );
    let column = &strut["frame"]["column"]["shears"];
    let whole = column[0].as_f64().unwrap() + column[1].as_f64().unwrap();
    // The push is that of the strut without factors.
    let plain = [
        strut["modes"]["compression"].as_f64().unwrap() / 0.5,
        strut["modes"]["sliding"].as_f64().unwrap() / 0.6,
        strut["modes"]["diagonal"].as_f64().unwrap() / 0.7,
    ];
    let force = 1.25 * plain.iter().copied().fold(f64::INFINITY, f64::min);
    close(&strut["frame"]["force"], force);
    near(&json!(whole), 0.8 * force, 1e-9);

    let arch = &found["arches"][0];
    // Half of the wall shortens under 2.5 MPa: r² = 0.14² − 1.5 · 3 · σ/E.
    let rise = math::sqrt(0.14 * 0.14 - 1.5 * 3.0 * 2.5e6 / E);
    close(&arch["thrust"], 25e3);
    close(&arch["pressure"], 0.5 * 8.0 * 25e3 * rise / 9.0);
    assert_eq!(arch["worst"]["from"], "high");

    near(
        &found["panels"][0]["pressure"],
        0.9 * 24.0 * 2e3 / 9.0,
        1e-6,
    );
    close(
        &found["panels"][0]["worst"]["utilization"],
        2.4e3 / found["panels"][0]["pressure"].as_f64().unwrap(),
    );

    let slender = &found["slender_walls"][0]["demands"];
    assert_eq!(slender[0]["mode"], "compression");
    // The wall already leans toward positive, so it resists less pressure that way.
    let [toward, away] = [1, 2].map(|i| slender[i]["pressure"].as_f64().unwrap());
    assert!(toward < away);
    assert!(slender[2]["state"]["eccentricity"].as_f64().unwrap() < 0.0);

    let [whole, held] = [0, 1].map(|i| &found["facades"][0]["mechanisms"][i]);
    close(&whole["multiplier"], 0.4 / 3.0);
    close(&whole["utilization"], 0.1 / (0.4 / 3.0));
    assert_eq!(whole["curve"][2]["multiplier"], json!(0.0));
    // Broken at half its height: the weight rises t and moves h/4.
    close(&held["multiplier"], 4.0 * 0.4 / 3.0);
    assert!(held.get("utilization").is_none());

    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.allow_experimental();
    let given = s.run(document(&options)["analyses"][0].take()).unwrap();
    let kn = given.masonry.unwrap();
    let same = |actual: f64, size: f64, value: &Value| near(value, actual * size, 1e-12);
    same(
        kn.piers[0].demands[1].modes.rocking.unwrap(),
        1e3,
        &pier["demands"][1]["modes"]["rocking"],
    );
    let wall = &kn.perforated_walls[0];
    same(wall.stiffness, 1e3, &open["stiffness"]);
    same(
        wall.demands[0].piers[1].moments[0],
        1e3,
        &piers[1]["moments"][0],
    );
    let infill = &kn.infills[0];
    same(infill.width, 1.0, &strut["width"]);
    same(
        infill.frame.as_ref().unwrap().column.moments[0],
        1e3,
        &strut["frame"]["column"]["moments"][0],
    );
    same(kn.arches[0].pressure, 1e3, &arch["pressure"]);
    same(
        kn.slender_walls[0].compression,
        1e3,
        &found["slender_walls"][0]["compression"],
    );
    let curve = &kn.facades[0].mechanisms[0].curve;
    same(
        curve[2].displacement,
        1.0,
        &whole["curve"][2]["displacement"],
    );
    let given = s.run(document(&house())["analyses"][0].take()).unwrap();
    let plain = solved(&house());
    let (story, plain) = (
        &given.masonry.unwrap().buildings[0].stories[0],
        &plain["buildings"][0]["stories"][0],
    );
    same(
        story.torsional_stiffness.unwrap(),
        1e3,
        &plain["torsional_stiffness"],
    );
    same(
        story.walls[1].forces[1].moment,
        1e3,
        &plain["walls"][1]["forces"][1]["moment"],
    );
    same(
        story.walls[1].piers[0].strength,
        1e3,
        &plain["walls"][1]["piers"][0]["strength"],
    );
}

#[test]
fn errors_name_the_object_and_the_field() {
    let bad = |base: &Value, path: &str, value: Value, code: &str, words: &str| {
        let mut options = base.clone();
        let (parent, key) = path.rsplit_once('/').unwrap();
        let place = options.pointer_mut(parent).unwrap();
        match (place, key.parse::<usize>()) {
            (Value::Array(list), Ok(index)) => list[index] = value,
            (Value::Object(map), _) if value.is_null() => {
                map.remove(key).unwrap();
            }
            (place, _) => place[key] = value,
        }
        rejected(&options, code, words);
    };
    let one = house();
    let house_bad = |path: &str, value, code, words| bad(&one, path, value, code, words);
    house_bad(
        "/masonries/0/cohesion",
        Value::Null,
        "ENG-E-0003",
        "building house: story 0, wall west: masonry brick needs `cohesion`",
    );
    house_bad(
        "/masonries/0/factors/rocking",
        Value::Null,
        "ENG-E-0003",
        "`factors.rocking`",
    );
    house_bad(
        "/masonries/0/shear_modulus",
        Value::Null,
        "ENG-E-0003",
        "`shear_modulus`",
    );
    house_bad(
        "/masonries/0/tension",
        json!(0),
        "ENG-E-0010",
        "masonry brick: `tension` must be",
    );
    house_bad(
        "/masonries/0/shape_factor",
        json!(0.8),
        "ENG-E-0010",
        "at least 1",
    );
    house_bad(
        "/buildings/0/cases/1/live",
        Value::Null,
        "ENG-E-0003",
        "case quake: it needs `live`",
    );
    house_bad(
        "/buildings/0/cases/1/lateral",
        json!([]),
        "ENG-E-0010",
        "each of the 1 stories",
    );
    house_bad(
        "/buildings/0/stories/0/walls/1/id",
        json!("west"),
        "ENG-E-0002",
        "wall in story 0",
    );
    house_bad(
        "/buildings/0/stories/0/walls/1/masonry",
        json!("stone"),
        "ENG-E-0003",
        "masonry stone is missing",
    );
    house_bad(
        "/buildings/0/stories/0/walls/1/end",
        json!([8, 1]),
        "ENG-E-0010",
        "wall east",
    );
    house_bad(
        "/buildings/0/stories/0/walls/1/reinforcement",
        json!([{"section": "tie"}]),
        "ENG-E-0003",
        "section tie is missing",
    );
    house_bad(
        "/buildings/0/stories/0/walls/1/openings",
        json!([{"from": 1, "to": 4, "head": 2}]),
        "ENG-E-0010",
        "wall east: Openings go in order",
    );
    let two = two_stories();
    bad(
        &two,
        "/buildings/0/stories/1/walls/1/id",
        json!("other"),
        "ENG-E-0010",
        "story 1, wall other: No wall below carries it",
    );
    bad(
        &two,
        "/buildings/0/stories/0/walls/1/carries",
        json!(["attic"]),
        "ENG-E-0003",
        "it carries wall attic",
    );
    let mut flexible = house();
    flexible["buildings"][0]["floor"] = json!("flexible");
    bad(
        &flexible,
        "/buildings/0/stories/0/extent",
        Value::Null,
        "ENG-E-0010",
        "needs the extent",
    );
    bad(
        &flexible,
        "/buildings/0/stories/0/walls/1/end",
        json!([9, 4]),
        "ENG-E-0010",
        "along x or along y",
    );
    let all = fixture()["analyses"][0]["options"].take();
    let all_bad = |path: &str, value, code, words| bad(&all, path, value, code, words);
    all_bad(
        "/piers/0/shear_span",
        Value::Null,
        "ENG-E-0010",
        "pier cantilever: it needs one of `fixed` and `shear_span`",
    );
    all_bad(
        "/piers/1/length",
        json!(3),
        "ENG-E-0010",
        "its section is 4.000 m long",
    );
    all_bad(
        "/arches/0/contact",
        Value::Null,
        "ENG-E-0010",
        "arch panel: it needs one of",
    );
    all_bad(
        "/infills/0/column_height",
        Value::Null,
        "ENG-E-0003",
        "needs `column_height`",
    );
    all_bad(
        "/facades/0/mechanisms/1/height",
        json!(9),
        "ENG-E-0010",
        "facade church: mechanism upper",
    );
    all_bad(
        "/panels/0/sides",
        json!({}),
        "ENG-E-0010",
        "at least one side",
    );
    all_bad(
        "/slender_walls/0/eccentricities",
        json!([0, 0.08]),
        "ENG-E-0010",
        "leaves the wall",
    );
    rejected(&json!({}), "ENG-E-0010", "it needs `buildings`");
}

#[test]
fn the_fixture_gives_the_worst_of_every_wall() {
    let found = outcome(&fixture(), Status::Ok);
    let house = &found["masonry"]["buildings"][0];
    let mut worst: f64 = 0.0;
    for story in house["stories"].as_array().unwrap() {
        for wall in story["walls"].as_array().unwrap() {
            for pier in wall["piers"].as_array().unwrap() {
                worst = worst.max(pier["utilization"].as_f64().unwrap());
            }
        }
    }
    assert_eq!(house["governing"]["utilization"], json!(worst));
}
