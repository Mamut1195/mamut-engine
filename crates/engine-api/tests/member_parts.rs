//! Frame members divided inside: `member_parts` of the analyses that use Kg.
use engine_api::{run, CancelToken, Results, Status, Structure};
use engine_core::math;
use serde_json::{json, Value};
use std::f64::consts::PI;

type Checked = Result<(), Box<dyn std::error::Error>>;

const L: f64 = 5.0;
const EI: f64 = 2e7;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        ((actual - expected) / expected).abs() <= tolerance,
        "{actual} != {expected}"
    );
}

/// Plane column of one member from node 1 up to node 2.
fn column() -> Structure {
    let mut s = Structure::plane();
    s.material("m", &[("E", 2e11)]);
    s.section("s", &[("A", 0.02), ("I", EI / 2e11)]);
    s.node(1, [0.0; 3]).node(2, [0.0, L, 0.0]);
    s.member(1, [1, 2], "s", "m");
    s.allow_experimental();
    s
}

fn buckling(s: &Structure, parts: usize) -> Result<Results, engine_api::AnalysisFault> {
    s.run(
        json!({"method": "buckling.linear", "options": {"mode_count": 1,
        "reference": {"case": "P", "factor": 1.0}, "member_parts": parts}}),
    )
}

#[test]
fn one_member_per_column_finds_the_four_euler_loads() -> Checked {
    use engine_api::Dof::{Rz, Ux, Uy};
    // tan x = x for the column fixed at one end and pinned at the other.
    let mixed = 4.493_409_457_909_064_f64;
    let ends: [(&[_], &[_], f64, f64); 4] = [
        (&[Ux, Uy], &[Ux], PI * PI, 6e-4),
        (&[Ux, Uy, Rz], &[], PI * PI / 4.0, 4e-5),
        (&[Ux, Uy, Rz], &[Ux], mixed * mixed, 3e-3),
        (&[Ux, Uy, Rz], &[Ux, Rz], 4.0 * PI * PI, 8e-3),
    ];
    for (bottom, top, exact, tolerance) in ends {
        let mut s = column();
        s.support(1, bottom);
        if !top.is_empty() {
            s.support(2, top);
        }
        s.node_load("P", 2, [0.0, -EI / (L * L), 0.0, 0.0, 0.0, 0.0]);
        let found = s.buckling(("P", 1.0), 1)?;
        close(found.buckling_modes()[0].factor, exact, tolerance);
        // Halving the parts divides the error by about 16.
        let finer = buckling(&s, 8)?.buckling_modes()[0].factor;
        close(finer, exact, tolerance / 12.0);
    }
    Ok(())
}

#[test]
fn a_column_that_buckles_between_fixed_ends_shows_its_shape() -> Checked {
    let mut s = column();
    s.fixed(1);
    s.support(2, &[engine_api::Dof::Ux, engine_api::Dof::Rz]);
    s.node_load("P", 2, [0.0, -1e3, 0.0, 0.0, 0.0, 0.0]);
    let found = s.buckling(("P", 1.0), 1)?;
    let mode = &found.buckling_modes()[0];
    let ids: Vec<_> = mode.shape.iter().map(|n| n.id).collect();
    assert_eq!(ids, [1, 2]);
    let largest = |values: &[f64]| values.iter().fold(0.0_f64, |a, b| a.max(b.abs()));
    let [quarter, middle, last] = &mode.members[0].points[..] else {
        panic!("four parts have three joints");
    };
    assert_eq!(
        [quarter, middle, last].map(|p| p.position),
        [0.25, 0.5, 0.75]
    );
    let sway = middle.displacements[0].abs();
    assert!(mode
        .shape
        .iter()
        .all(|n| largest(&n.displacements) < 1e-9 * sway));
    // v = 1 − cos(2πx/L).
    close(
        quarter.displacements[0] / middle.displacements[0],
        0.5,
        1e-2,
    );
    Ok(())
}

#[test]
fn the_moment_of_a_loaded_column_includes_its_own_deflection() -> Checked {
    let mut s = column();
    s.support(1, &[engine_api::Dof::Ux, engine_api::Dof::Uy]);
    s.support(2, &[engine_api::Dof::Ux]);
    let (p, q) = (0.3 * PI * PI * EI / (L * L), 1e3);
    s.node_load("G", 2, [0.0, -p, 0.0, 0.0, 0.0, 0.0]);
    s.uniform_load("G", 1, [q, 0.0, 0.0]);
    s.combination("U", &[("G", 1.0)]);
    let k = math::sqrt(p / EI);
    let exact = q / (k * k) * (1.0 / math::cos(k * L / 2.0) - 1.0);
    let found = s.p_delta_combinations()?;
    let member = found.combination("U").unwrap().member(1).unwrap();
    let (least, greatest) = member.range(engine_api::Force::Mz).unwrap();
    close(greatest.max(-least), exact, 2e-3);
    Ok(())
}

