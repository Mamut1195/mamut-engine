//! `cableNetwork` against trusses and cables worked by hand; see `provenance/ENG-ELM-013.md`.
use engine_api::{run, validate, CancelToken, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/cable-network.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn document(options: &Value) -> Value {
    let mut input = fixture();
    input["analyses"][0]["options"] = options.clone();
    input
}

fn outcome(input: &Value, status: Status) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, status, "{}", outcome.document);
    serde_json::from_str(&outcome.document).unwrap()
}

/// Results of one net.
fn solve(net: Value) -> Value {
    outcome(&document(&json!({"networks": [net]})), Status::Ok)["cable_networks"][0].take()
}

fn close(actual: &Value, expected: f64, tolerance: f64) {
    let value = actual.as_f64().unwrap_or_else(|| panic!("{actual}"));
    assert!(
        (value - expected).abs() <= tolerance,
        "{value} is not {expected}"
    );
}

/// Load at the top of the first truss of the fixture when it goes down by `w`, over 1 kN.
fn load_at(w: f64) -> f64 {
    let long = math::hypot(5.0, 0.5);
    let now = math::hypot(5.0, 0.5 - w);
    2.0 * 2e8 * (long - now) / long * (0.5 - w) / now / 1e3
}

#[test]
fn snap_of_a_shallow_truss_under_each_control() {
    let net = &outcome(&fixture(), Status::Ok)["cable_networks"][0];
    // dP/dw = 0 where l³ = L b².
    let l = math::cbrt(math::hypot(5.0, 0.5) * 25.0);
    let limit = 0.5 - math::sqrt(l * l - 25.0);
    let [steps, held, path] = [0, 1, 2].map(|i| &net["cases"][i]);

    let points = steps["points"].as_array().unwrap();
    let passed: Vec<_> = points.iter().map(|p| &p["passed_critical"]).collect();
    assert_eq!(json!(passed), json!([false, false, true]));
    for (point, factor) in points.iter().zip([40.0, 70.0, 80.0]) {
        let down = -point["nodes"][2]["displacement"][2].as_f64().unwrap();
        assert!((load_at(down) - factor).abs() < 1e-6);
        // Each support takes half.
        close(&point["nodes"][0]["reaction"][2], 500.0 * factor, 1e-3);
    }

    // The first point is the start; the last one is complete.
    let points = held["points"].as_array().unwrap();
    for (point, w) in points[1..].iter().zip([0.2, 0.5, 1.1]) {
        close(&point["load_factor"], load_at(w), 1e-6);
        assert_eq!(
            point["nodes"].as_array().unwrap().last().unwrap()["node"],
            "top"
        );
    }
    assert!(points[1].get("members").is_none() && points[3].get("members").is_some());

    let critical = path["critical"].as_array().unwrap();
    assert_eq!(critical.len(), 2);
    for (critical, w) in critical.iter().zip([limit, 1.0 - limit]) {
        assert_eq!(critical["kind"], "limit");
        close(&critical["load_factor"], load_at(w), 1e-7);
        close(&critical["nodes"][2]["displacement"][2], -w, 1e-7);
    }

    // The bars are shortest when flat, where the displacement was held.
    let long = math::hypot(5.0, 0.5);
    let flat = 2e8 * (5.0 - long) / long;
    let worst = &net["members"][0]["compression"];
    close(&worst["force"], flat, 1e-3);
    assert_eq!(worst["from"], "held");
    close(&worst["utilization"], -flat / 7e5, 1e-9);
}

#[test]
fn a_steep_truss_leaves_its_path_to_both_sides() {
    let net = &outcome(&fixture(), Status::Ok)["cable_networks"][1];
    let case = &net["cases"][0];
    let long = math::sqrt(10.0);
    // It bends to one side where l³ = L z², with z² = l² − 1.
    let critical = &case["critical"][0];
    assert_eq!(critical["kind"], "bifurcation");
    let z = 3.0 + critical["nodes"][2]["displacement"][2].as_f64().unwrap();
    let l = math::hypot(1.0, z);
    assert!((l * l * l - long * z * z).abs() < 1e-7);
    let ends = [0, 1].map(|i| {
        let branch = &case["branches"][i];
        let points = branch["points"].as_array().unwrap();
        assert_eq!(points.len(), 11);
        points[10]["nodes"][2]["displacement"].clone()
    });
    let x = ends[0][0].as_f64().unwrap();
    assert!(x.abs() > 0.05);
    close(&ends[1][0], -x, 1e-9);
    close(&ends[1][2], ends[0][2].as_f64().unwrap(), 1e-9);
}

