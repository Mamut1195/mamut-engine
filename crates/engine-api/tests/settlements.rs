//! `cases[].prescribed` against closed formulas and against one document per case; see
//! `provenance/ENG-ANL-001.md`.
use engine_api::{run, CancelToken, PreparedLinear, Structure};
use engine_core::Dof;
use serde_json::{json, Value};

const E: f64 = 200e9;
const I: f64 = 8e-5;
const L: f64 = 6.0;

#[track_caller]
fn near(actual: f64, expected: f64, scale: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * scale,
        "{actual} is not {expected}"
    );
}

#[track_caller]
fn solve(document: &Value) -> Value {
    let output = run(&document.to_string(), &CancelToken::new(), &mut |_| {});
    let found: Value = serde_json::from_str(&output.document).unwrap();
    assert_eq!(found["status"], "ok", "{}", found["diagnostics"]);
    found
}

#[track_caller]
fn refused(document: &Value, code: &str, text: &str) {
    let output = run(&document.to_string(), &CancelToken::new(), &mut |_| {});
    let found: Value = serde_json::from_str(&output.document).unwrap();
    let first = &found["diagnostics"][0];
    assert_eq!(first["code"], code, "{first}");
    assert!(first["cause"].as_str().unwrap().contains(text), "{first}");
}

/// Clamped at both ends, with a free node in the middle.
fn beam() -> Structure {
    let mut s = Structure::plane();
    s.node(1, [0.0; 3])
        .node(2, [2.0, 0.0, 0.0])
        .node(3, [L, 0.0, 0.0]);
    s.material("steel", &[("E", E)]);
    s.section("beam", &[("A", 0.01), ("I", I)]);
    s.member(1, [1, 2], "beam", "steel");
    s.member(2, [2, 3], "beam", "steel");
    s.fixed(1).fixed(3);
    s
}

fn reaction(results: &Value, node: usize, dof: usize) -> f64 {
    results["nodes"][node - 1]["reactions"][dof]
        .as_f64()
        .unwrap()
}

#[test]
fn each_case_moves_its_supports_and_combinations_add_them() {
    let mut s = beam();
    s.node_load("load", 2, [0.0, -30e3, 0.0, 0.0, 0.0, 0.0]);
    s.case_settlement("sinks", 3, Dof::Uy, -0.012);
    s.case_settlement("turns", 1, Dof::Rz, 0.002);
    s.combination("all", &[("load", 1.2), ("sinks", 0.5), ("turns", -2.0)]);
    let found = solve(&s.document(json!({"method": "linearStatic"})));
    let (ei, scale) = (E * I, 1e5);
    // Slope-deflection of a clamped beam, moments at both ends and shear at the left one.
    let sinks = [12.0 * 0.012, 6.0 * 0.012 * L, 6.0 * 0.012 * L].map(|v| v * ei / (L * L * L));
    let turns = [6.0 / L, 4.0, 2.0].map(|v| v * 0.002 * ei / L);
    let (a, b) = (2.0, 4.0);
    let load = [
        30e3 * b * b * (3.0 * a + b) / (L * L * L),
        30e3 * a * b * b / (L * L),
        -30e3 * a * a * b / (L * L),
    ];
    for (case, expected) in [(0, load), (1, sinks), (2, turns)] {
        for (value, (node, dof)) in expected.into_iter().zip([(1, 1), (1, 5), (3, 5)]) {
            near(reaction(&found["cases"][case], node, dof), value, scale);
        }
    }
    let all = &found["combinations"][0]["results"];
    for (k, (node, dof)) in [(1, 1), (1, 5), (3, 5)].into_iter().enumerate() {
        let sum = 1.2 * load[k] + 0.5 * sinks[k] - 2.0 * turns[k];
        near(reaction(all, node, dof), sum, scale);
    }
    near(
        all["nodes"][2]["displacements"][1].as_f64().unwrap(),
        -0.006,
        1.0,
    );
    near(
        all["nodes"][2]["prescribed_displacements"][1]
            .as_f64()
            .unwrap(),
        -0.006,
        1.0,
    );
    // The factor of each case is already right, so there is nothing to warn about.
    assert_eq!(found["diagnostics"], json!([]));
    // The prepared system has them too.
    let mut document = s.document(json!({"method": "linearStatic"}));
    document["combinations"] = json!([]);
    let prepared = PreparedLinear::prepare(&document.to_string(), &CancelToken::new()).unwrap();
    for (own, full) in prepared
        .displacements()
        .unwrap()
        .iter()
        .zip(found["cases"].as_array().unwrap())
    {
        for (node, expected) in own.nodes.iter().zip(full["nodes"].as_array().unwrap()) {
            for (value, expected) in node
                .displacements
                .iter()
                .zip(expected["displacements"].as_array().unwrap())
            {
                near(*value, expected.as_f64().unwrap(), 1.0);
            }
        }
    }
}

