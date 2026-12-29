//! `solids` against exact solutions; see `provenance/ENG-ELM-014.md`.
use engine_api::{run, validate, CancelToken, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};
use std::f64::consts::PI;

const WATER: f64 = 9810.0;

fn document(options: &Value) -> Value {
    let text = include_str!("../fixtures/input/valid/solids.json");
    let mut input: Value = serde_json::from_str(text).unwrap();
    input["analyses"] = json!([{"method": "solids", "options": options}]);
    input
}

fn solve(options: &Value, status: Status) -> Value {
    let outcome = run(&document(options).to_string(), &CancelToken::new(), |_| {});
    let mut found: Value = serde_json::from_str(&outcome.document).unwrap();
    assert_eq!(outcome.status, status, "{}", found["diagnostics"]);
    if status == Status::Invalid {
        return found["diagnostics"].take();
    }
    found
}

fn near(actual: &Value, expected: f64, tolerance: f64) {
    let actual = actual.as_f64().unwrap();
    let size = expected.abs().max(1e-300);
    assert!(
        (actual - expected).abs() <= tolerance * size,
        "{actual} is not {expected}"
    );
}

/// Rectangle divided into cells, with its four sides as places.
fn rectangle(domain: &str, shape: &str, [w, h]: [f64; 2], divisions: [usize; 2]) -> Value {
    json!({"domain": domain, "blocks": [{"id": "body", "shape": shape, "material": "m",
            "corners": [[0, 0], [w, 0], [w, h], [0, h]], "divisions": divisions}],
        "places": [{"id": "left", "line": [[0, 0], [0, h]]}, {"id": "right", "line": [[w, 0], [w, h]]},
            {"id": "bottom", "line": [[0, 0], [w, 0]]}, {"id": "top", "line": [[0, h], [w, h]]},
            {"id": "corner", "nodes": [0]}]})
}

/// Slice 1 m high of a tube with an inner radius of 1 m and an outer one of 2 m.
fn tube() -> Value {
    json!({
        "mesh": {"domain": "axisymmetric",
            "blocks": [{"id": "wall", "shape": "quad8", "material": "steel",
                "corners": [[1, 0], [2, 0], [2, 1], [1, 1]], "divisions": [16, 1]}],
            "places": [{"id": "inside", "line": [[1, 0], [1, 1]]},
                {"id": "ends", "nodes": [0]}, {"id": "bottom", "line": [[1, 0], [2, 0]]},
                {"id": "top", "line": [[1, 1], [2, 1]]}]},
        "stress": {"materials": [{"id": "steel", "law": "elastic", "modulus": 2e11, "poisson": 0.3}],
            "supports": [{"place": "bottom", "axes": ["y"]}, {"place": "top", "axes": ["y"]}],
            "stages": [{"id": "full", "pressures": [{"place": "inside", "pressure": 1e7}]}],
            "points": true}
    })
}