/// Forces, weights, temperature, and settlements between supports, where nothing is free.
#[test]
fn members_between_supports_by_hand() {
    let net = json!({"id": "n",
        "nodes": [
            {"id": "a", "position": [0, 0, 0], "fixed": ["x", "y", "z"]},
            {"id": "b", "position": [0, 0, -2], "fixed": ["x", "y", "z"]},
            {"id": "c", "position": [4, 0, 0], "fixed": ["x", "y", "z"]}],
        "members": [
            // Folded: 6 m hang from a, and 4 m from b.
            {"id": "folded", "kind": "cable", "nodes": ["a", "b"], "ea": 1e13,
                "unstressed_length": 10, "weight": 30, "expansion": 0},
            {"id": "tie", "kind": "bar", "nodes": ["a", "c"], "ea": 1e6, "force": 500,
                "weight": 20, "expansion": 1e-5}],
        "loads": [{"id": "snow", "members": [{"member": "folded", "load": [0, 0, -15]}]}],
        "cases": [
            {"id": "plain", "weight_factor": 1},
            {"id": "snow", "weight_factor": 1, "variable": [{"load": "snow", "factor": 2}],
                "control": {"method": "load", "factors": [0, 1]}},
            {"id": "moved", "weight_factor": 0, "temperature_change": 20,
                "settlements": [{"node": "c", "displacement": [0.001, 0, 0]}]}]});
    let found = solve(net);
    let points = |case: usize| &found["cases"][case]["points"];
    let plain = &points(0)[0];
    close(&plain["members"][0]["forces"][0], 180.0, 1e-6);
    close(&plain["members"][0]["forces"][1], 120.0, 1e-6);
    close(&plain["members"][1]["forces"][0], 500.0, 1e-9);
    // Half of the tie, 4 m × 20 N/m less its stretch, rests on each support.
    let half = 10.0 * 4.0 / 1.0005;
    close(&plain["nodes"][2]["reaction"][2], half, 1e-9);
    close(&plain["nodes"][2]["reaction"][0], 500.0, 1e-9);
    // Twice 15 N/m more.
    close(&points(1)[1]["members"][0]["forces"][0], 360.0, 1e-6);
    let cut = 4.0 / 1.0005 * (1.0 + 2e-4);
    let moved = &points(2)[0]["members"][1]["forces"][1];
    close(moved, 1e6 * (4.001 - cut) / cut, 1e-6);
    assert_eq!(found["members"][0]["tension"]["from"], "snow");
    assert!(found["members"][0].get("compression").is_none());
}

fn cross(form: Value, member: Value) -> Value {
    let support = |id: &str, position: [f64; 3]| {
        json!({"id": id, "position": position,
        "fixed": ["x", "y", "z"]})
    };
    let members: Vec<_> = ["a", "b", "c"]
        .iter()
        .zip([2000.0, 3000.0, 4000.0])
        .map(|(id, value)| {
            let mut one = json!({"id": id, "kind": "cable", "nodes": [id, "m"], "ea": 1e7});
            for (key, scale) in member.as_object().unwrap() {
                one[key] = json!(value * scale.as_f64().unwrap());
            }
            one
        })
        .collect();
    json!({"id": "cross",
        "nodes": [support("a", [0.0, 0.0, 2.0]), support("b", [10.0, 0.0, 1.0]),
            support("c", [3.0, 8.0, 0.0]), {"id": "m", "position": [4, 3, 0]}],
        "members": members,
        "loads": [{"id": "p", "nodes": [{"node": "m", "force": [0, 100, -1000]}]}],
        "form": form,
        "cases": [{"id": "same", "constant": [{"load": "p", "factor": 1}]}]})
}

