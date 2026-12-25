//! `tanks`, `silos`, and `gravityDams` against forces worked by hand; see
//! `provenance/ENG-HYD-001.md`.
use engine_api::{run, validate, CancelToken, Results, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};

const WATER: f64 = 9.81e3;

fn fixture(name: &str) -> Value {
    let text = match name {
        "tanks" => include_str!("../fixtures/input/valid/tanks.json"),
        "silos" => include_str!("../fixtures/input/valid/silos.json"),
        _ => include_str!("../fixtures/input/valid/gravity-dams.json"),
    };
    serde_json::from_str(text).unwrap()
}

fn document(method: &str, options: &Value) -> Value {
    let mut input = fixture("tanks");
    input["analyses"] = json!([{"method": method, "options": options}]);
    input
}

fn outcome(input: &Value, status: Status) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, status, "{}", outcome.document);
    serde_json::from_str(&outcome.document).unwrap()
}

fn solve(method: &str, options: &Value) -> Value {
    outcome(&document(method, options), Status::Ok)
}

/// `run` and `validate` reject it with the same code and the same words.
fn rejected(method: &str, options: &Value, code: &str, words: &str) {
    let input = document(method, options);
    let found = outcome(&input, Status::Invalid);
    let report = validate(&input.to_string()).unwrap();
    assert_eq!(report[0].code, code, "{report:?}");
    for text in [report[0].cause.clone(), found.to_string()] {
        assert!(text.contains(words), "{text}\nhas no\n{words}");
    }
}

/// Changes one field of some options and expects the error.
fn bad(method: &str, options: &Value, path: &str, value: Value, code: &str, words: &str) {
    let mut options = options.clone();
    *options.pointer_mut(path).unwrap() = value;
    rejected(method, &options, code, words);
}

fn near(actual: &Value, expected: f64, tolerance: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1.0),
        "{actual} is not {expected}"
    );
}

fn close(actual: &Value, expected: f64) {
    near(actual, expected, 1e-9);
}

fn typed(input: Value, units: UnitSystem) -> Results {
    let mut s = Structure::space().with_units(units);
    s.allow_experimental();
    s.run(input["analyses"][0].clone()).unwrap()
}

/// A wall of 40 m on a fixed base: near it, the edge effect of a wall without end.
fn wall() -> Value {
    json!({"walls": [{"id": "W", "radius": 10, "height": 40, "young": 30e9, "poisson": 0.2,
        "thickness": 0.3, "base": "fixed",
        "loads": [{"id": "water", "liquid": {"unit_weight": WATER}},
            {"id": "ring", "pressures": [{"top": 0, "bottom": 40, "at_top": -2e3, "at_bottom": -2e3}]}],
        "cases": [{"id": "ring", "factors": [{"load": "ring", "factor": 1}]},
            {"id": "both", "factors": [{"load": "water", "factor": 1.4}, {"load": "ring", "factor": 0.5}]}],
        "stations": 5}]})
}

#[test]
fn wall_with_its_ring_force_and_the_moment_of_its_foot() {
    let found = solve("tanks", &wall());
    let w = &found["tank_walls"][0];
    // Far from both ends the rings take all the pressure.
    let middle = &w["cases"][1]["stations"][2];
    let p = 1.4 * WATER * 20.0 - 1e3;
    close(&middle["depth"], 20.0);
    close(&middle["pressure"], p);
    near(&middle["hoop"], p * 10.0, 1e-6);
    let free = p * 100.0 / (30e9 * 0.3);
    let moved = middle["displacement"].as_f64().unwrap();
    near(&json!(moved / free), 1.0, 1e-6);
    // The foot of a long wall, whose free displacement is a + b·z with z up from it.
    let beta = math::sqrt(math::sqrt(3.0 * 0.96)) / math::sqrt(3.0);
    let stiffness = 30e9 * 0.027 / (12.0 * 0.96);
    let shell = 100.0 / (30e9 * 0.3);
    let (a, b) = ((1.4 * WATER * 40.0 - 1e3) * shell, -1.4 * WATER * shell);
    let moment = 2.0 * beta * stiffness * (beta * a + b);
    let foot = &w["cases"][1]["stations"][4];
    // It stretches the inner face, as the water pushes a wall that cannot move there.
    near(&foot["moment"], -moment, 1e-6);
    near(&foot["hoop_moment"], -0.2 * moment, 1e-6);
    let shear = 2.0 * beta * beta * stiffness * (2.0 * beta * a + b);
    near(&json!(foot["shear"].as_f64().unwrap().abs()), shear, 1e-6);
    assert_eq!(w["inner_moment"]["from"], "both");
    near(&w["inner_moment"]["value"], -moment, 1e-6);
    close(&w["inner_moment"]["depth"], 40.0);
    // Between two stations, and above the ring force of the last one.
    let hoop = &w["hoop_tension"];
    let depth = hoop["depth"].as_f64().unwrap();
    assert!(depth > 30.0 && depth < 40.0, "{hoop}");
    assert!(hoop["value"].as_f64() > w["cases"][1]["stations"][3]["hoop"].as_f64());
    assert_eq!(w["hoop_compression"]["from"], "ring");
}

