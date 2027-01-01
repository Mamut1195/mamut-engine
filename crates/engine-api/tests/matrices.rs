//! `matrices`: its equations are those that `run` solves.
use engine_api::{matrices, run, CancelToken, Status};
use serde_json::{json, Value};
use std::path::Path;

/// Dense matrix by rows.
type Table = Vec<Vec<f64>>;

fn fixture(name: &str) -> Value {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/input/valid");
    let text = std::fs::read_to_string(folder.join(format!("{name}.json"))).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn ask(input: &Value, selection: Value) -> (Status, Value) {
    let found = matrices(
        &input.to_string(),
        &selection.to_string(),
        &CancelToken::new(),
    );
    (found.status, serde_json::from_str(&found.document).unwrap())
}

fn get(input: &Value, selection: Value) -> Value {
    let (status, found) = ask(input, selection);
    assert!(matches!(status, Status::Ok | Status::Warning), "{found}");
    found
}

fn solved(input: &Value) -> Value {
    let found = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert!(matches!(found.status, Status::Ok | Status::Warning));
    serde_json::from_str(&found.document).unwrap()
}

fn numbers(values: &Value) -> Vec<f64> {
    let values = values.as_array().unwrap().iter();
    values.map(|v| v.as_f64().unwrap()).collect()
}

fn table(entries: &Value, (rows, cols): (usize, usize), symmetric: bool) -> Table {
    let mut out = vec![vec![0.0; cols]; rows];
    let [r, c, v] = ["rows", "cols", "values"].map(|key| numbers(&entries[key]));
    for ((r, c), v) in r.iter().zip(&c).zip(&v) {
        let (r, c) = (*r as usize, *c as usize);
        out[r][c] = *v;
        if symmetric {
            assert!(c <= r);
            out[c][r] = *v;
        }
    }
    out
}

fn matrix(found: &Value) -> Table {
    let n = found["order"].as_u64().unwrap() as usize;
    table(&found["entries"], (n, n), true)
}

fn times(m: &Table, x: &[f64]) -> Vec<f64> {
    m.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}

/// Of a list of nodes of results/1 with six components each, those of the rows of `found`.
fn at_dofs(found: &Value, nodes: &Value, key: &str) -> Vec<f64> {
    let names = ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"];
    let nodes = nodes.as_array().unwrap();
    let dofs = found["dofs"].as_array().unwrap().iter();
    dofs.map(|dof| {
        let node = nodes.iter().find(|n| n["id"] == dof[0]).unwrap();
        let component = names.iter().position(|name| dof[1] == *name).unwrap();
        node[key][component].as_f64().unwrap_or(0.0)
    })
    .collect()
}

/// Compares with the size of the terms that were added to get `a`.
fn close(a: &[f64], b: &[f64], scale: f64, what: &str) {
    assert_eq!(a.len(), b.len(), "{what}");
    for (i, (a, b)) in a.iter().zip(b).enumerate() {
        assert!(
            (a - b).abs() <= 1e-9 * scale.max(1e-9),
            "{what}, {i}: {a} {b}"
        );
    }
}

fn largest(m: &Table, x: &[f64]) -> f64 {
    let rows = m.iter();
    let sums = rows.map(|row| row.iter().zip(x).map(|(a, b)| (a * b).abs()).sum());
    sums.fold(0.0, f64::max)
}

/// The linear static models among the fixtures whose stiffness is constant.
fn linear() -> Vec<(String, Value)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/input/valid");
    let mut out = vec![];
    for entry in std::fs::read_dir(folder).unwrap() {
        let name = entry.unwrap().path();
        let name = name.file_stem().unwrap().to_str().unwrap().to_owned();
        let input = fixture(&name);
        let constant = input["model"]["struts"].is_null() && !name.starts_with("semi-rigid");
        if input["analyses"][0]["method"] == "linearStatic" && constant {
            out.push((name, input));
        }
    }
    assert!(out.len() > 20);
    out
}