/// The cases start from the shape found: with the loads of the form nothing moves.
fn stays(found: &Value) {
    let point = &found["cases"][0]["points"][0];
    for (member, formed) in [0, 1, 2].map(|i| (&point["members"][i], &found["form"]["members"][i]))
    {
        close(
            &member["forces"][0],
            formed["force"].as_f64().unwrap(),
            1e-3,
        );
        let (length, force) = (&formed["length"], &formed["force"]);
        let cut = length.as_f64().unwrap() / (1.0 + force.as_f64().unwrap() / 1e7);
        close(&formed["unstressed_length"], cut, 1e-9);
    }
    for axis in 0..3 {
        close(&point["nodes"][3]["displacement"][axis], 0.0, 1e-6);
    }
}

#[test]
fn shapes_by_hand_and_the_cases_on_them() {
    let loads = json!([{"load": "p", "factor": 1}]);
    let form = json!({"method": "force_density", "loads": loads});
    let found = solve(cross(form, json!({"force_density": 1.0})));
    // m = (Σ q x + p)/Σq.
    let by_hand = [42.0 / 9.0, 32.1 / 9.0, 6.0 / 9.0];
    for (axis, value) in by_hand.iter().enumerate() {
        close(&found["form"]["nodes"][3]["position"][axis], *value, 1e-12);
    }
    let length = math::hypot(math::hypot(by_hand[0], by_hand[1]), 2.0 - by_hand[2]);
    close(&found["form"]["members"][0]["force"], 2000.0 * length, 1e-8);
    stays(&found);

    let form = json!({"method": "force_density", "loads": loads,
        "conditions": [{"member": "a", "force": 15000}, {"member": "c", "length": 4}]});
    let found = solve(cross(form, json!({"force_density": 1.0})));
    close(&found["form"]["members"][0]["force"], 15e3, 1e-4);
    close(&found["form"]["members"][2]["length"], 4.0, 1e-8);
    stays(&found);

    let form = json!({"method": "relaxation", "loads": loads});
    let found = solve(cross(form, json!({"force": 2.0})));
    let at = &found["form"]["nodes"][3]["position"];
    let mut sum = [0.0, 100.0, -1000.0];
    let supports = [[0.0, 0.0, 2.0], [10.0, 0.0, 1.0], [3.0, 8.0, 0.0]];
    for (support, force) in supports.iter().zip([4e3, 6e3, 8e3]) {
        let d: [f64; 3] = std::array::from_fn(|i| support[i] - at[i].as_f64().unwrap());
        let length = math::sqrt(d.iter().map(|v| v * v).sum());
        for (sum, d) in sum.iter_mut().zip(d) {
            *sum += force * d / length;
        }
    }
    assert!(sum.iter().all(|s| s.abs() < 1e-2), "{sum:?}");
    stays(&found);
}

#[test]
fn a_path_without_equilibrium_stops_with_a_warning() {
    let mut options = fixture()["analyses"][0]["options"].take();
    let net = &mut options["networks"][0];
    for member in [0, 1] {
        net["members"][member]["acts"] = json!("compression");
        net["members"][member]
            .as_object_mut()
            .unwrap()
            .remove("tension_resistance");
    }
    // Loose struts cannot hold a pull.
    net["cases"] = json!([{"id": "pulled", "variable": [{"load": "push", "factor": 1}],
        "control": {"method": "load", "factors": [10, -10]}}]);
    let found = outcome(&document(&json!({"networks": [net]})), Status::Warning);
    assert_eq!(found["diagnostics"][0]["code"], "API-W-PATH-STOPPED");
    let case = &found["cable_networks"][0]["cases"][0];
    assert_eq!(case["points"].as_array().unwrap().len(), 1);
    assert!(case["stopped"].is_string());
}