/// Column in space with loads, whose foot sinks, turns, and moves.
fn column(settle: impl Fn(&mut Structure, u32, Dof, f64)) -> Structure {
    let mut s = Structure::space();
    s.node(1, [0.0; 3])
        .node(2, [0.0, 0.0, 5.0])
        .node(3, [4.0, 0.0, 5.0])
        .node(4, [4.0, 0.0, 0.0]);
    s.material("steel", &[("E", E), ("G", 77e9), ("rho", 7850.0)]);
    s.section(
        "bar",
        &[("A", 0.01), ("J", 1e-6), ("Iy", 4e-5), ("Iz", 9e-5)],
    );
    for (id, nodes) in [(1, [1, 2]), (2, [2, 3]), (3, [4, 3])] {
        s.member(id, nodes, "bar", "steel");
    }
    s.fixed(1).fixed(4);
    s.node_load("load", 2, [8e3, 5e3, -400e3, 0.0, 0.0, 0.0]);
    s.node_load("load", 3, [0.0, 0.0, -300e3, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    settle(&mut s, 4, Dof::Uz, -0.01);
    settle(&mut s, 4, Dof::Ry, 0.004);
    settle(&mut s, 1, Dof::Uy, 0.006);
    s
}

/// Every number of a result, in order.
fn numbers(value: &Value, out: &mut Vec<f64>) {
    match value {
        Value::Number(n) => out.push(n.as_f64().unwrap()),
        Value::Array(items) => items.iter().for_each(|v| numbers(v, out)),
        Value::Object(fields) => fields.values().for_each(|v| numbers(v, out)),
        _ => {}
    }
}

#[track_caller]
fn same(a: &Value, b: &Value) {
    let (mut x, mut y) = (vec![], vec![]);
    numbers(a, &mut x);
    numbers(b, &mut y);
    assert_eq!(x.len(), y.len());
    assert!(x.len() > 40);
    for (x, y) in x.iter().zip(&y) {
        near(*x, *y, 1e5_f64.min(1.0 + 1e3 * y.abs().max(1.0)));
    }
}

#[test]
fn second_order_uses_the_factor_of_the_case() {
    let analysis = json!({"method": "pDeltaCombinations",
        "options": {"tolerance": 1e-9, "max_iterations": 50}});
    let mut own = column(|s, node, dof, value| _ = s.case_settlement("moves", node, dof, value));
    own.combination("c", &[("load", 1.3), ("moves", 0.7)]);
    own.combination("alone", &[("load", 1.3)]);
    let own = solve(&own.document(analysis.clone()));
    // The same, with the factor already in the settlements of the whole model.
    let mut whole = column(|s, node, dof, value| _ = s.settlement(node, dof, 0.7 * value));
    whole.combination("c", &[("load", 1.3)]);
    let whole = solve(&whole.document(analysis.clone()));
    same(
        &own["combinations"][0]["results"],
        &whole["combinations"][0]["results"],
    );
    let mut still = column(|_, _, _, _| {});
    still.combination("alone", &[("load", 1.3)]);
    let still = solve(&still.document(analysis));
    same(
        &own["combinations"][1]["results"],
        &still["combinations"][0]["results"],
    );
}

#[test]
fn load_factors_multiply_them_in_nonlinear_static() {
    let analysis = |factors: Value| {
        json!({"method": "nonlinearStatic", "options": {"case": "load", "load_factors": factors,
            "tolerance": 1e-9, "max_iterations": 30, "force_scale": 1e5,
            "displacement_tolerance": 1e-9, "displacement_scale": 1.0, "second_order": true}})
    };
    let mut own = column(|s, node, dof, value| _ = s.case_settlement("load", node, dof, value));
    own.allow_experimental();
    let own = solve(&own.document(analysis(json!([0.5, 0.8]))));
    let mut whole = column(|s, node, dof, value| _ = s.settlement(node, dof, 0.8 * value));
    whole.allow_experimental();
    let whole = solve(&whole.document(analysis(json!([0.8]))));
    same(&own["cases"][0]["nodes"], &whole["cases"][0]["nodes"]);
    same(&own["cases"][0]["members"], &whole["cases"][0]["members"]);
}

/// Earthquake, gravity, and movements of the ground, together and in one document.
#[test]
fn an_earthquake_goes_with_settlements() {
    let spectrum = |combinations: Value| {
        json!({"method": "responseSpectrum", "options": {"mode_count": 3, "mass_kind": "lumped",
            "modal_combination": "cqc", "directional_combination": "srss",
            "directional_factors": [1.0], "directions": [{"direction": [1.0, 0.0, 0.0],
                "residual_acceleration": 0.0, "spectra": [{"pairs": [[0.0, 3.0], [9.0, 3.0]],
                "units": "periodSecondsAccelerationMetersPerSecondSquared", "damping": 0.05,
                "interpolation": "linear", "extrapolation": "error"}]}],
            "combinations": combinations}})
    };
    let build = || {
        let mut s = column(|s, node, dof, value| _ = s.case_settlement("moves", node, dof, value));
        s.mass(2, [900.0, 900.0, 900.0, 0.0, 0.0, 0.0])
            .mass(3, [700.0, 700.0, 700.0, 0.0, 0.0, 0.0]);
        s
    };
    let found = solve(&build().document(spectrum(json!([
        {"id": "with", "spectrum_factor": 1.0,
         "static_loads": [{"case": "load", "factor": 1.2}, {"case": "moves", "factor": -0.6}]},
        {"id": "without", "spectrum_factor": 1.0, "static_loads": [{"case": "load", "factor": 1.2}]},
        {"id": "no earthquake", "spectrum_factor": 0.0,
         "static_loads": [{"case": "load", "factor": 1.2}, {"case": "moves", "factor": -0.6}]},
    ]))));
    let linear = solve(&build().document(json!({"method": "linearStatic"})));
    let rows = &found["seismic_combinations"];
    for (node, moved) in linear["cases"][1]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        for key in ["displacements", "reactions"] {
            for dof in 0..6 {
                let of = |row: usize, side: &str| {
                    rows[row][side]["nodes"][node][key][dof].as_f64().unwrap()
                };
                let moved = moved[key][dof].as_f64().unwrap();
                for side in ["maximum", "minimum"] {
                    let scale = if key == "reactions" { 1e5 } else { 1.0 };
                    near(of(0, side) - of(1, side), -0.6 * moved, scale);
                }
                near(of(2, "maximum"), of(2, "minimum"), 1e-3);
            }
        }
    }
}

#[test]
fn what_cannot_be_combined_is_refused() {
    let linear = json!({"method": "linearStatic"});
    let mut s = beam();
    s.case_settlement("a", 2, Dof::Uy, 0.01);
    refused(
        &s.document(linear.clone()),
        "ENG-E-0010",
        "node 2, DOF Uy, is not restrained",
    );
    let mut s = beam();
    s.settlement(1, Dof::Uy, 0.01)
        .case_settlement("a", 3, Dof::Uy, 0.01);
    refused(
        &s.document(linear.clone()),
        "ENG-E-0010",
        "move them to the cases",
    );
    let mut s = beam();
    s.case_settlement("a", 3, Dof::Uy, 0.01)
        .case_settlement("a", 3, Dof::Uy, 0.01);
    refused(&s.document(linear), "ENG-E-0002", "is repeated");
    let mut s = beam();
    s.case_settlement("a", 3, Dof::Uy, 0.01)
        .allow_experimental();
    let buckling = json!({"method": "buckling.linear", "options": {"reference": {"case": "a", "factor": 1.0}, "mode_count": 1}});
    refused(
        &s.document(buckling),
        "ENG-E-0013",
        "In other methods, use that of the model",
    );
}

/// One document with everything that loads a beam chooses the bars that all of it needs: the
/// loads, a settlement, and the earthquake, where three documents choose three times.
#[test]
fn one_document_chooses_the_bars_for_every_case() {
    let mut base: Value = serde_json::from_str(include_str!(
        "../fixtures/input/valid/concrete-reinforcement.json"
    ))
    .unwrap();
    let mut design = base["concrete_design"].take();
    design["members"] = json!([{"members": [3], "section": "beam", "strength": []}]);
    design.as_object_mut().unwrap().remove("deflections");
    base["cases"][1] = json!({"name": "sinks", "loads": [],
        "prescribed": [{"node": 2, "dof": "Uz", "value": -0.02}]});
    base["combinations"] = json!([]);
    base["model"]["masses"] = json!([3, 4].map(|node| json!({"id": format!("m{node}"),
        "node": node, "values": [{"dof": "Ux", "value": 9000.0}, {"dof": "Uy", "value": 9000.0},
            {"dof": "Uz", "value": 9000.0}]})));
    let mut spectrum = json!({"method": "responseSpectrum", "options": {"mode_count": 2,
        "mass_kind": "lumped", "modal_combination": "cqc", "directional_combination": "srss",
        "directional_factors": [1.0], "directions": [{"direction": [1.0, 0.0, 0.0],
            "residual_acceleration": 0.0, "spectra": [{"pairs": [[0.0, 5.0], [9.0, 5.0]],
            "units": "periodSecondsAccelerationMetersPerSecondSquared", "damping": 0.05,
            "interpolation": "linear", "extrapolation": "error"}]}]}});
    let all = json!([
        {"id": "dead only", "spectrum_factor": 0.0, "static_loads": [{"case": "dead", "factor": 1.4}]},
        {"id": "settled", "spectrum_factor": 0.0,
         "static_loads": [{"case": "dead", "factor": 1.2}, {"case": "sinks", "factor": 1.0}]},
        {"id": "shaken", "spectrum_factor": 1.0, "static_loads": [{"case": "dead", "factor": 0.9}]},
    ]);
    let mut chosen = |rows: &[usize]| {
        let rows: Vec<_> = rows.iter().map(|i| all[*i].clone()).collect();
        let names: Vec<_> = rows.iter().map(|row| row["id"].clone()).collect();
        spectrum["options"]["combinations"] = json!(rows);
        let mut document = base.clone();
        document["analyses"] = json!([spectrum]);
        design["members"][0]["strength"] = json!(names);
        document["concrete_design"] = design.clone();
        let found = solve(&document);
        let member = &found["concrete_members"][0];
        assert_eq!(member["chosen"]["enough"], true, "{member}");
        let bars = member["chosen"]["bars"].as_array().unwrap();
        [0, 1].map(|i| bars[i]["area"].as_f64().unwrap() * bars[i]["count"].as_f64().unwrap())
    };
    let apart = [chosen(&[0]), chosen(&[1]), chosen(&[2])];
    let together = chosen(&[0, 1, 2]);
    // Each part asks for bars that another does not.
    assert!(
        apart.iter().any(|own| *own != together),
        "{apart:?} {together:?}"
    );
    for own in apart {
        assert!(
            own[0] <= together[0] && own[1] <= together[1],
            "{apart:?} {together:?}"
        );
    }
}