#[test]
fn cells_and_flotation() {
    let options = json!({
        "cells": [{"id": "C", "along_x": [4, 5], "along_y": [3], "height": 4, "unit_weight": WATER,
            "outside": [{"top": 0, "bottom": 4, "at_top": 0, "at_bottom": 20e3}],
            "fillings": [{"id": "first", "arrangement": "alternate", "depth": 3, "outside": false},
                {"id": "second", "arrangement": "alternate_other", "depth": 2, "outside": true}]}],
        "flotation": [{"id": "F", "area": 50, "water_unit_weight": WATER, "resistance_factor": 0.9,
            "states": [{"id": "low", "weight": 1e6, "head": 1}, {"id": "high", "weight": 1.2e6, "head": 1.8}]}]});
    let found = solve("tanks", &options);
    let tank = &found["tank_cells"][0];
    let panels = tank["panels"].as_array().unwrap();
    let side = |cell: [usize; 2], side: &str| {
        let same = |p: &&Value| p["cell"] == json!(cell) && p["side"] == side;
        panels.iter().find(same).unwrap()
    };
    // Between the cells, 3 m of water of the first one, and 2 m the other way.
    let middle = side([1, 1], "max_x");
    assert_eq!(middle["neighbor"], json!([2, 1]));
    close(&middle["outward_force"]["value"], WATER * 4.5);
    close(&middle["outward_moment"]["value"], WATER * 4.5);
    assert_eq!(middle["inward_force"]["from"], "second");
    close(&middle["inward_force"]["value"], WATER * 2.0);
    // Outside: the water alone, and the ground on the empty cell.
    let edge = side([1, 1], "min_x");
    close(&edge["span"], 3.0);
    close(&edge["outward_force"]["value"], WATER * 4.5);
    close(&edge["inward_force"]["value"], 40e3);
    close(&edge["inward_moment"]["value"], 40e3 * 4.0 / 3.0);
    let filling = &tank["fillings"][1];
    close(&filling["weight"], WATER * 2.0 * 15.0);
    assert_eq!(filling["floors"], json!([0.0, 2.0 * WATER]));
    close(&filling["center"][0], 6.5);
    close(&filling["center"][1], 1.5);

    let f = &found["tank_flotation"][0];
    assert_eq!(f["uplift"]["from"], "high");
    close(&f["uplift"]["demand"], WATER * 90.0);
    close(&f["uplift"]["resisted"], 1.08e6);
    assert_eq!(f["lifting_head"]["from"], "low");
    close(&f["lifting_head"]["value"], 0.9e6 / (WATER * 50.0));
}