#[test]
fn every_part_gives_the_end_forces_of_run_by_hand() {
    let (mut frames, mut bars) = (0, 0);
    for (name, input) in linear() {
        let results = solved(&input);
        for member in results["members"].as_array().unwrap() {
            let id = &member["id"];
            let found = get(&input, json!({"part": {"member": id}, "loads": true}));
            let Some(local) = found.get("local") else {
                continue;
            };
            let (n, rows) = (
                found["order"].as_u64().unwrap() as usize,
                local["order"].as_u64().unwrap() as usize,
            );
            let t = table(&local["displacements"], (rows, n), false);
            let k = matrix(local);
            for (case, load) in results["cases"]
                .as_array()
                .unwrap()
                .iter()
                .zip(local["loads"].as_array().unwrap())
            {
                assert_eq!(case["case"], load["case"]);
                let d = times(&t, &at_dofs(&found, &case["nodes"], "displacements"));
                let loads = numbers(&load["values"]);
                let scale = loads.iter().fold(largest(&k, &d), |m, f| m.max(f.abs()));
                let forces: Vec<f64> = times(&k, &d)
                    .iter()
                    .zip(&loads)
                    .map(|(a, b)| a - b)
                    .collect();
                let members = case["members"].as_array().unwrap().iter();
                let own = members.clone().find(|m| m["id"] == *id).unwrap();
                let own = numbers(&own["end_forces_local"]);
                if own.len() == rows {
                    close(&forces, &own, scale, &format!("{name}, member {id}"));
                    frames += 1;
                } else {
                    // A bar has only its axial force, out of all the components.
                    let axial = [own[0], own[own.len() / 2]];
                    close(&forces, &axial, scale, &format!("{name}, bar {id}"));
                    bars += 1;
                }
            }
        }
    }
    assert!(frames > 100 && bars > 0, "{frames} {bars}");
}

#[test]
fn the_whole_model_balances_with_its_reactions_and_the_free_equations_with_nothing() {
    for (name, input) in linear() {
        let results = solved(&input);
        let whole = get(&input, json!({"loads": true}));
        let free = get(&input, json!({"loads": true, "free": true}));
        let (k, kf) = (matrix(&whole), matrix(&free));
        let tied = ["diaphragms", "rigid_links"].iter().any(|key| {
            input["model"][key]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        });
        for (i, case) in results["cases"].as_array().unwrap().iter().enumerate() {
            let u = at_dofs(&free, &case["nodes"], "displacements");
            let f = numbers(&free["loads"][i]["values"]);
            close(
                &times(&kf, &u),
                &f,
                largest(&kf, &u),
                &format!("{name}, free"),
            );
            if tied {
                continue;
            }
            let u = at_dofs(&whole, &case["nodes"], "displacements");
            let f = numbers(&whole["loads"][i]["values"]);
            let r: Vec<f64> = times(&k, &u).iter().zip(&f).map(|(a, b)| a - b).collect();
            let given = at_dofs(&whole, &case["nodes"], "reactions");
            close(&r, &given, largest(&k, &u), &name);
        }
    }
}

