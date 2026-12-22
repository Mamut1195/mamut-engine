//! Gravity and lateral loads together in P-Delta, against closed forms of beam-columns.
use engine_api::{run, CancelToken, Status};
use engine_core::math;
use serde_json::{json, Value};

const L: f64 = 5.0;
const E: f64 = 2e11;
const I: f64 = 1e-4;

fn list(v: Value) -> Vec<Value> {
    v.as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| json!({"name": k, "value": v}))
        .collect()
}

/// Horizontal member along X in `parts` pieces, compressed by `p` at the far end.
/// The transverse direction is y in D2 and z in D3.
fn beam_column(spatial: bool, parts: usize, p: f64, supports: [&[&str]; 2]) -> Value {
    let dofs = if spatial {
        vec!["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]
    } else {
        vec!["Ux", "Uy", "Rz"]
    };
    let dim = if spatial { "D3" } else { "D2" };
    let nodes: Vec<_> = (0..=parts)
        .map(|i| {
            json!({"id": i + 1, "dim": dim, "dofs": dofs,
                "coordinates": [L * i as f64 / parts as f64, 0, 0]})
        })
        .collect();
    let members: Vec<_> = (1..=parts)
        .map(|i| {
            let mut m = json!({"id": i, "nodes": [i, i + 1], "section": "s", "law": "m"});
            if spatial {
                m["orientation"] = json!([0, 0, 1]);
            }
            m
        })
        .collect();
    let (section, law) = if spatial {
        (
            json!({"A": 0.02, "J": 1e-4, "Iy": I, "Iz": 3.0 * I}),
            json!({"E": E, "G": 8e10, "rho": 0}),
        )
    } else {
        (json!({"A": 0.02, "I": I}), json!({"E": E, "rho": 0}))
    };
    json!({
        "schema": "engine-input/1", "units": "SI",
        "model": {
            "axes": "Z-up", "nodes": nodes, "members": members,
            "sections": [{"id": "s", "properties": list(section)}],
            "laws": [{"name": "m", "parameters": list(law)}],
            "supports": [
                {"id": "a", "node": 1, "restrained": supports[0]},
                {"id": "b", "node": parts + 1, "restrained": supports[1]}],
            "masses": []},
        "cases": [
            {"name": "G", "loads": [
                {"node": parts + 1, "values": [{"dof": "Ux", "value": -p / 2.0}]}]},
            {"name": "H", "loads": []}],
        "combinations": [],
        // The factor of 2 checks that it multiplies the gravity loads exactly once.
        "analyses": [{"method": "pDelta", "options": {
            "gravity": {"case": "G", "factor": 2.0}, "lateral": {"case": "H", "factor": 1.0},
            "tolerance": 1e-10, "max_iterations": 200,
            "displacement_scale": 1.0, "rotation_scale": 1.0}}],
        "options": {}
    })
}

fn solve(input: &Value) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, Status::Ok, "{}", outcome.document);
    let mut document: Value = serde_json::from_str(&outcome.document).unwrap();
    assert_eq!(document["combinations"][0]["id"], "pDelta");
    document["combinations"][0]["results"].take()
}

/// Largest value of `field` over all members, with its member and station.
fn largest(results: &Value, field: &str) -> (f64, usize, f64) {
    let mut found = (0.0_f64, 0, 0.0);
    for (i, member) in results["members"].as_array().unwrap().iter().enumerate() {
        for e in member["extremes"].as_array().unwrap() {
            for side in ["max", "min"] {
                let value = e[side]["value"].as_f64().unwrap();
                if e["field"] == field && value.abs() > found.0 {
                    found = (value.abs(), i, e[side]["at_station"].as_f64().unwrap());
                }
            }
        }
    }
    found
}

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        ((actual - expected) / expected).abs() <= tolerance,
        "{actual} != {expected}"
    );
}

/// `k` of the compressed member and a load P = `ratio` of the Euler load.
fn compression(ratio: f64) -> (f64, f64) {
    let p = ratio * math::powi(std::f64::consts::PI, 2) * E * I / (L * L);
    (p, math::sqrt(p / (E * I)))
}

