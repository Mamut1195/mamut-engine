//! Trapezoidal and point loads through `run`, against closed forms of beam theory.
use engine_api::{run, validate, CancelToken, Status};
use engine_core::math;
use serde_json::{json, Value};

const L: f64 = 5.0;
const P: f64 = -12_000.0;
const Q: f64 = -9_000.0;

/// One horizontal member along X; the load acts along `Uy` in D2 and `Uz` in D3.
fn beam(spatial: bool, fixed: [bool; 2], release_j: bool, case: Value) -> Value {
    let dofs = if spatial {
        vec!["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]
    } else {
        vec!["Ux", "Uy", "Rz"]
    };
    let support = |end: usize| {
        let held: Vec<_> = dofs
            .iter()
            .filter(|d| match **d {
                "Ux" => end == 0,
                "Ry" | "Rz" => fixed[end] || (release_j && end == 1),
                _ => true,
            })
            .collect();
        json!({"id": format!("s{end}"), "node": end + 1, "restrained": held})
    };
    let mut member = json!({"id": 1, "nodes": [1, 2], "section": "s", "law": "m"});
    let (section, law) = if spatial {
        member["orientation"] = json!([0, 0, 1]);
        member["release_j"] = json!([false, release_j, false]);
        (
            json!({"A": 0.02, "J": 1e-4, "Iy": 3e-4, "Iz": 1e-4}),
            json!({"E": 2e11, "G": 8e10, "rho": 0}),
        )
    } else {
        member["release_j"] = json!(release_j);
        (json!({"A": 0.02, "I": 3e-4}), json!({"E": 2e11, "rho": 0}))
    };
    let list = |v: &Value| -> Vec<Value> {
        v.as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| json!({"name": k, "value": v}))
            .collect()
    };
    let dim = if spatial { "D3" } else { "D2" };
    json!({
        "schema": "engine-input/1", "units": "SI",
        "model": {
            "axes": "Z-up",
            "nodes": [
                {"id": 1, "dim": dim, "coordinates": [0, 0, 0], "dofs": dofs},
                {"id": 2, "dim": dim, "coordinates": [L, 0, 0], "dofs": dofs}],
            "members": [member],
            "sections": [{"id": "s", "properties": list(&section)}],
            "laws": [{"name": "m", "parameters": list(&law)}],
            "supports": [support(0), support(1)],
            "masses": []},
        "cases": [case], "combinations": [], "analyses": [{"method": "linearStatic"}],
        "options": {}
    })
}

fn along(spatial: bool, value: f64) -> Value {
    if spatial {
        json!([0, 0, value])
    } else {
        json!([0, value, 0])
    }
}

fn point(spatial: bool, position: f64) -> Value {
    json!({"name": "P", "loads": [], "member_point_loads": [
        {"member": 1, "position": position, "force": along(spatial, P), "moment": [0, 0, 0]}]})
}

fn solve(input: &Value) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    // Combinations of supported models carry the informative #85 warning.
    assert!(
        matches!(outcome.status, Status::Ok | Status::Warning),
        "{}",
        outcome.document
    );
    serde_json::from_str(&outcome.document).unwrap()
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * (P * L).abs(),
        "{actual} != {expected}"
    );
}

/// Bending moment as Mz of the plane beam: My has the opposite sign for a load along z.
fn moment(spatial: bool, station: &Value) -> f64 {
    let forces = &station["forces_local"];
    if spatial {
        -forces[4].as_f64().unwrap()
    } else {
        forces[5].as_f64().unwrap()
    }
}