#[test]
fn liquid_in_an_earthquake_and_its_tower() {
    let options = json!({
        "liquids": [{"id": "L", "radius": 5, "depth": 4, "density": 1000, "gravity": 9.81,
            "method": "housner", "combine": "srss", "freeboard": 0.5, "stations": 3,
            "motions": [{"id": "a", "impulsive": 3, "convective": [0.5]},
                {"id": "b", "impulsive": 2, "spectrum": [[0, 9], [10, 1]], "vertical": 1.5}]}],
        "elevated": [{"id": "T", "liquid": "L", "structure_mass": 2e5, "structure_height": 16,
            "floor_height": 15, "support_stiffness": 2e7, "combine": "sum",
            "motions": [{"id": "a", "accelerations": [0.5, 4]}]}]});
    let found = solve("tanks", &options);
    let l = &found["tank_liquids"][0];
    let mass = 1000.0 * std::f64::consts::PI * 100.0;
    close(&l["mass"], mass);
    let ratio = math::sqrt(3.0) * 5.0 / 4.0;
    let rigid = mass * math::tanh(ratio) / ratio;
    close(&l["impulsive"]["mass"], rigid);
    close(&l["impulsive"]["height_walls"], 1.5);
    let c = &l["convective"][0];
    let value = |v: &Value| v.as_f64().unwrap();
    let (slow, period) = (value(&c["mass"]), value(&c["period"]));
    let stiffness = value(&c["stiffness"]);
    let turns = 2.0 * std::f64::consts::PI / period;
    near(&c["stiffness"], slow * turns * turns, 1e-9);
    let motions = &l["motions"];
    close(&motions[0]["shear"], math::hypot(3.0 * rigid, 0.5 * slow));
    let arm = value(&c["height_walls"]);
    let moment = math::hypot(3.0 * rigid * 1.5, 0.5 * slow * arm);
    close(&motions[0]["moment_walls"], moment);
    // The spectrum is a straight line, and the vertical motion adds only pressure.
    let a = 9.0 - 0.8 * period;
    close(&motions[1]["shear"], math::hypot(2.0 * rigid, a * slow));
    let foot = &motions[1]["wall"][2];
    close(&foot["depth"], 4.0);
    close(&foot["vertical"], 1000.0 * 1.5 * 4.0);
    let parts = math::hypot(value(&foot["impulsive"]), value(&foot["convective"]));
    close(&foot["total"], math::hypot(parts, 6e3));
    let wave = &l["wave"];
    assert_eq!(wave["from"], "b");
    close(&wave["utilization"], value(&wave["value"]) / 0.5);

    // Two masses in series: sum and product of the squares of the frequencies.
    let t = &found["elevated_tanks"][0];
    let square = |i: usize| {
        let turns = 2.0 * std::f64::consts::PI / value(&t["modes"][i]["period"]);
        turns * turns
    };
    let lower = rigid + 2e5;
    let sum = (2e7 + stiffness) / lower + stiffness / slow;
    close(&json!(square(0) + square(1)), sum);
    near(
        &json!(square(0) * square(1)),
        2e7 * stiffness / (lower * slow),
        1e-9,
    );
    let sees = |i: usize| value(&t["modes"][i]["effective_mass"]);
    close(&json!(sees(0) + sees(1)), lower + slow);
    close(&t["shear"]["value"], 0.5 * sees(0) + 4.0 * sees(1));
}

#[test]
fn silo_and_hopper_in_balance() {
    let options = json!({"silos": [{"id": "S", "diameter": 6, "height": 18, "stations": 4,
        "hopper": {"shape": "conical", "half_angle": 0.4, "outlet": 1, "stations": 3},
        "states": [
            {"id": "fill", "unit_weight": 8e3, "wall_friction": 0.4, "lateral_ratio": 0.5,
                "hopper": {"method": "filling", "wall_friction": 0.3}},
            {"id": "empty", "unit_weight": 8e3, "wall_friction": 0.4, "lateral_ratio": 0.5,
                "factors": {"horizontal": 1.2, "friction": 1.1, "vertical": 1},
                "hopper": {"method": "given", "wall_friction": 0.3, "wall_ratio": 1.5}}]}]});
    let found = solve("silos", &options);
    let s = &found["silos"][0];
    let bin = &s["states"][0]["bin"][3];
    let reference = 1.5 / (0.4 * 0.5);
    let stress = 8e3 * reference * (1.0 - math::exp(-18.0 / reference));
    close(&bin["vertical"], stress);
    close(&bin["horizontal"], 0.5 * stress);
    close(&bin["friction"], 0.2 * stress);
    // What the walls do not take goes down.
    close(&bin["wall_force"], (8e3 * 18.0 - stress) * 1.5);
    assert_eq!(s["horizontal"]["from"], "empty");
    close(&s["horizontal"]["value"], 0.6 * stress);
    close(&s["horizontal"]["depth"], 18.0);

    // Walker while it fills: the solid weighs on the outlet as a liquid.
    let hopper = &s["states"][0]["hopper"];
    let tan = math::tan(0.4);
    close(&hopper["wall_ratio"], tan / (tan + 0.3));
    let (outlet, top) = (0.5 / tan, 3.0 / tan);
    let low = &hopper["stations"][0];
    let below = stress + 8e3 * (top - outlet);
    close(&low["height"], outlet);
    near(&low["vertical"], below, 1e-9);
    near(&low["normal"], below * tan / (tan + 0.3), 1e-9);
    let pi = std::f64::consts::PI;
    let weight = 8e3 * pi / 3.0 * (9.0 * top - 0.25 * outlet);
    let walls = stress * pi * 9.0 + weight - below * pi * 0.25;
    near(&low["wall_force"], walls, 1e-9);
    assert_eq!(s["hopper"]["per_length"], false);
    close(&s["hopper"]["top"], top);
}

