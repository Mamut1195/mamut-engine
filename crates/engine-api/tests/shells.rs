//! Walls and slabs through `run`, against solutions derived in `provenance/ENG-ELM-008.md`.
use engine_api::{run, validate, CancelToken, Status};
use engine_core::math;
use serde_json::{json, Value};
use std::f64::consts::PI;

const E: f64 = 3e10;
const NU: f64 = 0.2;
const T: f64 = 0.3;
const SIDES: [f64; 2] = [6.0, 4.0];
const Q: f64 = -10_000.0;
const N: usize = 8;
const GAMMA: f64 = 25_000.0;

/// Simply supported slab of N×N shells. Each one starts its node list at a different
/// corner: with a common `axis` that only changes the order of its results.
fn slab() -> Value {
    let id = |i: usize, j: usize| j * (N + 1) + i + 1;
    let mut nodes = Vec::new();
    let mut supports = Vec::new();
    for j in 0..=N {
        for i in 0..=N {
            let at = |k: usize, side: f64| side * k as f64 / N as f64;
            nodes.push(json!({"id": id(i, j), "dim": "D3",
                "coordinates": [at(i, SIDES[0]), at(j, SIDES[1]), 0],
                "dofs": ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]}));
            // A point of the edge cannot turn along the edge normal.
            let mut held = Vec::new();
            if i % N == 0 {
                held.extend(["Uz", "Rx"]);
            }
            if j % N == 0 {
                held.push("Ry");
                if i % N != 0 {
                    held.push("Uz");
                }
            }
            if (i, j) == (0, 0) {
                held.extend(["Ux", "Uy", "Rz"]);
            }
            if !held.is_empty() {
                supports.push(json!({"id": format!("s{}", id(i, j)), "node": id(i, j),
                    "restrained": held}));
            }
        }
    }
    let mut shells = Vec::new();
    let mut loads = Vec::new();
    let mut weight = Vec::new();
    for j in 0..N {
        for i in 0..N {
            let shell = shells.len() + 1;
            let mut around = [id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)];
            around.rotate_left(shell % 4);
            shells.push(json!({"id": shell, "nodes": around, "thickness": T,
                "law": "concrete", "axis": [1, 0, 0]}));
            loads.push(json!({"shell": shell, "force_per_area": [0, 0, Q]}));
            weight.push(json!({"shell": shell, "force_per_area": [0, 0, -GAMMA * T]}));
        }
    }
    json!({
        "schema": "engine-input/1", "units": "SI",
        "model": {"axes": "Z-up", "nodes": nodes, "members": [], "sections": [],
            "laws": [{"name": "concrete", "parameters": [
                {"name": "E", "value": E}, {"name": "G", "value": E / 2.0 / (1.0 + NU)}]}],
            "supports": supports, "masses": [], "shells": shells},
        "cases": [
            {"name": "live", "loads": [], "surface_loads": loads},
            {"name": "weight", "loads": [], "surface_loads": weight}],
        "combinations": [], "analyses": [{"method": "linearStatic"}], "options": {}
    })
}

/// Cuts in two every shell that `keep` does not want, along either diagonal. The new half has
/// the id of the shell plus 1000, and its loads.
fn cut(model: &mut Value, keep: impl Fn(u64) -> bool) {
    let id = |shell: &Value, key: &str| shell[key].as_u64().unwrap();
    let mut halves = Vec::new();
    for shell in model["model"]["shells"].as_array_mut().unwrap() {
        if !keep(id(shell, "id")) {
            let nodes = shell["nodes"].as_array().unwrap().clone();
            let mut half = shell.clone();
            half["id"] = json!(id(shell, "id") + 1000);
            half["nodes"] = json!([nodes[0], nodes[2], nodes[3]]);
            shell["nodes"] = json!([nodes[0], nodes[1], nodes[2]]);
            halves.push(half);
        }
    }
    let shells = model["model"]["shells"].as_array_mut().unwrap();
    shells.append(&mut halves);
    for case in model["cases"].as_array_mut().unwrap() {
        let loads = case["surface_loads"].as_array_mut().unwrap();
        for mut load in loads.clone() {
            if !keep(id(&load, "shell")) {
                load["shell"] = json!(id(&load, "shell") + 1000);
                loads.push(load);
            }
        }
    }
}