#[test]
fn the_parts_add_up_to_the_whole() {
    let input = fixture("shell-wall-slab");
    let whole = get(&input, json!({}));
    let dofs = whole["dofs"].as_array().unwrap();
    let k = matrix(&whole);
    let mut sum = vec![vec![0.0; k.len()]; k.len()];
    let parts = ["member", "shell"].iter().flat_map(|kind| {
        let list = input["model"][format!("{kind}s")].as_array();
        let list = list.into_iter().flatten();
        list.map(move |part| json!({"part": {*kind: part["id"]}}))
    });
    for part in parts {
        let part = get(&input, part);
        let at: Vec<usize> = part["dofs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|dof| dofs.iter().position(|d| d == dof).unwrap())
            .collect();
        for (i, row) in at.iter().zip(matrix(&part)) {
            for (j, value) in at.iter().zip(row) {
                sum[*i][*j] += value;
            }
        }
    }
    let scale = k.iter().flatten().fold(0.0_f64, |m, v| m.max(v.abs()));
    for (a, b) in sum.iter().zip(&k) {
        close(a, b, 1e-3 * scale, "sum");
    }
}

#[test]
fn a_bending_member_has_the_stiffness_of_the_books() {
    let model = json!({"schema": "engine-input/1", "units": "SI", "model": {
        "axes": "Z-up",
        "nodes": [
            {"id": 1, "dim": "D2", "coordinates": [0, 0, 0], "dofs": ["Ux", "Uy", "Rz"]},
            {"id": 2, "dim": "D2", "coordinates": [0, 4, 0], "dofs": ["Ux", "Uy", "Rz"]}],
        "members": [{"id": 1, "nodes": [1, 2], "section": "s", "law": "e", "element": "frame2d.euler_elastic"}],
        "sections": [{"id": "s", "properties": [{"name": "A", "value": 0.01}, {"name": "I", "value": 2e-4}]}],
        "laws": [{"name": "e", "parameters": [{"name": "E", "value": 2e11}, {"name": "rho", "value": 0}]}],
        "supports": [{"id": "a", "node": 1, "restrained": ["Ux", "Uy", "Rz"]}], "masses": []},
        "cases": [{"name": "w", "loads": []}], "combinations": [],
        "options": {}, "analyses": [{"method": "linearStatic"}]});
    let found = get(&model, json!({"part": {"member": 1}}));
    // EA/L, 12EI/L³, 6EI/L², 4EI/L, and 2EI/L.
    let (a, v, m, near, far) = (5e8, 7.5e6, 1.5e7, 4e7, 2e7);
    let local = [
        [a, 0.0, 0.0, -a, 0.0, 0.0],
        [0.0, v, m, 0.0, -v, m],
        [0.0, m, near, 0.0, -m, far],
        [-a, 0.0, 0.0, a, 0.0, 0.0],
        [0.0, -v, -m, 0.0, v, -m],
        [0.0, m, far, 0.0, -m, near],
    ];
    for (row, own) in local.iter().zip(matrix(&found["local"])) {
        close(row, &own, 1e8, "local");
    }
    // The column goes up: its axis is Y, and what bends it is along −X.
    let k = matrix(&found);
    close(&k[1], &[0.0, a, 0.0, 0.0, -a, 0.0], 1e8, "axial");
    close(&k[0], &[v, 0.0, -m, -v, 0.0, -m], 1e8, "bending");
    let free = get(&model, json!({"free": true}));
    assert_eq!(free["dofs"], json!([[2, "Ux"], [2, "Uy"], [2, "Rz"]]));
}

#[test]
fn modes_and_buckling_loads_satisfy_their_equations() {
    let input = fixture("spectrum-building");
    let results = solved(&input);
    let k = matrix(&get(&input, json!({"free": true})));
    let found = get(&input, json!({"free": true, "matrix": "mass"}));
    let m = matrix(&found);
    for mode in results["modes"].as_array().unwrap() {
        let shape = at_dofs(&found, &mode["shape"], "displacements");
        let frequency = mode["angular_frequency"].as_f64().unwrap();
        let square = frequency * frequency;
        let inertia: Vec<f64> = times(&m, &shape).iter().map(|v| v * square).collect();
        close(
            &times(&k, &shape),
            &inertia,
            1e2 * largest(&k, &shape),
            "mode",
        );
    }

    let mut input = fixture("p-delta");
    let reference = input["analyses"][0]["options"]["gravity"].clone();
    input["analyses"] = json!([{"method": "buckling.linear", "options": {
        "mode_count": 2, "reference": reference, "member_parts": 4}}]);
    input["options"] = json!({"allow_experimental": true});
    let results = solved(&input);
    let k = matrix(&get(&input, json!({"free": true})));
    let found = get(&input, json!({"free": true, "matrix": "geometric"}));
    let kg = matrix(&found);
    assert_eq!(found["joints"].as_array().unwrap().len(), 3);
    for mode in results["buckling"]["modes"].as_array().unwrap() {
        let load = mode["eigenvalue"].as_f64().unwrap();
        // The determinant of K + λ Kg changes sign at each critical load.
        let at = |factor: f64| {
            let rows = k.iter().zip(&kg);
            let sum = rows.map(|(a, b)| a.iter().zip(b).map(|(a, b)| a + factor * b).collect());
            negatives(sum.collect())
        };
        assert_eq!(at(load * (1.0 + 1e-6)), at(load * (1.0 - 1e-6)) + 1);
    }
}

/// The turns of the joints inside a member are rows of both matrices: `joints` says which. What
/// its parts share is not, because it follows from them.
#[test]
fn the_shape_inside_a_member_that_warps_satisfies_its_equation() {
    let input = fixture("buckling-thin-walled");
    let results = solved(&input);
    let found = get(&input, json!({"free": true}));
    let k = matrix(&found);
    let kg = matrix(&get(&input, json!({"free": true, "matrix": "geometric"})));
    let joints = found["joints"].as_array().unwrap();
    assert_eq!(joints.len(), 3);
    for mode in results["buckling"]["modes"].as_array().unwrap() {
        let member = &mode["members"][0];
        assert_eq!(member["end_twist_rates"].as_array().unwrap().len(), 2);
        let mut nodes = mode["shape"].as_array().unwrap().clone();
        for (joint, point) in joints.iter().zip(member["points"].as_array().unwrap()) {
            assert_eq!(joint["position"], point["position"]);
            assert!(point["twist_rate"].is_number());
            nodes.push(json!({"id": joint["node"], "displacements": point["displacements"]}));
        }
        let shape = at_dofs(&found, &json!(nodes), "displacements");
        let load = mode["eigenvalue"].as_f64().unwrap();
        let pushed: Vec<f64> = times(&kg, &shape).iter().map(|v| -v * load).collect();
        close(&times(&k, &shape), &pushed, largest(&k, &shape), "buckling");
    }
}

/// Negative pivots of a symmetric matrix.
fn negatives(mut m: Table) -> usize {
    let mut count = 0;
    for i in 0..m.len() {
        count += usize::from(m[i][i] < 0.0);
        let (above, below) = m.split_at_mut(i + 1);
        let pivot = &above[i];
        for row in below {
            let ratio = row[i] / pivot[i];
            for (value, p) in row.iter_mut().zip(pivot).skip(i) {
                *value -= ratio * p;
            }
        }
    }
    count
}

#[test]
fn second_order_balances_with_the_geometric_stiffness() {
    let input = fixture("p-delta");
    let results = solved(&input);
    let k = matrix(&get(&input, json!({"free": true})));
    let found = get(
        &input,
        json!({"free": true, "matrix": "geometric", "loads": true}),
    );
    let kg = matrix(&found);
    let options = &input["analyses"][0]["options"];
    let mut force = vec![0.0; k.len()];
    for term in ["gravity", "lateral"].map(|key| &options[key]) {
        let loads = found["loads"].as_array().unwrap().iter();
        let load = loads.clone().find(|l| l["case"] == term["case"]).unwrap();
        for (f, v) in force.iter_mut().zip(numbers(&load["values"])) {
            *f += v * term["factor"].as_f64().unwrap();
        }
    }
    let nodes = &results["combinations"][0]["results"]["nodes"];
    let u = at_dofs(&found, nodes, "displacements");
    let sum = times(&k, &u)
        .iter()
        .zip(times(&kg, &u))
        .map(|(a, b)| a + b)
        .collect::<Vec<_>>();
    assert!(largest(&kg, &u) > 0.0);
    close(&sum, &force, largest(&k, &u), "second order");
}

#[test]
fn elastic_solids_balance_with_their_loads_and_reactions() {
    let input = json!({"schema": "engine-input/1", "units": "SI", "model": {"axes": "Z-up",
        "nodes": [], "members": [], "sections": [], "laws": [], "supports": [], "masses": []},
        "cases": [], "combinations": [], "options": {"allow_experimental": true},
        "analyses": [{"method": "solids", "options": {
            "mesh": {"domain": "plane_strain", "blocks": [{"id": "b", "shape": "quad4",
                "material": "c", "corners": [[0, 0], [3, 0], [3, 0.6], [0, 0.7]], "divisions": [3, 2]}],
                "places": [{"id": "left", "line": [[0, 0], [0, 0.7]]},
                    {"id": "end", "line": [[3, 0], [3, 0.6]]}]},
            "stress": {"materials": [{"id": "c", "law": "elastic", "modulus": 3e10, "poisson": 0.2,
                    "density": 2500, "expansion": 1e-5}],
                "supports": [{"place": "left", "axes": ["x", "y"]}],
                "stages": [{"id": "s", "acceleration": [0, -9.81],
                    "forces": [{"place": "end", "force": [0, -1000]}]}]}}}]});
    let results = solved(&input);
    let state = &results["solids"]["stages"][0];
    let found = get(&input, json!({"loads": true, "free": true}));
    let k = matrix(&found);
    let u: Vec<f64> = found["dofs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|dof| {
            let axis = usize::from(dof[1] == "Uy");
            state["displacements"][dof[0].as_u64().unwrap() as usize][axis]
                .as_f64()
                .unwrap()
        })
        .collect();
    close(
        &times(&k, &u),
        &numbers(&found["loads"][0]["values"]),
        largest(&k, &u),
        "solids",
    );
    let cell = get(&input, json!({"part": {"cell": 4}}));
    assert_eq!(cell["order"], 8);
    assert!(cell.get("local").is_none());
}