/// Triangle of 24 × 30 m with the water at its top.
fn triangle() -> Value {
    json!({"dams": [{"id": "D", "profile": [[0, 0], [24, 0], [0, 30]], "unit_weight": 24e3,
        "water_unit_weight": WATER,
        "sections": [{"id": "base", "level": 0, "friction": 0.8, "cohesion": 100e3}],
        "loadings": [{"id": "water", "headwater": 30, "uplift": "none"}],
        "combinations": [{"id": "all", "loading": "water",
            "factors": {"weight": 1, "headwater": 1.1},
            "limits": {"sliding": 1.5, "overturning": 1.2, "compression": 5e6}}]}]})
}

#[test]
fn triangle_against_its_limits() {
    let found = solve("gravityDams", &triangle());
    let d = &found["gravity_dams"][0];
    let s = &d["sections"][0];
    let (normal, push) = (24e3 * 360.0, WATER * 450.0);
    let water = &s["actions"][1];
    assert_eq!(water["action"], "headwater");
    // The actions come without factors.
    close(&water["horizontal"], push);
    close(
        &water["overturning"]
            .as_f64()
            .map_or(json!(0), |m| json!(m.abs())),
        push * 10.0,
    );
    let c = &s["combinations"][0];
    close(&c["normal"], normal);
    close(&c["shear"], 1.1 * push);
    close(&c["moment"], normal * 16.0 - 1.1 * push * 10.0);
    close(&c["compressed"], 24.0);
    let toe = 1.1 * WATER * 27e3 / 576.0;
    close(&c["stresses"][0], 24e3 * 30.0 - toe);
    close(&c["stresses"][1], toe);
    let resisted = (0.8 * normal + 100e3 * 24.0) / 1.5;
    close(&s["sliding"]["demand"], 1.1 * push);
    close(&s["sliding"]["resisted"], resisted);
    close(&s["overturning"]["resisted"], normal * 16.0 / 1.2);
    // The face goes down 0.8 m per metre: its principal stress is along it.
    close(&s["compression"]["stress"], toe * 1.64);
    assert_eq!(s["compression"]["face"], "downstream");
    assert!(s.get("crack").is_none() && s.get("unstable").is_none());
    assert_eq!(d["governs"]["check"], "sliding");
    close(&d["governs"]["utilization"], 1.1 * push / resisted);
}