/// In kN and m.
#[test]
fn units_of_the_facade() {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.allow_experimental();
    let found = s.run(fixture()["analyses"][0].take()).unwrap();
    let si = outcome(&fixture(), Status::Ok);
    let same = |actual: f64, size: f64, value: &Value| {
        let value = value.as_f64().unwrap();
        assert!(
            (actual * size - value).abs() <= 1e-12 * value.abs(),
            "{actual} {value}"
        );
    };
    let (mast, plain) = (&found.cable_networks[2], &si["cable_networks"][2]);
    let (point, plain_point) = (&mast.cases[1].points[0], &plain["cases"][1]["points"][0]);
    same(
        point.members[1].forces[1],
        1e3,
        &plain_point["members"][1]["forces"][1],
    );
    same(
        point.members[1].sag.unwrap(),
        1.0,
        &plain_point["members"][1]["sag"],
    );
    same(
        point.nodes[0].reaction.unwrap()[2],
        1e3,
        &plain_point["nodes"][0]["reaction"][2],
    );
    same(
        point.nodes[1].displacement[0],
        1.0,
        &plain_point["nodes"][1]["displacement"][0],
    );
    assert!(point.is_stable());
    let peak = mast.members[1].tension.as_ref().unwrap();
    same(peak.force, 1e3, &plain["members"][1]["tension"]["force"]);
    let (form, plain) = (
        found.cable_networks[3].form.as_ref(),
        &si["cable_networks"][3]["form"],
    );
    let density = form.unwrap().members[0].force_density.unwrap();
    same(density, 1e3, &plain["members"][0]["force_density"]);
}

#[test]
fn errors_name_the_net_and_the_field() {
    let bad = |path: &str, value: Value, code: &str, words: &str| {
        let mut input = fixture();
        let (parent, key) = path.rsplit_once('/').unwrap();
        let options = &mut input["analyses"][0]["options"];
        options.pointer_mut(parent).unwrap()[key] = value;
        let found = outcome(&input, Status::Invalid);
        assert!(found.get("cable_networks").is_none());
        let report = validate(&input.to_string()).unwrap();
        assert_eq!(report[0].code, code, "{report:?}");
        assert!(
            report[0].cause.contains(words),
            "{report:?}\nhas no\n{words}"
        );
    };
    let (invalid, missing) = ("ENG-E-0010", "ENG-E-0003");
    for (path, value, code, words) in [
        (
            "/networks/2/members/1/unstressed_length",
            json!(70),
            invalid,
            "network mast: member n: give `force` or `unstressed_length`",
        ),
        (
            "/networks/2/members/1/acts",
            json!("both"),
            invalid,
            "member n: `acts` is only for bars",
        ),
        (
            "/networks/2/members/1/nodes",
            json!(["south", "head"]),
            missing,
            "member n: node south is missing",
        ),
        (
            "/networks/2/cases",
            json!([{"id": "still"}]),
            missing,
            "case still: it needs `weight_factor`",
        ),
        (
            "/networks/2/cases/1/settlements",
            json!([{"node": "head", "displacement": [0, 0, 0.1]}]),
            invalid,
            "node head has a settlement in a direction that is not `fixed`",
        ),
        (
            "/networks/0/cases/0/variable",
            json!([]),
            invalid,
            "case steps: `control` needs `variable`",
        ),
        (
            "/networks/0/cases/1/control",
            json!({"method": "displacement", "node": "L", "axis": "z", "targets": [1]}),
            invalid,
            "case held: control: node L is held along z",
        ),
        (
            "/networks/3/members/0/force",
            json!(100),
            invalid,
            "`force` comes from the form by force_density",
        ),
        (
            "/networks/0/nodes/2/fixed",
            json!(["y", "w"]),
            invalid,
            "node top: `fixed` takes x, y, and z",
        ),
    ] {
        bad(path, value, code, words);
    }
    // More results than fit.
    let mut input = fixture();
    let control = &mut input["analyses"][0]["options"]["networks"][0]["cases"][2]["control"];
    control["steps"] = json!(10_000_000);
    let found = outcome(&input, Status::Invalid);
    assert!(found.to_string().contains("MAX_RESULT_ROWS"));
}