#[test]
fn a_tube_follows_lame_in_both_unit_systems() {
    let options = tube();
    let found = solve(&options, Status::Ok);
    let stage = &found["solids"]["stages"][0];
    assert_eq!(stage["reached"], 1.0);
    // Lamé, with the ends held: σθ = A + B/r² and σr = A − B/r².
    let (a, b) = (1e7 / 3.0, 4e7 / 3.0);
    let widening = 1.3 / 2e11 * (0.4 * a + b);
    near(&stage["displacements"][0][0], widening, 1e-5);
    let nodes = &stage["stresses"][0];
    assert_eq!(nodes["nodes"][0], 0);
    near(&nodes["stresses"][0][2], a + b, 5e-3);
    // Around the tube, along it, and across its wall: the pressure.
    for (value, expected) in [a + b, 0.6 * a, -1e7].into_iter().enumerate() {
        near(&nodes["principal"][0][value], expected, 2e-2);
    }
    near(&stage["largest_tension"]["stress"], a + b, 5e-3);
    let force = 2.0 * 0.3 * a * PI * 3.0;
    near(&stage["reactions"][1]["force"][1], force, 1e-6);
    assert!(stage["total_reaction"][1].as_f64().unwrap().abs() < 1e-6 * force);
    let error = stage["stress_error"].as_f64().unwrap();
    assert!(error > 0.0 && error < 0.01, "{error}");
    assert!(stage.get("plastic_strains").is_none());
    let points = stage["points"].as_array().unwrap();
    assert_eq!(points.len(), 16 * 9);
    for p in points {
        let r = p["position"][0].as_f64().unwrap();
        near(&p["stress"][2], a + b / (r * r), 2e-3);
    }

    let mut s = Structure::plane().with_units(UnitSystem::KilonewtonMeter);
    s.allow_experimental();
    let same = s
        .run(document(&options)["analyses"][0].take())
        .unwrap()
        .solids
        .unwrap();
    let state = same.stages[0].state.as_ref().unwrap();
    near(
        &stage["displacements"][0][0],
        state.displacements[0][0],
        1e-12,
    );
    near(
        &nodes["stresses"][0][2],
        state.stresses[0].stresses[0][2] * 1e3,
        1e-12,
    );
    near(
        &stage["reactions"][1]["force"][1],
        state.reactions[1].force[1] * 1e3,
        1e-12,
    );
    near(
        &points[0]["stress"][2],
        state.points[0].stress[2] * 1e3,
        1e-12,
    );
    assert_eq!(same.mesh.unwrap().nodes[1], [1.03125, 0.0]);
}

/// Dam of 6 m by 10 m between 8 m and 2 m of water.
fn dam(divisions: [usize; 2]) -> Value {
    let mut mesh = rectangle("plane_strain", "quad4", [6.0, 10.0], divisions);
    let places = mesh["places"].as_array_mut().unwrap();
    places.push(json!({"id": "upstream", "line": [[0, 0], [0, 8]]}));
    places.push(json!({"id": "downstream", "line": [[6, 0], [6, 2]]}));
    json!({"mesh": mesh,
        "seepage": {"materials": [{"id": "m", "conductivity": 1e-5}], "water_unit_weight": WATER,
            "flows": [{"id": "steady", "free_surface": true, "exits": ["right"],
                "heads": [{"place": "upstream", "head": 8}, {"place": "downstream", "head": 2}]}]},
        "stress": {"materials": [{"id": "m", "law": "elastic", "modulus": 5e7, "poisson": 0.3,
                "density": 2000}],
            "supports": [{"place": "bottom", "axes": ["x", "y"]}],
            "stages": [{"id": "dry", "acceleration": [0, -9.81]},
                {"id": "wet", "acceleration": [0, -9.81], "seepage": "steady"}]}})
}

#[test]
fn seepage_through_a_dam_loads_it_without_copying_numbers() {
    let options = dam([12, 20]);
    let found = solve(&options, Status::Ok);
    let flow = &found["solids"]["seepage"][0];
    // Dupuit's discharge is exact for vertical faces.
    let dupuit = 1e-5 * (64.0 - 4.0) / 12.0;
    near(&flow["discharges"][0]["inflow"], dupuit, 0.01);
    assert_eq!(flow["discharges"][2]["place"], "right");
    near(&flow["discharges"][2]["inflow"], -dupuit, 0.01);
    near(&flow["pore_pressures"][0], 8.0 * WATER, 1e-12);
    assert!(flow["free_surface"].as_array().unwrap().len() > 20);
    // The support takes the push of the water on both faces, and the weight.
    let stages = &found["solids"]["stages"];
    let weight = 2000.0 * 9.81 * 60.0;
    near(&stages[0]["total_reaction"][1], weight, 1e-9);
    near(&stages[1]["total_reaction"][1], weight, 1e-9);
    near(
        &stages[1]["total_reaction"][0],
        -0.5 * WATER * (64.0 - 4.0),
        1e-9,
    );

    let mut s = Structure::plane().with_units(UnitSystem::NewtonMillimeter);
    s.allow_experimental();
    let same = s
        .run(document(&options)["analyses"][0].take())
        .unwrap()
        .solids
        .unwrap();
    near(
        &flow["discharges"][0]["inflow"],
        same.seepage[0].discharges[0].inflow * 1e-9,
        1e-12,
    );
    near(
        &flow["pore_pressures"][0],
        same.seepage[0].pore_pressures[0] * 1e6,
        1e-12,
    );

    // Without the push of the water outside, only the seepage force would be left.
    let mut alone = options;
    for head in alone["seepage"]["flows"][0]["heads"]
        .as_array_mut()
        .unwrap()
    {
        head["pushes"] = json!(false);
    }
    let found = solve(&alone, Status::Ok);
    let force = found["solids"]["stages"][1]["total_reaction"][0]
        .as_f64()
        .unwrap();
    assert!(force.abs() < 1e-6 * weight, "{force}");
}