fn solve(model: &Value) -> Value {
    let outcome = run(&model.to_string(), &CancelToken::new(), |_| {});
    assert!(
        matches!(outcome.status, Status::Ok | Status::Warning),
        "{}",
        outcome.document
    );
    serde_json::from_str(&outcome.document).unwrap()
}

/// Double sine series of a plate with shear strain: `[w, Mx, My]` at the center.
fn series() -> [f64; 3] {
    let d = E * T * T * T / 12.0 / (1.0 - NU * NU);
    let shear = 5.0 / 6.0 * E / 2.0 / (1.0 + NU) * T;
    let mut sum = [0.0; 3];
    for m in 0..200 {
        for n in 0..200 {
            let (i, j) = ((2 * m + 1) as f64, (2 * n + 1) as f64);
            let (a, b) = (i * PI / SIDES[0], j * PI / SIDES[1]);
            let k = a * a + b * b;
            let sign = if (m + n) % 2 == 0 { 1.0 } else { -1.0 };
            let p = sign * 16.0 * Q / (PI * PI * i * j);
            sum[0] += p / (d * k * k) * (1.0 + d * k / shear);
            sum[1] += p * (a * a + NU * b * b) / (k * k);
            sum[2] += p * (b * b + NU * a * a) / (k * k);
        }
    }
    sum
}

fn near(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} != {expected}"
    );
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