#[test]
fn a_crack_and_what_nothing_balances() {
    let mut options = triangle();
    options["dams"][0]["loadings"][0]["uplift"] = json!("full");
    let factors = json!({"weight": 1, "headwater": 1, "uplift": 1});
    let limits = json!({"sliding": 1, "overturning": 1, "compression": 5e6, "compressed": 0.8});
    options["dams"][0]["combinations"] =
        json!([{"id": "all", "loading": "water", "factors": factors, "limits": limits}]);
    let found = solve("gravityDams", &options);
    let s = &found["gravity_dams"][0]["sections"][0];
    // The whole pressure as far as the tip and a triangle after it.
    let head = WATER * 30.0;
    let state = |c: f64| {
        let left = 24.0 - c;
        let normal = 24e3 * 360.0 - head * (c + left / 2.0);
        let moment = 24e3 * 360.0 * 16.0
            - WATER * 4500.0
            - head * (c * (24.0 - c / 2.0) + left * left / 3.0);
        (normal, moment)
    };
    let open = |c: f64| 24.0 - 3.0 * state(c).1 / state(c).0 - c;
    let (mut low, mut high) = (0.0, 0.0);
    assert!(open(0.0) > 0.0);
    while open(high) > 0.0 {
        (low, high) = (high, high + 0.01);
    }
    for _ in 0..60 {
        let middle = (low + high) / 2.0;
        *(if open(middle) > 0.0 {
            &mut low
        } else {
            &mut high
        }) = middle;
    }
    let (normal, moment) = state(low);
    assert!(low > 1.0 && low < 20.0, "{low}");
    near(&s["crack"]["length"], low, 1e-7);
    assert_eq!(s["crack"]["face"], "upstream");
    near(&s["crack"]["compressed"], 1.0 - low / 24.0, 1e-7);
    near(&s["crack"]["utilization"], 0.8 / (1.0 - low / 24.0), 1e-7);
    let c = &s["combinations"][0];
    near(&c["normal"], normal, 1e-7);
    near(&c["moment"], moment, 1e-7);
    near(&c["stresses"][1], 2.0 * normal / (24.0 - low), 1e-7);
    near(
        &s["sliding"]["resisted"],
        0.8 * normal + 100e3 * (24.0 - low),
        1e-7,
    );

    // Twice the water turns it over: that governs, without a utilization.
    options["dams"][0]["combinations"][0]["factors"]["headwater"] = json!(4);
    let found = solve("gravityDams", &options);
    let d = &found["gravity_dams"][0];
    assert_eq!(d["sections"][0]["unstable"], json!(["all"]));
    assert_eq!(
        d["governs"],
        json!({"section": "base", "check": "equilibrium", "from": "all"})
    );
}

#[test]
fn units_of_the_results() {
    let si = |name: &str| outcome(&fixture(name), Status::Ok);
    let same = |actual: f64, size: f64, value: &Value| {
        near(&json!(actual * size), value.as_f64().unwrap(), 1e-12);
    };
    let (found, plain) = (
        typed(fixture("tanks"), UnitSystem::KilonewtonMeter),
        si("tanks"),
    );
    let (wall, p) = (&found.tank_walls[0], &plain["tank_walls"][0]);
    let (station, q) = (&wall.cases[0].stations[6], &p["cases"][0]["stations"][6]);
    same(station.pressure, 1e3, &q["pressure"]);
    same(station.hoop, 1e3, &q["hoop"]);
    same(station.moment, 1e3, &q["moment"]);
    same(station.displacement, 1.0, &q["displacement"]);
    let peak = wall.hoop_tension.as_ref().unwrap();
    same(peak.value, 1e3, &p["hoop_tension"]["value"]);
    let panel = found.tank_cells[0].panels[0].outward_moment.as_ref();
    let q = &plain["tank_cells"][0]["panels"][0]["outward_moment"]["value"];
    same(panel.unwrap().value, 1e3, q);
    let lift = found.tank_flotation[0].uplift.as_ref().unwrap();
    same(
        lift.demand,
        1e3,
        &plain["tank_flotation"][0]["uplift"]["demand"],
    );
    let (liquid, q) = (&found.tank_liquids[0], &plain["tank_liquids"][0]);
    same(
        liquid.motions[0].moment_walls,
        1e3,
        &q["motions"][0]["moment_walls"],
    );
    same(
        liquid.motions[1].floor[3].total,
        1e3,
        &q["motions"][1]["floor"][3]["total"],
    );
    let tower = &plain["elevated_tanks"][0];
    same(
        found.elevated_tanks[0].moment.value,
        1e3,
        &tower["moment"]["value"],
    );

    // In N and mm, the force per length of a wedge is not the force of a cone.
    let units = UnitSystem::NewtonMillimeter;
    let (found, plain) = (typed(fixture("silos"), units), si("silos"));
    for (i, size) in [(0, 1.0), (2, 1e3)] {
        let hopper = found.silos[i].hopper.as_ref().unwrap();
        let q = &plain["silos"][i]["hopper"];
        same(hopper.wall_force.value, size, &q["wall_force"]["value"]);
        same(hopper.top, 1e-3, &q["top"]);
    }
    let q = &plain["silos"][3]["horizontal"]["value"];
    same(found.silos[3].horizontal.value, 1e6, q);
    let (found, plain) = (typed(fixture("dams"), units), si("dams"));
    let (section, q) = (
        &found.gravity_dams[0].sections[0],
        &plain["gravity_dams"][0]["sections"][0],
    );
    same(
        section.combinations[0].normal,
        1e3,
        &q["combinations"][0]["normal"],
    );
    same(
        section.combinations[0].moment,
        1.0,
        &q["combinations"][0]["moment"],
    );
    let stress = section.compression.as_ref().unwrap().stress;
    same(stress, 1e6, &q["compression"]["stress"]);
}