#[test]
fn ground_under_still_water_weighs_what_archimedes_says() {
    // 4 m of ground with its top 3 m under water: every head is 7 m.
    let mut options = dam([2, 8]);
    options["mesh"] = rectangle("plane_strain", "quad8", [2.0, 4.0], [2, 8]);
    options["seepage"]["flows"] = json!([{"id": "steady", "free_surface": false,
        "heads": [{"place": "top", "head": 7}]}]);
    options["stress"]["supports"] = json!([{"place": "bottom", "axes": ["y"]},
        {"place": "left", "axes": ["x"]}, {"place": "right", "axes": ["x"]}]);
    let found = solve(&options, Status::Ok);
    let stress = &found["solids"]["stages"][1]["stresses"][0]["stresses"][0];
    near(&stress[1], -4.0 * (2000.0 * 9.81 - WATER), 1e-9);
}

#[test]
fn heat_follows_its_series_and_a_linear_temperature_leaves_no_stress() {
    // Wall 1 m thick at 20 degrees whose faces fall to 0.
    let mut mesh = rectangle("plane_stress", "quad4", [1.0, 0.1], [20, 1]);
    mesh["thickness"] = json!(1);
    let faces = |left: f64, right: f64| json!([{"place": "left", "temperature": left}, {"place": "right", "temperature": right}]);
    let options = json!({"mesh": mesh,
        "heat": {"materials": [{"id": "m", "conductivity": 2, "capacity": 2e6}],
            "runs": [
                {"id": "cooling", "initial": 20, "temperatures": faces(0.0, 0.0),
                    "intervals": [{"id": "early", "step": 2500, "count": 10},
                        {"id": "late", "step": 5000, "count": 15},
                        {"id": "end", "step": 1e5, "count": 40}]},
                {"id": "steady", "temperatures": faces(10.0, 40.0)}]},
        "stress": {"materials": [{"id": "m", "law": "elastic", "modulus": 3e10, "poisson": 0.2,
                "expansion": 1e-5}],
            "supports": [{"place": "corner", "axes": ["x", "y"]}, {"place": "top_left", "axes": ["x"]}],
            "stages": [{"id": "warm", "temperature": {"run": "steady", "reference": 10}},
                {"id": "even", "temperature": {"change": 30}},
                {"id": "cold", "temperature": {"run": "cooling", "interval": "end", "reference": 20}}]}});
    let mut options = options;
    let places = options["mesh"]["places"].as_array_mut().unwrap();
    places.push(json!({"id": "top_left", "box": [[0, 0.1], [0, 0.1]]}));
    let found = solve(&options, Status::Ok);
    let runs = &found["solids"]["heat"];
    let series = |time: f64| -> f64 {
        let term = |k: usize| {
            let n = (2 * k + 1) as f64;
            let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
            sign / n * math::exp(-n * n * PI * PI * 1e-6 * time)
        };
        80.0 / PI * (0..40).map(term).sum::<f64>()
    };
    for (state, time) in runs[0]["states"]
        .as_array()
        .unwrap()
        .iter()
        .zip([25e3, 1e5])
    {
        near(&state["time"], time, 1e-12);
        near(&state["temperatures"][10], series(time), 3e-3);
    }
    // With steps that are not too short nothing gets hotter than at the start.
    near(&runs[0]["largest"]["temperature"], 20.0, 1e-6);
    near(&runs[1]["states"][0]["temperatures"][10], 25.0, 1e-9);
    let stages = &found["solids"]["stages"];
    // Free to bend: the heat stretches the middle line by α·15 and leaves no stress.
    for row in stages[0]["stresses"][0]["stresses"].as_array().unwrap() {
        for s in row.as_array().unwrap() {
            assert!(
                s.as_f64().unwrap().abs() < 1e-3 * 3e10 * 1e-5 * 30.0,
                "{row}"
            );
        }
    }
    near(&stages[1]["displacements"][20][0], 3e-4, 1e-9);
    near(&stages[2]["displacements"][20][0], -2e-4, 1e-9);
}

