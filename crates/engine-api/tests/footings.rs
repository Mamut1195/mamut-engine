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

/// Two columns that swing apart, on one footing and joined by a strap, against every combination
/// of signs, each as a case of its own.
#[test]
fn columns_that_swing_apart_are_the_worst_of_their_signs() {
    let combined = include_str!("../fixtures/input/valid/combined-foundations.json");
    let combined: Value = serde_json::from_str(combined).unwrap();
    // Forces and swings of Fx, Fy, Fz, Mx, and My. What does not swing halves the combinations.
    let centers = [
        [9e3, -6e3, -620e3, 12e3, -15e3],
        [-7e3, 4e3, -760e3, -9e3, 21e3],
    ];
    let swings = [
        [60e3, 0.0, 150e3, 35e3, 70e3],
        [50e3, 0.0, 180e3, 0.0, 90e3],
    ];
    let forces =
        |node: u64, v: [f64; 5]| json!({"node": node, "force": &v[..3], "moment": &v[3..]});
    for (names, nodes, apart) in [
        (vec!["row"], [1, 2], 5.2),
        (vec!["edge", "inner"], [3, 4], 6.0),
    ] {
        let run = |cases: Vec<Value>| {
            let ids: Vec<Value> = cases.iter().map(|c| c["id"].clone()).collect();
            let mut options = combined["foundations"].clone();
            options["concrete_design"] = combined["concrete_design"].clone();
            options["columns"] = json!([{"node": nodes[0], "at": [0, 0]},
                {"node": nodes[1], "at": [apart, 0]}]);
            options["cases"] = json!(cases);
            for (block, key) in [("", "id"), ("/concrete_design", "footing")] {
                let block = options.pointer_mut(block).unwrap();
                let list = block["footings"].as_array_mut().unwrap();
                list.retain(|f| names.iter().any(|n| f[key] == *n));
                if names.len() == 1 {
                    block.as_object_mut().unwrap().remove("straps");
                }
                let straps = block.get("straps").and_then(Value::as_array).cloned();
                for footing in block["footings"].as_array_mut().unwrap() {
                    footing["strength"] = json!(ids);
                    footing.as_object_mut().unwrap().remove("service");
                }
                if let Some(mut straps) = straps.filter(|_| key == "footing") {
                    straps[0]["strength"] = json!(ids);
                    block["straps"] = json!(straps);
                }
            }
            found(&document(&options))
        };
        let mut both = [0, 1].map(|i| forces(nodes[i], centers[i]));
        for (column, swing) in both.iter_mut().zip(&swings) {
            column["force_swing"] = json!(&swing[..3]);
            column["moment_swing"] = json!(&swing[3..]);
        }
        let swung = run(vec![json!({"id": "E", "forces": both})]);
        let moving: Vec<(usize, usize)> = (0..2)
            .flat_map(|c| (0..5).map(move |i| (c, i)))
            .filter(|&(c, i)| swings[c][i] > 0.0)
            .collect();
        let corners = (0..1u32 << moving.len()).map(|signs| {
            let mut at = centers;
            for (bit, &(c, i)) in moving.iter().enumerate() {
                at[c][i] += if signs >> bit & 1 == 1 { 1.0 } else { -1.0 } * swings[c][i];
            }
            let all = [0, 1].map(|c| forces(nodes[c], at[c]));
            json!({"id": signs.to_string(), "forces": all})
        });
        let each = run(corners.collect());
        // The capacity may be worse between the signs, never better.
        let compare = |path: &str, above: f64| {
            let [own, worst] = [&swung, &each].map(|d| {
                let value = d.pointer(path).and_then(Value::as_f64);
                value.unwrap_or_else(|| panic!("{path}: {d:#}"))
            });
            assert!(
                own >= worst * (1.0 - 1e-5) && own <= worst * (1.0 + above),
                "{path}: {own} is not {worst}"
            );
        };
        for f in 0..names.len() {
            assert!(each["footings"][f].get("unstable").is_none());
            compare(&format!("/footings/{f}/pressure/pressure"), 1e-9);
            compare(&format!("/footings/{f}/overturning/utilization"), 1e-9);
            compare(&format!("/footings/{f}/sliding/utilization"), 1e-9);
            compare(&format!("/footings/{f}/bearing/0/utilization"), 0.05);
        }
        let concrete = &each["concrete_footings"];
        for f in 0..concrete.as_array().unwrap().len() {
            for b in 0..concrete[f]["bending"].as_array().unwrap().len() {
                compare(&format!("/concrete_footings/{f}/bending/{b}/moment"), 1e-9);
            }
        }
        if names.len() == 2 {
            compare("/concrete_straps/0/strength/utilization", 1e-9);
        }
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

/// A strip settles as the whole footing that it is a slice of, also beside another one.
#[test]
fn a_strip_settles_with_its_whole_length() {
    let run = |slice: bool| {
        let (length, share) = if slice { (1.0, 1.0) } else { (12.0, 12.0) };
        let mut wall = json!({"id": "W", "node": 1, "size": [1.4, length], "thickness": 0.4,
            "weight": 14e3 * share, "overburden": 18e3, "along": [0, 1, 0]});
        if slice {
            wall["strip"] = json!(true);
            wall["strip_length"] = json!(12);
        }
        let options = json!({"columns": [{"node": 1, "at": [0, 0]}, {"node": 2, "at": [0, 5]}],
            "cases": [{"id": "D", "forces": [{"node": 1, "force": [0, 0, -180e3 * share]},
                {"node": 2, "force": [0, 0, -500e3]}]}],
            "footings": [wall, {"id": "P", "node": 2, "size": [2, 2], "thickness": 0.5,
                "overburden": 18e3}],
            "settlement": {"service": ["D"], "layers": [{"thickness": 6, "modulus": 20e6,
                "poisson": 0.3, "unit_weight": 18e3}]}});
        found(&document(&options))["footings"].clone()
    };
    let (slice, whole) = (run(true), run(false));
    for path in [
        "/0/settlement/total",
        "/1/settlement/total",
        "/0/distortion/slope",
    ] {
        let expected = whole.pointer(path).unwrap().as_f64().unwrap();
        assert!(expected > 0.0);
        near(slice.pointer(path).unwrap(), expected, 1e-12);
    }
}

/// 400 kN on 2 × 2 m with 100 kN·m, and a swing that tips it toward one side and not toward the
/// other: what the ground does in the sense that stands is not the worst of that case.
#[test]
fn a_case_that_falls_is_not_the_largest_of_any_check() {
    let option = |area: f64| {
        json!({"area": area, "layout": {"kind": "points",
            "points": [[-0.25, -0.18], [0.25, -0.18], [-0.25, 0.18], [0.25, 0.18]]}})
    };
    let run = |sense: f64, swing: f64, names: Value| {
        let force = json!([0, 0, -400e3]);
        let fixed = json!({"node": 1, "force": force, "moment": [0, sense * 100e3]});
        let mut moved = fixed.clone();
        moved["moment_swing"] = json!([0, swing]);
        let options = json!({"columns": [{"node": 1, "at": [0, 0]}, {"node": 2, "at": [5, 0]}],
            "cases": [{"id": "a", "forces": [fixed, {"node": 2, "force": force}]},
                {"id": "b", "forces": [moved, {"node": 2, "force": force}]},
                {"id": "tips", "forces": [
                    {"node": 1, "force": force, "moment": [0, sense * 450e3]},
                    {"node": 2, "force": force}]}],
            "footings": [
                {"id": "F", "node": 1, "size": [2, 2], "thickness": 0.5, "depth": 1,
                    "overburden": 0, "soil": "g", "strength": names, "results_by_case": true},
                {"id": "G", "node": 2, "size": [2, 2], "thickness": 0.5, "overburden": 0}],
            "soils": [{"id": "g", "pressure": 300e3, "sliding": {"friction": 0.45},
                "bearing": {"methods": ["meyerhof"], "cohesion": 10e3, "friction_angle": 0.5,
                    "unit_weight": 18e3}}],
            "settlement": {"service": ["a", "tips"], "layers": [
                {"thickness": 6, "modulus": 20e6, "poisson": 0.3, "unit_weight": 18e3}]},
            "concrete_design": {"footings": [{"footing": "F", "size": [0.4, 0.4],
                    "strength": names, "sections": ["s", "s"], "results_by_case": true}],
                "concretes": [{"id": "c",
                    "curve": {"kind": "block", "stress": 20e6, "depth_ratio": 0.8}}],
                "steels": [{"id": "s",
                    "curve": {"kind": "elastic_plastic", "modulus": 2e11, "yield_stress": 4e8}}],
                "sections": [{"id": "s", "concrete": "c",
                    "shape": {"kind": "rectangle", "width": 0.5, "height": 1},
                    "bars": [{"steel": "s", "options": [option(1e-4), option(3e-4)]}],
                    "strength": {"crushing": 0.003}}]}});
        let all = found(&document(&options));
        [
            all["footings"][0].clone(),
            all["concrete_footings"][0].clone(),
            all["footings"][1].clone(),
        ]
    };
    for sense in [1.0, -1.0] {
        // At 310 kN·m the other sense stands with 281 kPa under 300; at 400, with 533.
        for swing in [310e3, 400e3] {
            let [ground, concrete, _] = run(sense, swing, json!(["a", "b"]));
            assert_eq!(ground["unstable"], json!(["b", "tips"]));
            assert_eq!(concrete["unstable"], json!(["b"]));
            // 400 / 4 + 100 · 6 / 8 kPa.
            near(&ground["pressure"]["pressure"], 175e3, 1e-12);
            for check in [
                &ground["pressure"],
                &ground["contact"],
                &ground["bearing"][0],
            ] {
                assert_eq!(check["from"], "a", "{check}");
            }
            // The failure itself is there: the swing and 100 kN·m against 400 kN at 1 m.
            assert_eq!(ground["overturning"]["from"], "b");
            near(
                &ground["overturning"]["utilization"],
                (swing + 100e3) / 400e3,
                1e-12,
            );
            let case = &ground["cases"][1];
            assert!(
                case["stable"] == false && case.get("pressure").is_none(),
                "{case}"
            );
            // ∫ (100 + 75 x)(x − 0.2) from the face at 0.2 m to the edge at 1 m.
            let along = &concrete["bending"][0];
            assert_eq!(along["from"], "a");
            near(&along["moment"], 49.6e3, 1e-9);
            assert_eq!(concrete["chosen"]["along"]["bars"][0]["option"], 1);
            let case = &concrete["cases"][1];
            assert!(
                case["stable"] == false && case["bending"] == json!([]),
                "{case}"
            );
        }
        // Without any case that stands, nothing looks as if it resisted, nor has bars.
        let [ground, concrete, other] = run(sense, 310e3, json!(["b"]));
        assert_eq!(ground["unstable"], json!(["b", "tips"]));
        for check in ["pressure", "contact", "bearing"] {
            assert!(ground.get(check).is_none(), "{ground}");
        }
        assert_eq!(concrete["unstable"], json!(["b"]));
        assert!(concrete.get("chosen").is_none() && concrete["bending"] == json!([]));
        // The footing that tips settles in no sense, and its neighbor still does.
        assert_eq!(ground["settlement"]["from"], "a");
        assert_eq!(ground["distortion"]["from"], "a");
        assert!(other["settlement"].is_object() && other.get("unstable").is_none());
    }
}

/// Groups of piles take the same forces: those given, as loads of the method `piles`, and those
/// that swing, as every combination of their signs.
#[test]
fn groups_of_piles_take_given_forces() {
    let pile = |id: &str, x: f64, y: f64| json!({"id": id, "head": "h", "at": [x, y, -0.6]});
    let group = json!({"id": "G", "columns": [{"id": "C", "at": [0, 0, 0]}],
        "heads": [{"id": "h", "axial": 200e6, "lateral": [{"displacement": 10e6}],
            "tension": "same", "resisted": {"compression": 800e3, "tension": 300e3}}],
        "piles": [pile("1", 1.0, 0.8), pile("2", -1.0, 0.8), pile("3", -1.0, -0.8),
            pile("4", 1.0, -0.8)]});
    let run = |cases: Vec<Value>| {
        let names: Vec<Value> = cases.iter().map(|c| c["id"].clone()).collect();
        let options = json!({"columns": [{"node": 7, "at": [3, 2]}], "cases": cases,
            "piles": {"groups": [group], "group_supports": [{"group": "G",
                "columns": [{"node": 7}], "loads": names}]}});
        found(&document(&options))["pile_groups"][0].clone()
    };
    let (center, swing) = (
        [12e3, -5e3, -900e3, 8e3, 20e3],
        [40e3, 30e3, 90e3, 25e3, 60e3],
    );
    let forces = |v: [f64; 5]| json!({"node": 7, "force": &v[..3], "moment": &v[3..]});
    let still = run(vec![json!({"id": "D", "forces": [forces(center)]})]);
    let mut alone = document(&json!({"groups": [group], "group_loads": [{"group": "G",
        "loads": [{"id": "D", "forces": [{"column": "C",
            "force": [12e3, -5e3, -900e3], "moment": [8e3, 20e3, 0]}]}]}]}));
    alone["analyses"][0]["method"] = json!("piles");
    assert_eq!(still, found(&alone)["pile_groups"][0]);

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
    for i in 0..4 {
        let path = format!("/piles/{i}/compression/utilization");
        let worst = each.pointer(&path).unwrap().as_f64().unwrap();
        near(swung.pointer(&path).unwrap(), worst, 1e-12);
    }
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
    let mut bare = base.clone();
    bare["footings"] = json!([]);
    bare.as_object_mut().unwrap().remove("concrete_design");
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
        (bare, "at least one of `footings`, or `piles`"),
        (change("/footings/0/strip_length", json!(9)), "of a `strip`"),
    ] {
        let (status, document) = outcome(&document(&options));
        let found = document["diagnostics"].to_string();
        assert!(!matches!(status, Status::Ok | Status::Warning), "{text}");
        assert!(found.contains(text), "{text}: {found}");
    }
}