#[test]
fn what_it_cannot_give_says_why() {
    let input = fixture("beam-combination");
    for (input, selection, status, code) in [
        (
            &input,
            json!({"matrix": "mass"}),
            Status::Unsupported,
            "ENG-E-0013",
        ),
        (
            &input,
            json!({"matrix": "geometric"}),
            Status::Unsupported,
            "ENG-E-0013",
        ),
        (
            &input,
            json!({"part": {"member": 999}}),
            Status::Invalid,
            "ENG-E-0003",
        ),
        (
            &input,
            json!({"part": {"cell": 0}}),
            Status::Unsupported,
            "ENG-E-0013",
        ),
        (
            &input,
            json!({"part": {"member": 1}, "free": true}),
            Status::Invalid,
            "API-E-INPUT",
        ),
        (&input, json!({"which": 1}), Status::Invalid, "API-E-INPUT"),
        (
            &fixture("semi-rigid"),
            json!({}),
            Status::Unsupported,
            "ENG-E-0013",
        ),
        (
            &fixture("pushover-hinges"),
            json!({}),
            Status::Unsupported,
            "ENG-E-0013",
        ),
    ] {
        let (found, document) = ask(input, selection);
        assert_eq!(found, status, "{document}");
        assert_eq!(document["diagnostics"][0]["code"], code);
        assert!(document.get("entries").is_none());
    }
    let cancel = CancelToken::new();
    cancel.cancel();
    let found = matrices(&input.to_string(), "{}", &cancel);
    assert_eq!(found.status, Status::Cancelled);
}