fn extreme(member: &Value, field: &str, side: &str) -> (f64, f64) {
    let entry = member["extremes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["field"] == field)
        .unwrap();
    (
        entry[side]["value"].as_f64().unwrap(),
        entry[side]["at_station"].as_f64().unwrap(),
    )
}

#[test]
fn point_load_matches_fixed_pinned_and_released_beams() {
    let position = 0.3;
    let (a, b) = (position * L, L - position * L);
    let w = -P;
    // (ends, release, moment at i, moment at j)
    let cases = [
        (
            [true, true],
            false,
            -w * a * b * b / (L * L),
            -w * a * a * b / (L * L),
        ),
        ([false, false], false, 0.0, 0.0),
        (
            [true, false],
            false,
            -w * a * b * (L + b) / (2.0 * L * L),
            0.0,
        ),
        (
            [true, false],
            true,
            -w * a * b * (L + b) / (2.0 * L * L),
            0.0,
        ),
    ];
    for spatial in [false, true] {
        for (fixed, release, mi, mj) in cases {
            let document = solve(&beam(spatial, fixed, release, point(spatial, position)));
            let member = &document["cases"][0]["members"][0];
            let stations = member["stations"].as_array().unwrap();
            let shear = if spatial { 2 } else { 1 };
            let ri = w * b / L + (mj - mi) / L;
            close(moment(spatial, &stations[0]), mi);
            close(moment(spatial, stations.last().unwrap()), mj);
            let at = stations
                .iter()
                .position(|s| s["position"] == position)
                .unwrap();
            // Positive face: V = −Ri before the load; the next section is right after the jump.
            for (station, v) in [(&stations[at], -ri), (&stations[at + 1], w - ri)] {
                close(station["forces_local"][shear].as_f64().unwrap(), v);
                close(moment(spatial, station), mi + ri * a);
            }
            let (value, found) = extreme(
                member,
                if spatial { "My" } else { "Mz" },
                if spatial { "min" } else { "max" },
            );
            close(value.abs(), mi + ri * a);
            assert!((found - position).abs() < 1e-12);
            let reaction = &document["cases"][0]["nodes"][0]["reactions"];
            close(reaction[shear].as_f64().unwrap(), ri);
        }
    }
}

#[test]
fn point_moment_makes_the_diagram_jump() {
    let m0 = 7_000.0;
    let case = json!({"name": "M", "loads": [], "member_point_loads": [
        {"member": 1, "position": 0.4, "force": [0, 0, 0], "moment": [0, 0, m0]}]});
    let document = solve(&beam(false, [false, false], false, case));
    let member = &document["cases"][0]["members"][0];
    let (max, _) = extreme(member, "Mz", "max");
    let (min, _) = extreme(member, "Mz", "min");
    // Counterclockwise couple: reactions ±m0/L, moment m0·a/L before and −m0·b/L after.
    close(max, m0 * 0.4);
    close(min, -m0 * 0.6);
}

#[test]
fn triangular_and_partial_loads_find_the_true_maximum() {
    for spatial in [false, true] {
        let load = |start: f64, end: f64, qi: f64, qj: f64| {
            json!({"name": "Q", "loads": [], "member_trapezoidal_loads": [
                {"member": 1, "start": start, "end": end,
                 "force_per_length_start": along(spatial, qi),
                 "force_per_length_end": along(spatial, qj)}]})
        };
        let (field, side) = if spatial {
            ("My", "min")
        } else {
            ("Mz", "max")
        };
        let q = -Q;
        // Triangle 0→q: maximum qL²/(9√3) at L/√3.
        let document = solve(&beam(
            spatial,
            [false, false],
            false,
            load(0.0, 1.0, 0.0, Q),
        ));
        let (value, at) = extreme(&document["cases"][0]["members"][0], field, side);
        close(value.abs(), q * L * L / (9.0 * math::sqrt(3.0)));
        assert!((at - 1.0 / math::sqrt(3.0)).abs() < 1e-9, "{at}");
        // Uniform on [0.2, 0.6]: zero shear at a + Ri/q.
        let document = solve(&beam(spatial, [false, false], false, load(0.2, 0.6, Q, Q)));
        let ri = q * 0.4 * L * 0.6;
        let (value, at) = extreme(&document["cases"][0]["members"][0], field, side);
        close(value.abs(), ri * 0.2 * L + ri * ri / (2.0 * q));
        assert!((at - (0.2 + ri / q / L)).abs() < 1e-9, "{at}");
        // Fixed ends, triangle: qL²/30 and qL²/20.
        let document = solve(&beam(spatial, [true, true], false, load(0.0, 1.0, 0.0, Q)));
        let stations = document["cases"][0]["members"][0]["stations"]
            .as_array()
            .unwrap()
            .clone();
        close(moment(spatial, &stations[0]), -q * L * L / 30.0);
        close(moment(spatial, stations.last().unwrap()), -q * L * L / 20.0);
    }
}

#[test]
fn combinations_evaluate_every_case_at_the_sections_of_the_others() {
    let mut input = beam(false, [false, false], false, point(false, 0.3));
    input["cases"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "W", "loads": [], "member_loads": [
        {"member": 1, "force_per_length": [0, Q, 0], "moment_per_length": [0, 0, 0]}]}));
    input["combinations"] = json!([{"id": "c", "terms": [
        {"case": "P", "factor": 1.5}, {"case": "W", "factor": 1.2}]}]);
    let document = solve(&input);
    let stations = document["combinations"][0]["results"]["members"][0]["stations"]
        .as_array()
        .unwrap()
        .clone();
    let at = stations.iter().find(|s| s["position"] == 0.3).unwrap();
    let a = 0.3 * L;
    close(
        moment(false, at),
        1.5 * -P * a * 0.7 + 1.2 * -Q * a * (L - a) / 2.0,
    );
}