/// Block of clay pressed between free sides, which stands a pressure of 2 c.
fn clay() -> Value {
    json!({"mesh": rectangle("plane_strain", "quad4", [1.0, 1.0], [2, 2]),
        "stress": {"materials": [{"id": "m", "law": "mohr_coulomb", "modulus": 1e7, "poisson": 0.3,
                "cohesion": 1e4, "friction_angle": 0, "dilatancy_angle": 0}],
            "supports": [{"place": "bottom", "axes": ["y"]}, {"place": "corner", "axes": ["x"]}],
            "stages": [
                {"id": "half", "pressures": [{"place": "top", "pressure": 1e4}]},
                {"id": "too_much", "pressures": [{"place": "top", "pressure": 3e4}]},
                {"id": "next"},
                {"id": "again", "after": "half", "tractions": [{"place": "top", "traction": [0, -5e3]}]}],
            "strength_reductions": [{"stage": "half", "precision": 0.001}]}})
}

#[test]
fn a_stage_that_collapses_warns_and_its_factor_is_exact() {
    let found = solve(&clay(), Status::Warning);
    assert_eq!(found["diagnostics"][0]["code"], "API-W-STAGE-STOPPED");
    let stages = &found["solids"]["stages"];
    assert_eq!(stages[0]["reached"], 1.0);
    // From 10 to 30 kPa it reaches 20: half of the change.
    near(&stages[1]["reached"], 0.5, 3e-3);
    let stress = &stages[1]["stresses"][0]["stresses"][0];
    near(&stress[1], -2e4, 3e-3);
    let reason = stages[2]["reason"].as_str().unwrap();
    assert!(reason.contains("too_much") && stages[2].get("displacements").is_none());
    near(&stages[3]["stresses"][0]["stresses"][0][1], -5e3, 1e-9);
    let reduction = &found["solids"]["strength_reductions"][0];
    near(&reduction["factor"], 2.0, 2e-3);
    let collapse = reduction["collapse"].as_f64().unwrap();
    assert!((2.0..2.004).contains(&collapse), "{collapse}");
}

#[test]
fn a_mesh_of_nodes_and_cells_in_space() {
    // Column of two materials, one cell each, pulled by 1 kN on every node of the top.
    let level = |z: f64| [[0.0, 0.0, z], [2.0, 0.0, z], [2.0, 1.0, z], [0.0, 1.0, z]];
    let nodes = [level(0.0), level(1.0), level(3.0)].concat();
    let law = |id: &str, modulus: f64| json!({"id": id, "law": "elastic", "modulus": modulus, "poisson": 0});
    let found = solve(
        &json!({"mesh": {"domain": "solid", "nodes": nodes,
                "cells": [{"shape": "hex8", "material": "a", "nodes": [[0, 1, 2, 3, 4, 5, 6, 7]]},
                    {"shape": "hex8", "material": "b", "nodes": [[4, 5, 6, 7, 8, 9, 10, 11]]}],
                "places": [{"id": "base", "box": [[0, 0, 0], [2, 1, 0]]},
                    {"id": "head", "nodes": [8, 9, 10, 11]}]},
            "stress": {"materials": [law("a", 1e9), law("b", 2e9)],
                "supports": [{"place": "base", "axes": ["x", "y", "z"]}],
                "stages": [{"id": "pull", "forces": [{"place": "head", "force": [0, 0, 1000]}]}]}}),
        Status::Ok,
    );
    let stage = &found["solids"]["stages"][0];
    assert!(found["solids"].get("mesh").is_none());
    near(
        &stage["displacements"][11][2],
        2000.0 * (1.0 / 1e9 + 2.0 / 2e9),
        1e-9,
    );
    assert_eq!(
        stage["stresses"][1]["nodes"],
        json!([4, 5, 6, 7, 8, 9, 10, 11])
    );
    near(&stage["stresses"][1]["stresses"][0][2], 2000.0, 1e-9);
}