#[test]
fn errors_name_the_object_and_the_field() {
    let (lost, shape) = ("ENG-E-0003", "ENG-E-0010");
    let t = &fixture("tanks")["analyses"][0]["options"];
    let hinged = json!("hinged");
    for (path, value, code, words) in [
        (
            "/walls/1/base",
            hinged,
            shape,
            "wall tapered: `base_stiffness`",
        ),
        (
            "/walls/0/cases/0/factors/0/load",
            json!("wind"),
            lost,
            "wall reservoir: case full: load wind is missing",
        ),
        (
            "/walls/0/cases/2/factors",
            json!([{"load": "water", "factor": 1}]),
            shape,
            "wall reservoir: no case has the load sun",
        ),
        (
            "/cells/0/fillings/0/arrangement",
            json!("empty"),
            shape,
            "cells plant: filling full: it needs `arrangement` with `depth`",
        ),
        (
            "/flotation/0/states/0/weight",
            json!(0),
            shape,
            "state built: `weight`",
        ),
        (
            "/liquids/0/motions/0/convective",
            json!([1, 2]),
            shape,
            "motion x: `convective`",
        ),
        (
            "/liquids/0/motions/1/spectrum",
            json!([[0, 1], [0.5, 1]]),
            "",
            "liquid pool: motion both: spectrum at the period",
        ),
        (
            "/elevated/0/liquid",
            json!("sea"),
            lost,
            "elevated tower: liquid sea is missing",
        ),
    ] {
        if code.is_empty() {
            let mut options = t.clone();
            *options.pointer_mut(path).unwrap() = value;
            let report = validate(&document("tanks", &options).to_string()).unwrap();
            assert!(report[0].cause.contains(words), "{report:?}");
            continue;
        }
        bad("tanks", t, path, value, code, words);
    }
    rejected("tanks", &json!({}), shape, "at least one of `walls`");
    let s = &fixture("silos")["analyses"][0]["options"];
    for (path, value, words) in [
        (
            "/silos/0/hopper/shape",
            json!("wedge"),
            "silo grain: state fill: hopper: conical needs",
        ),
        (
            "/silos/0/hopper/outlet",
            json!(9),
            "`outlet` must be positive and below",
        ),
        ("/silos/0/hopper/half_angle", json!(1.4), "too flat"),
        ("/silos/3/stations", json!(2000), "silo star: `stations`"),
    ] {
        bad("silos", s, path, value, shape, words);
    }
    let d = &triangle();
    for (path, value, code, words) in [
        (
            "/dams/0/combinations/0/factors",
            json!({"weight": 1}),
            lost,
            "dam D: combination all: it has no factor `headwater`, and loading water has",
        ),
        (
            "/dams/0/combinations/0/loading",
            json!("x"),
            lost,
            "combination all: loading x",
        ),
        (
            "/dams/0/combinations/0/limits/sliding",
            json!(0),
            shape,
            "combination all: limits: `sliding`",
        ),
        (
            "/dams/0/sections/0/level",
            json!(31),
            shape,
            "dam D: section base: ",
        ),
        (
            "/dams/0/loadings/0",
            json!({"id": "water", "headwater": 30, "uplift": "none", "earthquake": {"concrete": 0.1,
                "reservoir": {"coefficient": 0.1, "bottom": 0, "method": "zangar"}}}),
            lost,
            "no factor `inertia`",
        ),
    ] {
        bad("gravityDams", d, path, value, code, words);
    }
    // They need the opt-in and no structure.
    for name in ["tanks", "silos", "dams"] {
        let mut input = fixture(name);
        input["options"]["allow_experimental"] = json!(false);
        outcome(&input, Status::Invalid);
        let mut input = fixture(name);
        input["cases"] = json!([{"name": "G", "loads": []}]);
        let text = outcome(&input, Status::Invalid).to_string();
        assert!(text.contains("empty structural model"), "{text}");
    }
}