#[test]
fn slab_matches_the_series_and_combines_linearly() {
    let mut model = slab();
    model["combinations"] = json!([{"id": "U", "terms": [
        {"case": "live", "factor": 1.6}, {"case": "weight", "factor": 1.2}]}]);
    let document = solve(&model);
    let center = N / 2 * (N + 1) + N / 2 + 1;
    let expected = series();
    let ultimate = 1.6 + 1.2 * GAMMA * T / -Q;
    for (result, factor) in [
        (&document["cases"][0], 1.0),
        (&document["combinations"][0]["results"], ultimate),
    ] {
        let nodes = result["nodes"].as_array().unwrap();
        near(
            number(&nodes[center - 1]["displacements"][2]),
            factor * expected[0],
            6e-3,
        );
        let reaction: f64 = nodes.iter().map(|n| number(&n["reactions"][2])).sum();
        near(reaction, -factor * Q * SIDES[0] * SIDES[1], 1e-10);
        // The four elements around the center agree by symmetry.
        let mut moments = [0.0; 2];
        let mut around = 0.0;
        for (shell, result) in model["model"]["shells"]
            .as_array()
            .unwrap()
            .iter()
            .zip(result["shells"].as_array().unwrap())
        {
            assert_eq!(shell["id"], result["id"]);
            for corner in 0..4 {
                if shell["nodes"][corner] == center {
                    let values = &result["points"][corner + 1]["resultants"];
                    moments[0] += number(&values[3]);
                    moments[1] += number(&values[4]);
                    around += 1.0;
                }
            }
        }
        near(moments[0] / around, factor * expected[1], 1e-2);
        near(moments[1] / around, factor * expected[2], 1e-2);
    }
    let identity = &document["shells"][0];
    assert_eq!(identity["kind"], "shell.quad_elastic");
    assert_eq!(
        identity["axes"],
        json!([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
    );
}

#[test]
fn triangles_alone_and_beside_quads_match_the_series() {
    let center = N / 2 * (N + 1) + N / 2 + 1;
    let expected = series();
    for (every, deflection, moment) in [(1, 1e-2, 8e-2), (3, 1e-2, 5e-2)] {
        let mut model = slab();
        cut(&mut model, |id| id % every != 0);
        model["combinations"] = json!([{"id": "U", "terms": [
            {"case": "live", "factor": 1.6}, {"case": "weight", "factor": 1.2}]}]);
        let document = solve(&model);
        let shells = model["model"]["shells"].as_array().unwrap();
        for (result, factor) in [
            (&document["cases"][0], 1.0),
            (
                &document["combinations"][0]["results"],
                1.6 + 1.2 * GAMMA * T / -Q,
            ),
        ] {
            let nodes = result["nodes"].as_array().unwrap();
            let w = number(&nodes[center - 1]["displacements"][2]);
            near(w, factor * expected[0], deflection);
            let reaction: f64 = nodes.iter().map(|n| number(&n["reactions"][2])).sum();
            near(reaction, -factor * Q * SIDES[0] * SIDES[1], 1e-10);
            // Mean of what meets at the center.
            let (mut mean, mut around) = ([0.0; 2], 0.0);
            for (shell, result) in shells.iter().zip(result["shells"].as_array().unwrap()) {
                let corners = shell["nodes"].as_array().unwrap();
                let points = result["points"].as_array().unwrap();
                assert_eq!(points.len(), corners.len() + 1);
                for (corner, point) in corners.iter().zip(&points[1..]) {
                    if *corner == center {
                        mean[0] += number(&point["resultants"][3]);
                        mean[1] += number(&point["resultants"][4]);
                        around += 1.0;
                    }
                }
            }
            near(mean[0] / around, factor * expected[1], moment);
            near(mean[1] / around, factor * expected[2], moment);
        }
        let last = document["shells"].as_array().unwrap().last().unwrap();
        assert_eq!(last["kind"], "shell.triangle_elastic");
        assert_eq!(last["nodes"].as_array().unwrap().len(), 3);
        assert_eq!(last["axes"][2], json!([0.0, 0.0, 1.0]));
        let points = &document["cases"][0]["shells"][shells.len() - 1]["points"];
        assert_eq!(points[0]["position"], json!([1.0 / 3.0, 1.0 / 3.0]));
    }
}

#[test]
fn slab_period_uses_the_mass_of_its_weight() {
    let gravity = 9.81;
    let mut model = slab();
    model["analyses"] = json!([{"method": "modal", "options": {
        "mode_count": 1, "mass_kind": "lumped", "directions": [[0, 0, 1]],
        "mass_source": {"method": "system_case", "case": "weight", "factor": 1,
            "direction": [0, 0, -1], "gravity": gravity}}}]);
    // In-plane motion of the slab is stiff but free: hold it to leave only bending.
    for support in model["model"]["supports"].as_array_mut().unwrap() {
        if support["restrained"].as_array().unwrap().len() < 6 {
            let held = support["restrained"].as_array_mut().unwrap();
            for dof in ["Ux", "Uy"] {
                if !held.contains(&json!(dof)) {
                    held.push(json!(dof));
                }
            }
        }
    }
    let k = PI * PI * (1.0 / (SIDES[0] * SIDES[0]) + 1.0 / (SIDES[1] * SIDES[1]));
    let d = E * T * T * T / 12.0 / (1.0 - NU * NU);
    let shear = 5.0 / 6.0 * E / 2.0 / (1.0 + NU) * T;
    let omega = math::sqrt(d * k * k / (1.0 + d * k / shear) / (GAMMA * T / gravity));
    for triangles in [false, true] {
        if triangles {
            cut(&mut model, |id| id % 3 != 0);
        }
        let document = solve(&model);
        let found = number(&document["modes"][0]["angular_frequency"]);
        near(found, omega, 1e-2);
    }
}

#[test]
fn slab_buckles_at_the_load_of_a_plate_with_shear_strain() {
    // Unit compression along y, where the slab buckles in one half wave of N shells.
    let mut model = slab();
    model["cases"][0]["surface_loads"] = json!([]);
    let mut loads = Vec::new();
    for i in 0..=N {
        let edge = if i % N == 0 { 0.5 } else { 1.0 } * SIDES[0] / N as f64;
        for (j, sign) in [(0, 1.0), (N, -1.0)] {
            loads.push(json!({"node": j * (N + 1) + i + 1,
                "values": [{"dof": "Uy", "value": sign * edge}]}));
        }
    }
    model["cases"][0]["loads"] = json!(loads);
    // The compressed slab would otherwise turn as a whole around the held corner.
    let supports = model["model"]["supports"].as_array_mut().unwrap();
    supports.push(json!({"id": "turn", "node": N * (N + 1) + 1, "restrained": ["Ux"]}));
    model["options"] = json!({"allow_experimental": true});
    model["analyses"] = json!([{"method": "buckling.linear", "options": {
        "mode_count": 1, "reference": {"case": "live", "factor": 1}}}]);
    let d = E * T * T * T / 12.0 / (1.0 - NU * NU);
    let shear = 5.0 / 6.0 * E / 2.0 / (1.0 + NU) * T;
    let expected = (1..5)
        .map(|half_waves| {
            let a = f64::from(half_waves) * PI / SIDES[1];
            let b = PI / SIDES[0];
            let k = a * a + b * b;
            d * k * k / (a * a) / (1.0 + d * k / shear)
        })
        .fold(f64::INFINITY, f64::min);
    for triangles in [false, true] {
        if triangles {
            cut(&mut model, |id| id % 3 != 0);
        }
        let document = solve(&model);
        let found = number(&document["buckling"]["modes"][0]["eigenvalue"]);
        near(found, expected, 3e-2);
    }
}

#[test]
fn wall_under_gravity_and_lateral_load_matches_a_beam_column() {
    // Cantilever wall 1 m wide in the XZ plane, two shells wide.
    let (height, width, thickness) = (12.0, 1.0, 0.3);
    let (gravity, lateral) = (2e6, 1000.0);
    let rows = 24;
    let mut model = slab();
    let id = |i: usize, j: usize| 3 * j + i + 1;
    let mut nodes = Vec::new();
    let mut supports = Vec::new();
    let mut shells = Vec::new();
    for j in 0..=rows {
        for i in 0..3 {
            nodes.push(json!({"id": id(i, j), "dim": "D3",
                "coordinates": [width * i as f64 / 2.0, 0, height * j as f64 / rows as f64],
                "dofs": ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]}));
            let held = if j == 0 {
                json!(["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"])
            } else {
                json!(["Uy", "Rx", "Rz"])
            };
            supports.push(json!({"id": format!("w{}", id(i, j)), "node": id(i, j),
                "restrained": held}));
            if i < 2 && j < rows {
                shells.push(
                    json!({"id": 2 * j + i + 1, "thickness": thickness, "law": "concrete",
                    "nodes": [id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)]}),
                );
            }
        }
    }
    let top = |dof: &str, total: f64| -> Value {
        [0.25, 0.5, 0.25]
            .iter()
            .enumerate()
            .map(|(i, share)| {
                json!({"node": id(i, rows), "values": [{"dof": dof, "value": share * total}]})
            })
            .collect()
    };
    model["model"]["nodes"] = json!(nodes);
    model["model"]["supports"] = json!(supports);
    model["model"]["shells"] = json!(shells);
    model["cases"] = json!([
        {"name": "G", "loads": top("Uz", -gravity)}, {"name": "H", "loads": top("Ux", lateral)}]);
    // nu = 0, so that the clamped base does not stiffen the wall.
    model["model"]["laws"][0]["parameters"][1]["value"] = json!(E / 2.0);
    model["analyses"] = json!([{"method": "pDelta", "options": {
        "gravity": {"case": "G", "factor": 1}, "lateral": {"case": "H", "factor": 1},
        "tolerance": 1e-9, "max_iterations": 100,
        "displacement_scale": 1, "rotation_scale": 1}}]);
    let document = solve(&model);
    let results = &document["combinations"][0]["results"];
    // EI y'' = (1 - N/GA)·M, with M from the deformed axis.
    let stiffness = E * thickness * width * width * width / 12.0;
    let reduction = 1.0 - gravity / (5.0 / 6.0 * E / 2.0 * thickness * width);
    let k = math::sqrt(gravity / stiffness / reduction);
    let (sin, cos) = math::sin_cos(k * height);
    let moment = lateral * sin / cos / (k * reduction);
    let nodes = results["nodes"].as_array().unwrap();
    let top = number(&nodes[id(1, rows) - 1]["displacements"][0]);
    near(top, (moment - lateral * height) / gravity, 5e-3);
    let base: f64 = (0..3)
        .map(|i| {
            let r = &nodes[i]["reactions"];
            number(&r[4]) - (i as f64 / 2.0 - 0.5) * width * number(&r[2])
        })
        .sum();
    near(base.abs(), moment, 5e-3);
    assert_eq!(results["shells"].as_array().unwrap().len(), 2 * rows);
}