#[test]
fn a_cantilever_amplifies_the_base_moment_and_keeps_the_transverse_shear() {
    let (p, k) = compression(0.125);
    let h = 1e3;
    for (spatial, fixed, dof, field, shear, reaction) in [
        (false, &["Ux", "Uy", "Rz"][..], "Uy", "Mz", "Vy", 5),
        (
            true,
            &["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"][..],
            "Uz",
            "My",
            "Vz",
            4,
        ),
    ] {
        let mut input = beam_column(spatial, 8, p, [fixed, &[]]);
        input["cases"][1]["loads"] = json!([{"node": 9, "values": [{"dof": dof, "value": h}]}]);
        let results = solve(&input);
        let expected = h * math::sin(k * L) / math::cos(k * L) / k;
        let (moment, member, station) = largest(&results, field);
        close(moment, expected, 1e-6);
        assert_eq!((member, station), (0, 0.0));
        let base = results["nodes"][0]["reactions"][reaction].as_f64().unwrap();
        close(base.abs(), expected, 1e-6);
        // Transverse forces keep the axes of the undeformed member.
        close(largest(&results, shear).0, h, 1e-9);
        close(largest(&results, "N").0, p, 1e-9);
    }
}

#[test]
fn span_loads_of_both_cases_are_amplified_with_the_maximum_inside_a_member() {
    // Five parts: the maximum is at midspan, inside the third one.
    let (p, k) = compression(0.3);
    let q: f64 = -4e3;
    for (spatial, supports, field) in [
        (false, [&["Ux", "Uy"][..], &["Uy"][..]], "Mz"),
        (
            true,
            [&["Ux", "Uy", "Uz", "Rx"][..], &["Uy", "Uz"][..]],
            "My",
        ),
    ] {
        let mut input = beam_column(spatial, 5, p, supports);
        // A quarter in gravity, whose factor is 2, and half in the lateral case.
        for (case, share) in [(0, 0.25), (1, 0.5)] {
            let force = if spatial {
                json!([0, 0, share * q])
            } else {
                json!([0, share * q, 0])
            };
            input["cases"][case]["member_loads"] = (1..=5)
                .map(|m| {
                    json!({"member": m, "force_per_length": force,
                        "moment_per_length": [0, 0, 0]})
                })
                .collect();
        }
        let results = solve(&input);
        let expected = q.abs() / (k * k) * (1.0 / math::cos(k * L / 2.0) - 1.0);
        let (moment, member, station) = largest(&results, field);
        close(moment, expected, 2e-4);
        assert_eq!(member, 2);
        assert!((station - 0.5).abs() < 1e-9, "{station}");
    }
}

#[test]
fn a_truss_reports_its_axial_force_with_the_temperature_of_both_cases() {
    // Vertical bar loaded by W, held sideways by a horizontal one of stiffness EA/3.
    let (ea, w, h, thermal) = (2e8, 2e6, 1e4, 6e4);
    let dofs = ["Ux", "Uy"];
    let node = |id: u32, x: f64, y: f64| json!({"id": id, "dim": "D2", "coordinates": [x, y, 0], "dofs": dofs});
    let bar = |id: u32, a: u32, b: u32| {
        json!({"id": id, "nodes": [a, b],
        "section": "s", "law": "m", "element": "truss2d.linear"})
    };
    let mut input = beam_column(false, 1, 0.0, [&[], &[]]);
    input["model"]["nodes"] = json!([node(1, 0.0, 0.0), node(2, 0.0, 4.0), node(3, 3.0, 4.0)]);
    input["model"]["members"] = json!([bar(1, 1, 2), bar(2, 2, 3)]);
    input["model"]["sections"] = json!([{"id": "s", "properties": list(json!({"A": ea / E}))}]);
    input["model"]["supports"] = json!([
        {"id": "a", "node": 1, "restrained": dofs}, {"id": "b", "node": 3, "restrained": dofs}]);
    let heat = |share: f64| {
        json!([{"member": 2, "alpha_per_kelvin": 1e-5,
            "delta_t_kelvin": share * thermal / ea / 1e-5}])
    };
    input["cases"] = json!([
        {"name": "G", "loads": [{"node": 2, "values": [{"dof": "Uy", "value": -w / 2.0}]}],
            "temperature_loads": heat(0.25)},
        {"name": "H", "loads": [{"node": 2, "values": [{"dof": "Ux", "value": h}]}],
            "temperature_loads": heat(0.5)}]);
    let results = solve(&input);
    let u = (h - thermal) / (ea / 3.0 - w / 4.0);
    close(
        results["nodes"][1]["displacements"][0].as_f64().unwrap(),
        u,
        1e-12,
    );
    let axial = |m: usize| {
        results["members"][m]["stations"][0]["forces_local"][0]
            .as_f64()
            .unwrap()
    };
    close(axial(0), -w, 1e-12);
    close(axial(1), -ea / 3.0 * u - thermal, 1e-12);
}