#[test]
fn shear_areas_add_the_timoshenko_deflection_in_their_own_plane() {
    let (e, g, tip) = (2e11, 8e10, -30_000.0);
    // (spatial, loaded DOF, area property, shear area, inertia)
    for (spatial, dof, area, shear, inertia) in [
        (false, "Uy", "Asy", 0.002, 3e-4),
        (true, "Uy", "Asy", 0.002, 1e-4),
        (true, "Uz", "Asz", 0.005, 3e-4),
    ] {
        let case = json!({"name": "T", "loads": [
            {"node": 2, "values": [{"dof": dof, "value": tip}]}]});
        let mut input = beam(spatial, [true, false], false, case);
        input["model"]["supports"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        input["model"]["supports"][0]["restrained"] = input["model"]["nodes"][0]["dofs"].clone();
        let axis = if dof == "Uy" { 1 } else { 2 };
        let deflection = |input: &Value| {
            solve(input)["cases"][0]["nodes"][1]["displacements"][axis]
                .as_f64()
                .unwrap()
        };
        let bending = tip * L * L * L / (3.0 * e * inertia);
        assert!((deflection(&input) / bending - 1.0).abs() < 1e-12);
        let properties = input["model"]["sections"][0]["properties"]
            .as_array_mut()
            .unwrap();
        properties.push(json!({"name": area, "value": shear}));
        if !spatial {
            let law = input["model"]["laws"][0]["parameters"]
                .as_array_mut()
                .unwrap();
            law.push(json!({"name": "G", "value": g}));
        }
        let expected = bending + tip * L / (g * shear);
        assert!((deflection(&input) / expected - 1.0).abs() < 1e-12);
    }
}

#[test]
fn shear_lowers_the_buckling_load_of_a_cantilever() {
    let (e, g, inertia, shear) = (2e11, 8e10, 3e-4, 0.002);
    let parts = 16;
    let mut input = beam(
        false,
        [true, false],
        false,
        json!({"name": "N", "loads": [
        {"node": parts + 1, "values": [{"dof": "Ux", "value": -1000.0}]}]}),
    );
    let dofs = json!(["Ux", "Uy", "Rz"]);
    input["model"]["nodes"] = (0..=parts)
        .map(|i| {
            json!({"id": i + 1, "dim": "D2", "dofs": dofs,
            "coordinates": [L * f64::from(i) / f64::from(parts), 0, 0]})
        })
        .collect();
    input["model"]["members"] = (1..=parts)
        .map(|i| json!({"id": i, "nodes": [i, i + 1], "section": "s", "law": "m"}))
        .collect();
    input["model"]["supports"] = json!([{"id": "a", "node": 1, "restrained": dofs}]);
    input["model"]["sections"][0]["properties"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "Asy", "value": shear}));
    input["model"]["laws"][0]["parameters"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "G", "value": g}));
    input["analyses"] = json!([{"method": "buckling.linear", "options":
        {"mode_count": 1, "reference": {"case": "N", "factor": 1.0}}}]);
    input["options"]["allow_experimental"] = json!(true);
    let factor = solve(&input)["buckling"]["modes"][0]["eigenvalue"]
        .as_f64()
        .unwrap();
    let pi = std::f64::consts::PI;
    let euler = pi * pi * e * inertia / (4.0 * L * L);
    let expected = euler / (1.0 + euler / (g * shear)) / 1000.0;
    assert!(
        (factor / expected - 1.0).abs() < 5e-5,
        "{factor} != {expected}"
    );
}

