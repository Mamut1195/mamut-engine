//! Temperatura uniforme en la referencia geométrica de una cercha.
//!
//! Kg usa el axil N = EA(Δu/L − αΔT). En el modelo de pandeo la barra 2 se calienta y
//! empuja a la 1: con k₁ = 32, k₂ = 32/3 y EAαΔT = 0,16, el nudo se mueve −0,00375 y las
//! dos quedan con N = −0,12. Entonces −Kg_y = 0,12/1 + 0,12/3 = 0,16, K_y = 32 y el
//! factor es 200. Sin restar αΔT saldría 300.
use engine_api::{run, validate, CancelToken, Status};
use serde_json::{json, Value};

fn solve(model: &Value) -> Value {
    let input = model.to_string();
    let errors = validate(&input).unwrap();
    assert!(errors.iter().all(|d| d.severity != "error"), "{errors:?}");
    let outcome = run(&input, &CancelToken::new(), |_| {});
    assert!(
        matches!(outcome.status, Status::Ok | Status::Warning),
        "{}",
        outcome.document
    );
    serde_json::from_str(&outcome.document).expect("results json")
}

fn probe_buckling() -> Value {
    json!({
        "schema": "engine-input/1",
        "units": "SI",
        "options": {"allow_experimental": true},
        "model": {
            "axes": "Z-up",
            "nodes": [
                {"id": 1, "dim": "D2", "coordinates": [0.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
                {"id": 2, "dim": "D2", "coordinates": [1.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
                {"id": 3, "dim": "D2", "coordinates": [4.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
                {"id": 4, "dim": "D2", "coordinates": [1.0, 1.0, 0.0], "dofs": ["Ux", "Uy"]}
            ],
            "members": [
                {"id": 1, "nodes": [1, 2], "section": "s", "law": "elastic", "element": "truss2d.linear"},
                {"id": 2, "nodes": [2, 3], "section": "s", "law": "elastic", "element": "truss2d.linear"},
                {"id": 3, "nodes": [2, 4], "section": "s", "law": "elastic", "element": "truss2d.linear"}
            ],
            "sections": [{"id": "s", "properties": [{"name": "A", "value": 4.0}]}],
            "laws": [{"name": "elastic", "parameters": [
                {"name": "E", "value": 8.0},
                {"name": "rho", "value": 0.0}
            ]}],
            "supports": [
                {"id": "a", "node": 1, "restrained": ["Ux", "Uy"]},
                {"id": "c", "node": 3, "restrained": ["Ux", "Uy"]},
                {"id": "d", "node": 4, "restrained": ["Ux", "Uy"]}
            ],
            "masses": []
        },
        "cases": [{
            "name": "R",
            "loads": [],
            "temperature_loads": [{
                "member": 2,
                "alpha_per_kelvin": 0.5,
                "delta_t_kelvin": 0.01
            }]
        }],
        "combinations": [],
        "analyses": [{
            "method": "buckling.linear",
            "options": {"mode_count": 1, "reference": {"case": "R", "factor": 1.0}}
        }]
    })
}

fn pdelta_gravity() -> Value {
    json!({
        "schema": "engine-input/1",
        "units": "SI",
        "options": {},
        "model": {
            "axes": "Z-up",
            "nodes": [
                {"id": 1, "dim": "D2", "coordinates": [0.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]},
                {"id": 2, "dim": "D2", "coordinates": [2.0, 0.0, 0.0], "dofs": ["Ux", "Uy"]}
            ],
            "members": [{
                "id": 1,
                "nodes": [1, 2],
                "section": "s",
                "law": "elastic",
                "element": "truss2d.linear"
            }],
            "sections": [{"id": "s", "properties": [{"name": "A", "value": 4.0}]}],
            "laws": [{"name": "elastic", "parameters": [
                {"name": "E", "value": 8.0},
                {"name": "rho", "value": 0.0}
            ]}],
            "supports": [
                {"id": "a", "node": 1, "restrained": ["Ux", "Uy"]},
                {"id": "b", "node": 2, "restrained": ["Uy"]}
            ],
            "masses": []
        },
        "cases": [
            {
                "name": "G",
                "loads": [{"node": 2, "values": [{"dof": "Ux", "value": -1.0}]}],
                "temperature_loads": [{
                    "member": 1,
                    "alpha_per_kelvin": 0.5,
                    "delta_t_kelvin": 0.01
                }]
            },
            {"name": "H", "loads": [{"node": 2, "values": [{"dof": "Uy", "value": 1.0}]}]}
        ],
        "combinations": [],
        "analyses": [{
            "method": "pDelta",
            "options": {
                "gravity": {"case": "G", "factor": 1.0},
                "lateral": {"case": "H", "factor": 1.0},
                "tolerance": 1e-8,
                "max_iterations": 20,
                "displacement_scale": 1.0,
                "rotation_scale": 1.0
            }
        }]
    })
}

#[test]
fn buckling_reference_includes_the_thermal_axial() {
    let document = solve(&probe_buckling());
    let factor = document["buckling"]["modes"][0]["eigenvalue"]
        .as_f64()
        .unwrap();
    assert!((factor - 200.0).abs() < 1e-9, "{factor}");
}

#[test]
fn pdelta_gravity_temperature_includes_the_thermal_axial() {
    // El nudo 2 se sujeta en X y queda libre en Y: solo Kg lo sostiene de lado, junto con
    // una barra vertical de rigidez 32. N = −EAαΔT = −0,16 y Kg_y = N/L = −0,08.
    let mut model = pdelta_gravity();
    model["model"]["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": 3, "dim": "D2", "coordinates": [2.0, 1.0, 0.0], "dofs": ["Ux", "Uy"]}));
    model["model"]["members"].as_array_mut().unwrap().push(
        json!({"id": 2, "nodes": [2, 3], "section": "s", "law": "elastic",
            "element": "truss2d.linear"}),
    );
    model["model"]["supports"] = json!([
        {"id": "a", "node": 1, "restrained": ["Ux", "Uy"]},
        {"id": "b", "node": 2, "restrained": ["Ux"]},
        {"id": "c", "node": 3, "restrained": ["Ux", "Uy"]}
    ]);
    let document = solve(&model);
    let uy = document["cases"][0]["nodes"][1]["displacements"][1]
        .as_f64()
        .unwrap();
    assert!((uy - 1.0 / (32.0 - 0.08)).abs() < 1e-10, "{uy}");
}