#[test]
fn invalid_shells_have_the_same_diagnostic_in_validate_and_run() {
    let edit = |change: &dyn Fn(&mut Value)| {
        let mut model = slab();
        change(&mut model);
        model
    };
    let pushover = json!([{"method": "pushover", "options": {
        "gravity": [], "lateral": "live", "control": {"node": slab()["model"]["nodes"][40]["id"], "dof": "Uz"},
        "targets": [0.1], "step": 0.1, "second_order": false, "tolerance": 1e-8,
        "max_iterations": 5}}]);
    for (code, status, model) in [
        (
            "ENG-E-0013",
            Status::Unsupported,
            edit(&|m| {
                m["analyses"] = pushover.clone();
                m["options"]["allow_experimental"] = json!(true);
            }),
        ),
        (
            "ENG-E-0002",
            Status::Invalid,
            edit(&|m| {
                let copy = m["model"]["shells"][0].clone();
                m["model"]["shells"].as_array_mut().unwrap().push(copy);
            }),
        ),
        (
            "ENG-E-0003",
            Status::Invalid,
            edit(&|m| m["model"]["shells"][0]["law"] = json!("steel")),
        ),
        (
            // nu = 0.5.
            "ENG-E-0010",
            Status::Invalid,
            edit(&|m| m["model"]["laws"][0]["parameters"][1]["value"] = json!(E / 3.0)),
        ),
        (
            // Two nodes swapped: the sides cross.
            "ENG-E-0005",
            Status::Invalid,
            edit(&|m| {
                m["model"]["shells"][0]["nodes"]
                    .as_array_mut()
                    .unwrap()
                    .swap(0, 1)
            }),
        ),
        (
            "ENG-E-0010",
            Status::Invalid,
            edit(&|m| m["model"]["shells"][0]["axis"] = json!([0, 0, 1])),
        ),
        (
            // Three nodes in a line.
            "ENG-E-0005",
            Status::Invalid,
            edit(&|m| m["model"]["shells"][0]["nodes"] = json!([1, 2, 3])),
        ),
        (
            "ENG-E-0011",
            Status::Invalid,
            edit(&|m| {
                m["model"]["nodes"][40]["dofs"]
                    .as_array_mut()
                    .unwrap()
                    .pop()
                    .unwrap();
            }),
        ),
    ] {
        let text = model.to_string();
        let found = validate(&text).unwrap();
        assert_eq!(found.last().unwrap().code, code, "{found:?}");
        let outcome = run(&text, &CancelToken::new(), |_| {});
        assert_eq!(outcome.status, status, "{}", outcome.document);
        let document: Value = serde_json::from_str(&outcome.document).unwrap();
        assert!(document.get("shells").is_none());
        assert_eq!(document["diagnostics"][0]["code"], code);
    }
    let missing = edit(&|m| m["cases"][0]["surface_loads"][0]["shell"] = json!(999));
    assert!(validate(&missing.to_string()).is_err());
}