#[test]
fn rigid_arms_match_statics_and_a_shorter_beam() {
    let (e, inertia, tip, arm) = (2e11, 3e-4, -30_000.0, 0.6);
    for (spatial, dof, axis, turn) in [(false, "Uy", 1, 5), (true, "Uz", 2, 4)] {
        let case = json!({"name": "T", "loads": [
            {"node": 2, "values": [{"dof": dof, "value": tip}]}]});
        let mut input = beam(spatial, [true, false], false, case);
        input["model"]["supports"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        input["model"]["supports"][0]["restrained"] = input["model"]["nodes"][0]["dofs"].clone();
        input["model"]["members"][0]["offset_i"] = json!([arm, 0, 0]);
        let document = solve(&input);
        let case = &document["cases"][0];
        let free = L - arm;
        let deflection = case["nodes"][1]["displacements"][axis].as_f64().unwrap();
        let expected = tip * free * free * free / (3.0 * e * inertia);
        assert!((deflection / expected - 1.0).abs() < 1e-12);
        // The support takes the moment at the node; the member, the one at its end.
        close(
            case["nodes"][0]["reactions"][turn].as_f64().unwrap().abs(),
            -tip * L,
        );
        let stations = &case["members"][0]["stations"];
        close(moment(spatial, &stations[0]).abs(), -tip * free);
    }
    // Uniform load between eccentric ends: the zero of shear is at the middle of the free part.
    let mut input = beam(
        false,
        [true, true],
        false,
        json!({"name": "W", "loads": [],
        "member_loads": [{"member": 1, "force_per_length": [0, Q, 0], "moment_per_length": [0, 0, 0]}]}),
    );
    input["model"]["members"][0]["offset_i"] = json!([arm, 0.3, 0]);
    input["model"]["members"][0]["offset_j"] = json!([-arm, 0.3, 0]);
    let document = solve(&input);
    let free = L - 2.0 * arm;
    let (max, at) = extreme(&document["cases"][0]["members"][0], "Mz", "max");
    close(max, -Q * free * free / 24.0);
    close(at, 0.5);
}

#[test]
fn a_rigid_arm_on_top_of_a_column_lowers_its_buckling_load() {
    let (e, inertia, arm) = (2e11, 3e-4, 1.0);
    let parts = 16;
    let free = L - arm;
    let mut input = beam(
        false,
        [true, false],
        false,
        json!({"name": "N", "loads": [
        {"node": parts + 1, "values": [{"dof": "Ux", "value": -1000.0}]}]}),
    );
    let dofs = json!(["Ux", "Uy", "Rz"]);
    input["model"]["nodes"] = (0..=parts)
        .map(|i| {
            let x = if i == parts {
                L
            } else {
                free * f64::from(i) / f64::from(parts)
            };
            json!({"id": i + 1, "dim": "D2", "dofs": dofs, "coordinates": [x, 0, 0]})
        })
        .collect();
    input["model"]["members"] = (1..=parts)
        .map(|i| json!({"id": i, "nodes": [i, i + 1], "section": "s", "law": "m"}))
        .collect();
    input["model"]["members"][parts as usize - 1]["offset_j"] = json!([-arm, 0, 0]);
    input["model"]["supports"] = json!([{"id": "a", "node": 1, "restrained": dofs}]);
    input["analyses"] = json!([{"method": "buckling.linear", "options":
        {"mode_count": 1, "reference": {"case": "N", "factor": 1.0}}}]);
    input["options"]["allow_experimental"] = json!(true);
    let factor = solve(&input)["buckling"]["modes"][0]["eigenvalue"]
        .as_f64()
        .unwrap();
    // y = δ(1 − cos kx) and y + a·y′ = δ at the arm: k·a·sin(k·l) = cos(k·l).
    let (mut low, mut high) = (0.0, std::f64::consts::FRAC_PI_2 / free);
    for _ in 0..60 {
        let k = (low + high) / 2.0;
        let (sin, cos) = math::sin_cos(k * free);
        if k * arm * sin < cos {
            low = k
        } else {
            high = k
        }
    }
    let expected = e * inertia * low * low / 1000.0;
    assert!(
        (factor / expected - 1.0).abs() < 1e-5,
        "{factor} != {expected}"
    );
}

#[test]
fn invalid_positions_members_and_elements_are_rejected_not_omitted() {
    let rejected = |input: &Value, code: &str| {
        let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
        assert_ne!(outcome.status, Status::Ok);
        assert!(outcome.document.contains(code), "{}", outcome.document);
    };
    for position in [0.0, 1.0, -0.1, 1.5] {
        let input = beam(false, [true, false], false, point(false, position));
        rejected(&input, "ENG-E-0010");
        let found = validate(&input.to_string()).unwrap();
        assert!(found.iter().any(|d| d.code == "ENG-E-0010"));
    }
    let mut input = beam(false, [true, false], false, point(false, 0.5));
    input["cases"][0]["member_point_loads"][0]["member"] = json!(9);
    rejected(&input, "missing member 9");
    let mut input = beam(false, [true, false], false, point(false, 0.5));
    input["cases"][0]["member_point_loads"][0]["force"] = json!([0, 0, 1]);
    rejected(&input, "ENG-E-0013");
    let mut input = beam(false, [true, false], false, point(false, 0.5));
    input["model"]["members"][0]["element"] = json!("truss2d.linear");
    input["model"]["members"][0]
        .as_object_mut()
        .unwrap()
        .remove("release_j");
    input["model"]["sections"][0]["properties"] = json!([{"name": "A", "value": 0.02}]);
    rejected(&input, "ENG-E-0013");
    input["cases"][0] = json!({"name": "P", "loads": []});
    input["model"]["members"][0]["offset_i"] = json!([0.1, 0, 0]);
    rejected(&input, "Rigid offsets need a frame");
}

#[test]
fn a_combination_reports_the_maximum_of_its_own_diagram() {
    // Simply supported. M(x) = R x − q x²/2 up to the point load at 0.3 L; the maximum
    // of the sum is at neither the point load nor the middle, where each case has its own.
    for spatial in [false, true] {
        let mut input = beam(spatial, [false, false], false, point(spatial, 0.3));
        input["cases"].as_array_mut().unwrap().push(json!({
            "name": "U", "loads": [], "member_loads": [
            {"member": 1, "force_per_length": along(spatial, Q), "moment_per_length": [0, 0, 0]}]}));
        input["combinations"] = json!([{"id": "c", "terms": [
            {"case": "P", "factor": 1.5}, {"case": "U", "factor": 1.2}]}]);
        let document = solve(&input);
        let member = &document["combinations"][0]["results"]["members"][0];
        let (p, q) = (-1.5 * P, -1.2 * Q);
        // From the right end: V = 0 at y = R_j/q, with R_j = q L/2 + 0.3 p.
        let reaction = q * L / 2.0 + 0.3 * p;
        let (value, at) = if spatial {
            let (value, at) = extreme(member, "My", "min");
            (-value, at)
        } else {
            extreme(member, "Mz", "max")
        };
        close(value, reaction * reaction / (2.0 * q));
        close(at, 1.0 - reaction / q / L);
        // Each case keeps only the sections shared by all of them.
        let shared = document["cases"][0]["members"][0]["stations"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(member["stations"].as_array().unwrap().len(), shared + 1);
    }
}

#[test]
fn a_uniform_load_on_a_spatial_beam_finds_the_true_maximum() {
    // Fixed and pinned: 9 q L²/128 at 5/8 of the span.
    let case = json!({"name": "U", "loads": [], "member_loads": [
        {"member": 1, "force_per_length": along(true, Q), "moment_per_length": [0, 0, 0]}]});
    let document = solve(&beam(true, [true, false], false, case));
    let (value, at) = extreme(&document["cases"][0]["members"][0], "My", "min");
    close(-value, 9.0 * -Q * L * L / 128.0);
    close(at, 0.625);
}

#[test]
fn oblique_rigid_arms_buckle_like_very_stiff_bars() {
    // The member is inclined and its arms are not aligned with it, so its shear also
    // compresses them. The stiff bars are 10⁴ times stiffer than the member.
    let dofs = json!(["Ux", "Uy", "Rz"]);
    let factor = |stiff: bool| {
        let (from, to) = ([0.2, 0.3], [0.05, 4.5]);
        let mut points: Vec<[f64; 2]> = (0..=8)
            .map(|i| {
                let t = f64::from(i) / 8.0;
                [0, 1].map(|a| from[a] + (to[a] - from[a]) * t)
            })
            .collect();
        let (base, top) = ([0.0, 0.0], [0.4, 5.0]);
        if stiff {
            points.insert(0, base);
            points.push(top);
        } else {
            points[0] = base;
            points[8] = top;
        }
        let count = points.len();
        let mut input = beam(
            false,
            [true, false],
            false,
            json!({"name": "N", "loads": [
            {"node": count, "values": [{"dof": "Uy", "value": -1000.0}]}]}),
        );
        input["model"]["nodes"] = points
            .iter()
            .enumerate()
            .map(|(i, x)| json!({"id": i + 1, "dim": "D2", "dofs": dofs, "coordinates": [x[0], x[1], 0]}))
            .collect();
        input["model"]["members"] = (1..count)
            .map(|i| {
                let arm = stiff && (i == 1 || i == count - 1);
                json!({"id": i, "nodes": [i, i + 1], "section": if arm {"r"} else {"s"}, "law": "m"})
            })
            .collect();
        if stiff {
            input["model"]["sections"].as_array_mut().unwrap().push(json!(
                {"id": "r", "properties": [{"name": "A", "value": 200}, {"name": "I", "value": 3}]}));
        } else {
            input["model"]["members"][0]["offset_i"] = json!([0.2, 0.3, 0]);
            input["model"]["members"][7]["offset_j"] = json!([-0.35, -0.5, 0]);
        }
        input["model"]["supports"] = json!([{"id": "a", "node": 1, "restrained": dofs}]);
        input["analyses"] = json!([{"method": "buckling.linear", "options":
            {"mode_count": 1, "reference": {"case": "N", "factor": 1.0}}}]);
        input["options"]["allow_experimental"] = json!(true);
        solve(&input)["buckling"]["modes"][0]["eigenvalue"]
            .as_f64()
            .unwrap()
    };
    let (arms, bars) = (factor(false), factor(true));
    assert!((arms / bars - 1.0).abs() < 1e-4, "{arms} != {bars}");
}
