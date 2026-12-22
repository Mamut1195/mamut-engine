//! Public uniform temperature on a restrained truss.
//!
//! The axial −48 N is the hand product 8·4·0.5·3 from
//! provenance/ENG-LOAD-TEMP-972.md. This file does not recompute it
//! through the element and then compare the element with itself.
use engine_api::{validate, CancelToken, Status};
use serde_json::{json, Value};

fn restrained() -> Value {
    json!({
        "schema": "engine-input/1",
        "units": "SI",
        "options": {},
        "model": {
            "axes": "Z-up",
            "nodes": [
                {"id": 1, "dim": "D2", "coordinates": [0.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
                {"id": 2, "dim": "D2", "coordinates": [2.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
                {"id": 3, "dim": "D2", "coordinates": [4.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]}
            ],
            "members": [
                {"id": 1, "nodes": [1, 2], "section": "s", "law": "elastic", "element": "truss2d.linear"},
                {"id": 2, "nodes": [2, 3], "section": "s", "law": "elastic", "element": "truss2d.linear"}
            ],
            "sections": [{"id": "s", "properties": [{"name": "A", "value": 4.0}]}],
            "laws": [{"name": "elastic", "parameters": [
                {"name": "E", "value": 8.0},
                {"name": "rho", "value": 0.0}
            ]}],
            "supports": [
                {"id": "a", "node": 1, "restrained": ["Ux", "Uy"]},
                {"id": "b", "node": 2, "restrained": ["Ux", "Uy"]},
                {"id": "c", "node": 3, "restrained": ["Uy"]}
            ],
            "masses": []
        },
        "cases": [
            {
                "name": "T",
                "loads": [],
                "temperature_loads": [
                    {"member": 1, "alpha_per_kelvin": 0.5, "delta_t_kelvin": 3.0},
                    {"member": 2, "alpha_per_kelvin": 0.5, "delta_t_kelvin": 0.0}
                ]
            },
            {"name": "D", "loads": []}
        ],
        "combinations": [],
        "analyses": [{"method": "linearStatic"}]
    })
}

fn document_of(model: &Value) -> (engine_api::Outcome, Value) {
    let outcome = engine_api::run(&model.to_string(), &CancelToken::new(), |_| {});
    let document = serde_json::from_str(&outcome.document).expect("results json");
    (outcome, document)
}

fn axial(case: &Value, member: usize) -> f64 {
    case["members"][member]["stations"][0]["forces_local"][0]
        .as_f64()
        .unwrap()
}

#[test]
fn restrained_truss_recovers_the_existing_fixed_end_axial() {
    let (outcome, document) = document_of(&restrained());
    assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
    let heated = &document["cases"][0];
    let cold = &document["cases"][1];
    assert_eq!(heated["case"], "T");
    assert_eq!(cold["case"], "D");
    assert_eq!(axial(heated, 0), -48.0);
    assert_eq!(axial(heated, 1), 0.0);
    assert_eq!(heated["nodes"][0]["reactions"][0], 48.0);
    assert_eq!(heated["nodes"][1]["reactions"][0], -48.0);
    assert_eq!(heated["nodes"][2]["reactions"][0], 0.0);
    assert_eq!(heated["nodes"][2]["displacements"][0], 0.0);
    assert_eq!(axial(cold, 0), 0.0);
    assert_eq!(axial(cold, 1), 0.0);
    assert_eq!(cold["nodes"][0]["reactions"][0], 0.0);
    assert_eq!(cold["nodes"][1]["reactions"][0], 0.0);
}

#[test]
fn combination_keeps_the_recovered_thermal_axial() {
    let mut model = restrained();
    model["combinations"] = json!([{"id": "C", "terms": [{"case": "T", "factor": 1.0}]}]);
    let (outcome, document) = document_of(&model);
    assert!(
        matches!(outcome.status, Status::Ok | Status::Warning),
        "{}",
        outcome.document
    );
    assert_eq!(axial(&document["cases"][0], 0), -48.0);
    let combined = &document["combinations"][0]["results"];
    assert_eq!(axial(combined, 0), -48.0);
}

/// Heated frame member along X with `held` DOFs at node 2; node 1 is fixed.
fn heated_frame(dim: &str, held: &[&str], change: Value) -> Value {
    let spatial = dim == "D3";
    let dofs = if spatial {
        json!(["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"])
    } else {
        json!(["Ux", "Uy", "Rz"])
    };
    let mut member = json!({"id": 1, "nodes": [1, 2], "section": "s", "law": "m"});
    let mut section = vec![json!({"name": "A", "value": 0.02})];
    let mut law = vec![
        json!({"name": "E", "value": 2e11}),
        json!({"name": "rho", "value": 0}),
    ];
    if spatial {
        member["orientation"] = json!([0, 0, 1]);
        for (name, value) in [("J", 1e-4), ("Iy", 3e-4), ("Iz", 1e-4)] {
            section.push(json!({"name": name, "value": value}));
        }
        law.push(json!({"name": "G", "value": 8e10}));
    } else {
        section.push(json!({"name": "I", "value": 1e-4}));
    }
    json!({
        "schema": "engine-input/1", "units": "SI",
        "model": {
            "axes": "Z-up",
            "nodes": [
                {"id": 1, "dim": dim, "coordinates": [0, 0, 0], "dofs": dofs},
                {"id": 2, "dim": dim, "coordinates": [4, 0, 0], "dofs": dofs}],
            "members": [member],
            "sections": [{"id": "s", "properties": section}],
            "laws": [{"name": "m", "parameters": law}],
            "supports": [
                {"id": "a", "node": 1, "restrained": dofs},
                {"id": "b", "node": 2, "restrained": held}],
            "masses": []},
        "cases": [{"name": "T", "loads": [], "temperature_loads": [change]}],
        "combinations": [], "analyses": [{"method": "linearStatic"}], "options": {}
    })
}

fn near(actual: &Value, expected: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= 1e-10 * expected.abs().max(1.0),
        "{actual} != {expected}"
    );
}

#[test]
fn heated_frames_expand_curve_and_react() {
    let (alpha, dt, gy, gz, l) = (1.2e-5, 25.0, 40.0, -30.0, 4.0);
    let change = |z: f64| {
        json!({"member": 1, "alpha_per_kelvin": alpha, "delta_t_kelvin": dt,
            "gradient_y_kelvin_per_m": gy, "gradient_z_kelvin_per_m": z})
    };
    // Free end: no force. The hot face is the convex one, so the tip moves away from it.
    let (outcome, document) = document_of(&heated_frame("D3", &[], change(gz)));
    assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
    let u = &document["cases"][0]["nodes"][1]["displacements"];
    for (axis, expected) in [
        (0, alpha * dt * l),
        (1, -alpha * gy * l * l / 2.0),
        (2, -alpha * gz * l * l / 2.0),
        (4, alpha * gz * l),
        (5, -alpha * gy * l),
    ] {
        let actual = u[axis].as_f64().unwrap();
        assert!(
            (actual - expected).abs() <= 1e-12 * l,
            "{axis}: {actual} != {expected}"
        );
    }
    assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
    for station in document["cases"][0]["members"][0]["stations"]
        .as_array()
        .unwrap()
    {
        for force in station["forces_local"].as_array().unwrap() {
            assert!(force.as_f64().unwrap().abs() < 1e-6, "{station}");
        }
    }
    // One free rotation about x only: N = −EAαΔT and M = EI·α·gradient, constant.
    let held = ["Ux", "Uy", "Uz", "Ry", "Rz"];
    let (outcome, document) = document_of(&heated_frame("D3", &held, change(gz)));
    assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
    for station in document["cases"][0]["members"][0]["stations"]
        .as_array()
        .unwrap()
    {
        let forces = &station["forces_local"];
        near(&forces[0], -2e11 * 0.02 * alpha * dt);
        near(&forces[4], -2e11 * 3e-4 * alpha * gz);
        near(&forces[5], 2e11 * 1e-4 * alpha * gy);
        near(&forces[1], 0.0);
        near(&forces[2], 0.0);
    }
    // Plane frame, propped: M(0) = 1.5·EI·α·gradient.
    let (outcome, document) = document_of(&heated_frame("D2", &["Uy"], change(0.0)));
    assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
    let stations = &document["cases"][0]["members"][0]["stations"];
    near(
        &stations[0]["forces_local"][5],
        1.5 * 2e11 * 1e-4 * alpha * gy,
    );
}

#[test]
fn a_gradient_needs_a_section_that_bends_in_its_plane() {
    let mut truss = restrained();
    truss["cases"][0]["temperature_loads"][0]["gradient_y_kelvin_per_m"] = json!(1.0);
    let plane = heated_frame(
        "D2",
        &["Uy"],
        json!({"member": 1, "alpha_per_kelvin": 1e-5, "delta_t_kelvin": 1.0,
            "gradient_z_kelvin_per_m": 1.0}),
    );
    for model in [truss, plane] {
        let diagnostics = validate(&model.to_string()).unwrap();
        assert!(
            diagnostics.iter().any(|d| d.code == "ENG-E-0013"),
            "{diagnostics:?}"
        );
        let (outcome, _) = document_of(&model);
        assert_eq!(outcome.status, Status::Unsupported, "{}", outcome.document);
    }
}

#[test]
fn temperature_is_not_taken_as_mass() {
    let mut model = heated_frame(
        "D2",
        &[],
        json!({"member": 1, "alpha_per_kelvin": 1e-5, "delta_t_kelvin": 1.0}),
    );
    model["cases"][0]["loads"] = json!([{"node": 2, "values": [{"dof": "Uy", "value": -1000.0}]}]);
    model["analyses"] = json!([{"method": "modal", "options": {
        "mode_count": 1, "mass_kind": "lumped", "directions": [[0, 1, 0]], "mass_source": {"method": "system_case", "case": "T", "factor": 1.0,
            "direction": [0, -1, 0], "gravity": 10.0}}}]);
    let (outcome, _) = document_of(&model);
    assert_eq!(outcome.status, Status::Unsupported, "{}", outcome.document);
}

#[test]
fn repeated_temperature_on_one_member_is_rejected() {
    let mut model = restrained();
    model["cases"][0]["temperature_loads"]
        .as_array_mut()
        .unwrap()
        .push(json!({"member": 1, "alpha_per_kelvin": 0.1, "delta_t_kelvin": 1.0}));
    let diagnostics = validate(&model.to_string()).unwrap();
    assert!(
        diagnostics.iter().any(|d| d.code == "ENG-E-0002"),
        "{diagnostics:?}"
    );
    let (outcome, _) = document_of(&model);
    assert_eq!(outcome.status, Status::Invalid);
}

#[test]
fn missing_temperature_member_is_rejected() {
    let mut model = restrained();
    model["cases"][0]["temperature_loads"][0]["member"] = json!(99);
    let error = validate(&model.to_string()).unwrap_err();
    assert!(error.to_string().contains("missing member 99"), "{error}");
}