fn terms(names: &[&str], values: &[f64]) -> Value {
    let pairs = names.iter().zip(values);
    json!(pairs
        .map(|(n, v)| json!({"name": n, "value": v}))
        .collect::<Vec<_>>())
}

const A: [f64; 3] = [0.0, 0.0, 0.0];
const B: [f64; 3] = [1.0, -0.5, 5.0];
const ARMS: [[f64; 3]; 2] = [[0.1, 0.0, 0.25], [0.0, 0.2, -0.3]];

/// An inclined column of four parts, held at its top by a truss: one member with
/// `member_parts`, or four members with nodes between them.
fn inclined(by_hand: bool) -> Value {
    let all = ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"];
    let node =
        |id: u32, at: [f64; 3]| json!({"id": id, "dim": "D3", "coordinates": at, "dofs": all});
    let member = |id: u32, nodes: [u32; 2], first: bool, last: bool| {
        let mut m = json!({"id": id, "nodes": nodes, "section": "s", "law": "m", "orientation": [0.2, 0.1, 1.0]});
        if first {
            m["offset_i"] = json!(ARMS[0]);
            m["release_i"] = json!([false, true, false]);
        }
        if last {
            m["offset_j"] = json!(ARMS[1]);
        }
        m
    };
    let far = [4.0, 1.0, 5.0];
    let mut nodes = vec![node(1, A), node(2, B), node(3, far)];
    let strut =
        json!({"id": 9, "nodes": [2, 3], "section": "t", "law": "m", "element": "truss3d.linear"});
    let heat = |id: u32| json!({"member": id, "alpha_per_kelvin": 1.2e-5, "delta_t_kelvin": 20.0, "gradient_y_kelvin_per_m": 40.0, "gradient_z_kelvin_per_m": -25.0});
    let ([q0, q1], [f, m]) = (
        [[4e3, -1e3, 0.0], [1e3, 5e3, -2e3]],
        [[9e3, 7e3, -4e3], [2e3, -3e3, 1e3]],
    );
    // The varying load goes from 0.125 to 0.625: it starts and ends inside parts.
    let q = |x: f64| -> [f64; 3] {
        std::array::from_fn(|i| q0[i] + (q1[i] - q0[i]) * (x - 0.125) / 0.5)
    };
    let varying = |id: u32, start: f64, end: f64, from: [f64; 3], to: [f64; 3]| json!({"member": id, "start": start, "end": end, "force_per_length_start": from, "force_per_length_end": to});
    let point = |id: u32, position: f64| json!({"member": id, "position": position, "force": f, "moment": m});
    let top =
        json!({"node": 2, "values": [{"dof": "Uz", "value": -3e5}, {"dof": "Rz", "value": 2e3}]});
    let mut case = json!({"name": "c", "loads": [top], "self_weight": [0.0, 0.0, -9.8]});
    let mut members = vec![];
    if by_hand {
        let ids = [1, 11, 12, 13, 2];
        for (k, id) in ids.into_iter().enumerate().take(4).skip(1) {
            let at = std::array::from_fn(|i| {
                let (from, to) = (A[i] + ARMS[0][i], B[i] + ARMS[1][i]);
                from + (to - from) * k as f64 / 4.0
            });
            nodes.push(node(id, at));
        }
        for k in 0..4 {
            members.push(member(21 + k as u32, [ids[k], ids[k + 1]], k == 0, k == 3));
        }
        case["temperature_loads"] = json!([heat(21), heat(22), heat(23), heat(24)]);
        case["member_trapezoidal_loads"] = json!([
            varying(21, 0.5, 1.0, q(0.125), q(0.25)),
            varying(22, 0.0, 1.0, q(0.25), q(0.5)),
            varying(23, 0.0, 0.5, q(0.5), q(0.625)),
        ]);
        case["member_point_loads"] = json!([point(24, 0.75)]);
        let values: Vec<_> = all
            .iter()
            .zip(f.iter().chain(&m))
            .map(|(dof, value)| json!({"dof": dof, "value": value}))
            .collect();
        case["loads"]
            .as_array_mut()
            .unwrap()
            .push(json!({"node": 12, "values": values}));
    } else {
        members.push(member(21, [1, 2], true, true));
        case["temperature_loads"] = json!([heat(21)]);
        case["member_trapezoidal_loads"] = json!([varying(21, 0.125, 0.625, q0, q1)]);
        // One at a joint and the other inside the last part.
        case["member_point_loads"] = json!([point(21, 0.5), point(21, 0.9375)]);
    }
    members.push(strut);
    json!({
        "schema": "engine-input/1", "units": "SI",
        "model": {
            "axes": "Z-up", "nodes": nodes, "members": members, "masses": [],
            "sections": [
                {"id": "s", "properties": terms(&["A", "J", "Iy", "Iz", "Asy", "Asz"], &[0.02, 1e-4, 3e-4, 1e-4, 0.008, 0.01])},
                {"id": "t", "properties": terms(&["A"], &[0.001])},
            ],
            "laws": [{"name": "m", "parameters": terms(&["E", "G", "rho"], &[2e11, 8e10, 7850.0])}],
            "supports": [{"id": "a", "node": 1, "restrained": all}, {"id": "b", "node": 3, "restrained": all}],
        },
        "cases": [case],
        "combinations": [{"id": "U", "terms": [{"case": "c", "factor": 0.4}]}],
        "analyses": [{"method": "pDeltaCombinations", "options": {
            "tolerance": 1e-11, "max_iterations": 60, "member_parts": if by_hand { 1 } else { 4 }}}],
        "options": {"allow_experimental": true},
    })
}