#[test]
fn mistakes_say_what_to_change() {
    let refused = |options: &Value, words: &str| {
        let found = solve(options, Status::Invalid);
        let report = validate(&document(options).to_string()).unwrap();
        for text in [report[0].cause.clone(), found.to_string()] {
            assert!(text.contains(words), "{text}\nhas no\n{words}");
        }
    };
    let changed = |base: &Value, path: &str, value: Value| {
        let mut options = base.clone();
        let (parent, key) = path.rsplit_once('/').unwrap();
        let parent = options.pointer_mut(parent).unwrap();
        match key.parse::<usize>() {
            Ok(index) => parent[index] = value,
            Err(_) => parent[key] = value,
        }
        options
    };
    let (dam, clay) = (dam([3, 5]), clay());
    for (base, path, value, words) in [
        (
            &dam,
            "/stress/stages/1/seepage",
            json!("stead"),
            "stage wet: flow stead is missing",
        ),
        (
            &dam,
            "/seepage/materials/0/id",
            json!("n"),
            "seepage: material m of the mesh has no data",
        ),
        (
            &dam,
            "/seepage/flows/0/free_surface",
            json!(false),
            "`exits` are only for `free_surface`",
        ),
        (
            &dam,
            "/mesh/places/0/line",
            json!([[1, 1], [1, 1.5]]),
            "place left: no node of the mesh",
        ),
        (
            &dam,
            "/mesh/places/5/line",
            json!([[0, 0], [0, 7]]),
            "ends at (0, 7), between two nodes",
        ),
        (
            &dam,
            "/mesh/blocks/0/divisions",
            json!([300, 200]),
            "the most is 50000",
        ),
        (
            &dam,
            "/mesh/thickness",
            json!(0),
            "Thickness must be greater than zero",
        ),
        (
            &clay,
            "/stress/stages/0/acceleration",
            json!([0, -9.81]),
            "material m needs `density`",
        ),
        (
            &clay,
            "/stress/stages/0/after",
            json!("next"),
            "is not one of those before it",
        ),
        (
            &clay,
            "/stress/stages/0/pressures/0/place",
            json!("corner"),
            "no whole side of an element",
        ),
        (
            &clay,
            "/stress/materials/0/cone",
            json!("compression"),
            "takes no `cone`",
        ),
        (
            &clay,
            "/stress/materials/0/friction_angle",
            json!(30),
            "not in degrees",
        ),
        (
            &clay,
            "/stress/supports/0/axes",
            json!(["z"]),
            "axis z is not x or y",
        ),
        (
            &clay,
            "/stress/stages/0/temperature",
            json!({"run": "a"}),
            "`run` and `reference`",
        ),
        (
            &clay,
            "/stress/strength_reductions/0/stage",
            json!("a"),
            "stage a is missing",
        ),
    ] {
        refused(&changed(base, path, value), words);
    }
    // Free to turn: only the solution finds it out.
    let loose = changed(
        &clay,
        "/stress/supports",
        json!([{"place": "corner", "axes": ["x", "y"]}]),
    );
    let found = solve(&loose, Status::Unstable);
    assert!(found["diagnostics"].to_string().contains("add supports"));
    assert!(found.get("solids").is_none());
}
