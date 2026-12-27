//! `footings`: the checks of `foundations` and `concrete_design` with the forces given. See
//! `provenance/ENG-GEO-020.md`.
use engine_api::{run, CancelToken, Status};
use engine_core::math;
use serde_json::{json, Value};
use std::f64::consts::PI;

const FIXTURE: &str = include_str!("../fixtures/input/valid/footings.json");

fn document(options: &Value) -> Value {
    let mut input: Value = serde_json::from_str(FIXTURE).unwrap();
    input["analyses"][0]["options"] = options.clone();
    input
}

fn outcome(input: &Value) -> (Status, Value) {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let document = serde_json::from_str(&outcome.document).unwrap();
    (outcome.status, document)
}

fn found(input: &Value) -> Value {
    let (status, document) = outcome(input);
    assert!(
        matches!(status, Status::Ok | Status::Warning),
        "{document:#}"
    );
    document
}

#[track_caller]
fn near(actual: &Value, expected: f64, relative: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual} is not {expected}"
    );
}

/// The same forces on held nodes of a structure give the same results, to the last digit.
#[test]
fn given_forces_are_those_of_a_structure() {
    let mut input: Value = serde_json::from_str(FIXTURE).unwrap();
    let options = &mut input["analyses"][0]["options"];
    // Without the case that swings, which a structure only has from its modes.
    let cases = options["cases"].as_array_mut().unwrap();
    cases.retain(|c| c["id"] != "quake");
    for list in ["/footings", "/concrete_design/footings"] {
        let list = options.pointer_mut(list).unwrap();
        for footing in list.as_array_mut().unwrap() {
            let names = footing["strength"].as_array_mut().unwrap();
            names.retain(|n| n != "quake");
        }
    }
    let options = options.clone();
    let alone = found(&input);

    let dofs = ["Ux", "Uy", "Uz", "Rx", "Ry"];
    let mut model = document(&json!({}));
    let mut foundations = options.as_object().unwrap().clone();
    let columns = foundations.remove("columns").unwrap();
    let cases = foundations.remove("cases").unwrap();
    model["concrete_design"] = foundations.remove("concrete_design").unwrap();
    model["foundations"] = Value::Object(foundations);
    model["analyses"] = json!([{"method": "linearStatic"}]);
    for column in columns.as_array().unwrap() {
        let (id, at) = (&column["node"], &column["at"]);
        let all = json!(["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]);
        let nodes = model["model"]["nodes"].as_array_mut().unwrap();
        nodes.push(
            json!({"id": id, "dim": "D3", "coordinates": [at[0], at[1], 0],
            "dofs": all}),
        );
        let supports = model["model"]["supports"].as_array_mut().unwrap();
        supports.push(json!({"id": id.to_string(), "node": id, "restrained": all}));
    }
    // A structure needs every node on some member, and one node that moves.
    let nodes = model["model"]["nodes"].as_array_mut().unwrap();
    nodes.push(json!({"id": 4, "dim": "D3", "coordinates": [9, 0, 0], "dofs": ["Uz"]}));
    let springs = (1..=4)
        .map(|n| json!({"id": n, "nodes": [n], "kind": "spring.linear", "dof": "Uz", "k": 1.0}));
    model["model"]["springs"] = springs.collect();
    let named = cases.as_array().unwrap().iter().map(|case| {
        let loads = case["forces"].as_array().unwrap().iter().map(|f| {
            let force = f["force"].as_array().unwrap().iter();
            let zero = json!([0, 0]);
            let moment = f.get("moment").unwrap_or(&zero).as_array().unwrap().iter();
            let values = dofs.iter().zip(force.chain(moment));
            let values = values.map(|(dof, v)| json!({"dof": dof, "value": v}));
            json!({"node": f["node"], "values": values.collect::<Vec<_>>()})
        });
        json!({"name": case["id"], "loads": loads.collect::<Vec<_>>()})
    });
    model["cases"] = named.collect();
    let inside = found(&model);
    for list in ["footings", "concrete_footings"] {
        assert!(alone[list].is_array());
        assert_eq!(alone[list], inside[list], "{list}");
    }
    assert_eq!(alone["methods"], json!(["footings"]));
}

/// A case that swings against every sign of its five forces, each as a case of its own.
#[test]
fn a_swing_is_the_worst_of_its_signs() {
    let center = [12e3, -5e3, -400e3, 8e3, 20e3];
    let swing = [20e3, 15e3, 60e3, 18e3, 45e3];
    let forces = |v: [f64; 5]| json!({"node": 1, "force": &v[..3], "moment": &v[3..]});
    let run = |cases: Vec<Value>| {
        let names: Vec<Value> = cases.iter().map(|c| c["id"].clone()).collect();
        let options = json!({"columns": [{"node": 1, "at": [0, 0]}], "cases": cases,
            "footings": [{"id": "F", "node": 1, "size": [2.6, 2.2], "thickness": 0.5,
                "weight": 70e3, "depth": 1.0, "overburden": 18e3, "soil": "g",
                "strength": names}],
            "soils": [{"id": "g", "pressure": 250e3, "sliding": {"friction": 0.45},
                "bearing": {"methods": ["vesic"], "cohesion": 10e3, "friction_angle": 0.5,
                    "unit_weight": 18e3}}],
            "concrete_design": {"footings": [{"footing": "F", "size": [0.4, 0.4],
                "strength": names, "cuts": [{"direction": "along", "at": 0.5}]}]}});
        found(&document(&options))
    };
    let mut one = forces(center);
    one["force_swing"] = json!(&swing[..3]);
    one["moment_swing"] = json!(&swing[3..]);
    let swung = run(vec![json!({"id": "E", "forces": [one]})]);
    let corners = (0..32u32).map(|signs| {
        let side = |i: usize| if signs >> i & 1 == 1 { 1.0 } else { -1.0 };
        let values = std::array::from_fn(|i| center[i] + side(i) * swing[i]);
        json!({"id": signs.to_string(), "forces": [forces(values)]})
    });
    let each = run(corners.collect());
    let [swung_f, each_f] = [&swung, &each].map(|d| &d["footings"][0]);
    near(
        &swung_f["pressure"]["pressure"],
        each_f["pressure"]["pressure"].as_f64().unwrap(),
        1e-12,
    );
    for check in ["overturning", "sliding"] {
        let worst = each_f[check]["utilization"].as_f64().unwrap();
        near(&swung_f[check]["utilization"], worst, 1e-12);
    }
    // The capacity may be worse between the signs, never better.
    let used = |f: &Value| f["bearing"][0]["utilization"].as_f64().unwrap();
    assert!(used(swung_f) >= used(each_f) * (1.0 - 1e-12) && used(swung_f) < 1.05 * used(each_f));
    let cut = |d: &Value| d["concrete_footings"][0]["cuts"][0]["cases"].clone();
    for (quantity, side) in [("moment", 0), ("moment", 1), ("shear", 0), ("shear", 1)] {
        let all = cut(&each);
        let all = all.as_array().unwrap().iter();
        let all = all.map(|c| c[quantity][side].as_f64().unwrap());
        let worst = if side == 0 {
            all.fold(f64::MAX, f64::min)
        } else {
            all.fold(f64::MIN, f64::max)
        };
        near(&cut(&swung)[0][quantity][side], worst, 1e-12);
    }
}

/// Slice of 1 m of a long footing against the formulas of a strip.
#[test]
fn a_strip_has_no_ends() {
    let (width, down, turn, weight) = (1.4, 180e3, 9e3, 14e3);
    let (cohesion, angle, gamma, overburden) = (10e3, 0.5, 18e3, 18e3);
    let options = |more: Value| {
        let mut footing = json!({"id": "W", "node": 1, "size": [width, 1], "thickness": 0.4,
            "weight": weight, "strip": true, "depth": 1.0, "overburden": overburden,
            "soil": "g", "strength": ["N"], "results_by_case": true});
        for (key, value) in more.as_object().unwrap() {
            footing[key] = value.clone();
        }
        json!({"columns": [{"node": 1, "at": [0, 0]}],
            "cases": [{"id": "N", "forces": [{"node": 1, "force": [0, 0, -down],
                "moment": [0, turn]}]}],
            "footings": [footing],
            "soils": [{"id": "g", "bearing": {"methods": ["vesic", "hansen"],
                "cohesion": cohesion, "friction_angle": angle, "unit_weight": gamma}}],
            "concrete_design": {"footings": [{"footing": "W", "size": [0.25, 1],
                "strength": ["N"], "shear_distances": [0.3, 0.3]}]}})
    };
    let document_of = |options: &Value| found(&document(options));
    let results = document_of(&options(json!({})));
    let f = &results["footings"][0];
    let n = down + weight;
    near(
        &f["pressure"]["pressure"],
        n / width + turn * 6.0 / (width * width),
        1e-9,
    );
    let edges = f["cases"][0]["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 2);
    assert!(edges.iter().all(|e| e["axis"] == "across"));
    // Meyerhof's width, Prandtl and Reissner, and no shape factor. Depth over width under 1.
    let effective = width - 2.0 * turn / n;
    let tan = math::tan(angle);
    let nq = math::exp(PI * tan) * math::powi(math::tan(PI / 4.0 + angle / 2.0), 2);
    let nc = (nq - 1.0) / tan;
    let deep = 2.0 * tan * math::powi(1.0 - math::sin(angle), 2) / width;
    let (dq, dc) = (1.0 + deep, 1.0 + 0.4 / width);
    let vesic = cohesion * nc * dc
        + overburden * nq * dq
        + 0.5 * gamma * effective * 2.0 * (nq + 1.0) * tan;
    let bearing = &f["bearing"][0];
    near(&bearing["area"], effective, 1e-9);
    let given = bearing["pressure"].as_f64().unwrap();
    assert!((given / vesic - 1.0).abs() < 0.02, "{given} {vesic}");
    // A very long footing under the same load per meter tends to it.
    let mut long = options(json!({"size": [width, 2000], "strip": false,
        "weight": weight * 2000.0}));
    long["cases"][0]["forces"][0] = json!({"node": 1, "force": [0, 0, -down * 2000.0],
        "moment": [0, turn * 2000.0]});
    long.as_object_mut().unwrap().remove("concrete_design");
    let long = document_of(&long);
    for (own, other) in [(0, "vesic"), (1, "hansen")] {
        let found = &long["footings"][0]["bearing"][own];
        assert_eq!(found["method"], other);
        near(
            &f["bearing"][own]["pressure"],
            found["pressure"].as_f64().unwrap(),
            2e-3,
        );
    }
    // Only across the wall: the pressure without the weight beyond its face.
    let bending = &results["concrete_footings"][0]["bending"];
    let net = |x: f64| down / width + turn * x * 12.0 / math::powi(width, 3);
    let reach = width / 2.0 - 0.125;
    let moment = (net(0.125) + 2.0 * net(width / 2.0)) * reach * reach / 6.0;
    near(&bending[0]["moment"], moment, 1e-9);
}

#[test]
fn wrong_forces_and_strips_say_what_to_change() {
    let input: Value = serde_json::from_str(FIXTURE).unwrap();
    let base = &input["analyses"][0]["options"];
    let change = |path: &str, value: Value| {
        let mut options = base.clone();
        let (block, field) = path.rsplit_once('/').unwrap();
        options.pointer_mut(block).unwrap()[field] = value;
        options
    };
    let mut hidden = base.clone();
    hidden["piles"] = json!({});
    for (options, text) in [
        (
            change("/cases/0/forces/2/node", json!(9)),
            "node 9 is not one of `columns`",
        ),
        (
            change("/cases/0/forces", json!([])),
            "it has no forces at node 1",
        ),
        (
            change("/cases/2/forces/0/force_swing", json!([-1, 0, 0])),
            "cannot be negative",
        ),
        (change("/cases/1/id", json!("dead")), "dead"),
        (change("/footings/2/offset", json!([0, 0.2])), "slice"),
        (
            change("/cases/1/forces/2/moment", json!([5e3, 0])),
            "moment along its wall",
        ),
        (hidden, "method piles"),
    ] {
        let (status, document) = outcome(&document(&options));
        let found = document["diagnostics"].to_string();
        assert!(!matches!(status, Status::Ok | Status::Warning), "{text}");
        assert!(found.contains(text), "{text}: {found}");
    }
}