fn solved(input: &Value) -> Result<Value, Box<dyn std::error::Error>> {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let document: Value = serde_json::from_str(&outcome.document)?;
    assert!(
        matches!(outcome.status, Status::Ok | Status::Warning),
        "{}",
        document["diagnostics"]
    );
    Ok(document)
}

#[test]
fn a_divided_member_equals_the_same_one_divided_by_hand() -> Checked {
    let (one, four) = (solved(&inclined(false))?, solved(&inclined(true))?);
    let results = |d: &Value| d["combinations"][0]["results"].clone();
    let (one_results, four) = (results(&one), results(&four));
    let numbers = |v: &Value| -> Vec<f64> { serde_json::from_value(v.clone()).unwrap() };
    let same = |a: &[f64], b: &[f64], scale: f64| {
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(b) {
            assert!((a - b).abs() <= 1e-9 * scale, "{a} != {b}");
        }
    };
    // The joints stay out of every list of nodes.
    for nodes in [&one["nodes"], &one_results["nodes"]] {
        let ids: Vec<_> = nodes.as_array().unwrap().iter().map(|n| &n["id"]).collect();
        assert_eq!(json!(ids), json!([1, 2, 3]));
    }
    for i in 0..3 {
        let of = |r: &Value, key: &str| numbers(&r["nodes"][i][key]);
        same(
            &of(&one_results, "displacements"),
            &of(&four, "displacements"),
            1e-2,
        );
        same(&of(&one_results, "reactions"), &of(&four, "reactions"), 1e6);
    }
    let find = |r: &Value, id: usize| {
        let members = r["members"].as_array().unwrap();
        members.iter().find(|m| m["id"] == id).unwrap().clone()
    };
    let whole = find(&one_results, 21);
    let stations = whole["stations"].as_array().unwrap();
    let ends = numbers(&whole["end_forces_local"]);
    let (first, last) = (find(&four, 21), find(&four, 24));
    same(&ends[..6], &numbers(&first["end_forces_local"])[..6], 1e6);
    same(&ends[6..], &numbers(&last["end_forces_local"])[6..], 1e6);
    for part in 0..4 {
        let by_hand = find(&four, 21 + part);
        let by_hand = by_hand["stations"].as_array().unwrap();
        // The load at the joint x/L = 0.5 leaves two sections there.
        let at = |x: f64| {
            stations
                .iter()
                .filter(move |s| (s["position"].as_f64().unwrap() - x).abs() < 1e-12)
        };
        for (found, expected) in [
            (at(part as f64 / 4.0).next_back(), by_hand.first()),
            (at((part + 1) as f64 / 4.0).next(), by_hand.last()),
        ] {
            let (found, expected) = (found.expect("station"), expected.expect("station"));
            let label = |s: &Value| numbers(&s["forces_local"]);
            same(&label(found), &label(expected), 1e6);
        }
    }
    Ok(())
}

#[test]
fn other_numbers_of_parts_are_rejected() {
    let mut s = column();
    s.fixed(1);
    s.node_load("P", 2, [0.0, -1.0, 0.0, 0.0, 0.0, 0.0]);
    for parts in [0, 3, 16] {
        let error = buckling(&s, parts).map(|_| ()).unwrap_err().to_string();
        assert!(error.contains("member_parts"), "{error}");
    }
}
