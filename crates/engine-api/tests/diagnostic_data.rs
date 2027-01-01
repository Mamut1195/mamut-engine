//! `diagnostics[].data`: which limit was passed, and its numbers, without reading the message.
use engine_api::{CancelToken, Structure};
use engine_core::math;
use engine_core::Dof;
use serde_json::{json, Value};

mod support;

const E: f64 = 200e9;
const I: f64 = 8e-5;

/// The first diagnostic of a document that fails, which must follow the schema.
#[track_caller]
fn failure(document: &Value) -> Value {
    let output = support::checked_run(&document.to_string(), &CancelToken::new(), |_| {});
    let mut found: Value = serde_json::from_str(&output.document).unwrap();
    found["diagnostics"][0].take()
}

/// Column of 4 m, clamped below, with mass and load at its top.
fn column() -> Structure {
    let mut s = Structure::plane();
    s.node(1, [0.0; 3]).node(2, [0.0, 4.0, 0.0]);
    s.material("steel", &[("E", E), ("rho", 7850.0)]);
    s.section("column", &[("A", 0.01), ("I", I)]);
    s.member(1, [1, 2], "column", "steel");
    s.fixed(1);
    s.allow_experimental();
    s
}

fn push(s: &mut Structure, force: [f64; 2]) -> Value {
    s.node_load("load", 2, [force[0], force[1], 0.0, 0.0, 0.0, 0.0]);
    let options = json!({"mode_count": 1, "reference": {"case": "load", "factor": 1}});
    s.document(json!({"method": "buckling.linear", "options": options}))
}

#[test]
fn too_many_modes_say_how_many_there_are() {
    // The free top has three movements.
    let options = json!({"mode_count": 9, "mass_kind": "lumped",
        "directions": [[1.0, 0.0, 0.0]]});
    let modal = json!({"method": "modal", "options": options});
    let mut s = column();
    s.mass(2, [500.0, 500.0, 0.0, 0.0, 0.0, 10.0]);
    let data = &failure(&s.document(modal))["data"];
    let expected = json!({"limit": "mode_count", "requested_modes": 9, "available_modes": 3});
    assert_eq!(*data, expected);
}

#[test]
fn a_reference_that_does_not_compress_has_no_factors() {
    for force in [[0.0, 1.0], [1.0, 0.0]] {
        let data = &failure(&push(&mut column(), force))["data"];
        let expected =
            json!({"limit": "buckling_factors", "requested_modes": 1, "positive_factors": 0});
        assert_eq!(*data, expected, "{force:?}");
    }
}

#[test]
fn a_mechanism_names_the_movement_that_nothing_holds() {
    let mut s = column();
    s.node(3, [3.0, 0.0, 0.0]).node(4, [6.0, 0.0, 0.0]);
    s.member(2, [3, 4], "column", "steel");
    s.support(3, &[Dof::Ux]).support(4, &[Dof::Uy]);
    s.node_load("load", 2, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let found = failure(&s.document(json!({"method": "linearStatic"})));
    assert_eq!(found["code"], "ENG-E-0006");
    assert_eq!(found["data"]["limit"], "free_movement");
    let (dof, cause) = (&found["data"]["dof"], found["cause"].as_str().unwrap());
    assert!(cause.contains(&format!("DOF {}", dof.as_str().unwrap())));
}

#[test]
fn a_spectrum_gives_its_periods_and_the_one_that_it_lacks() {
    let mut s = Structure::plane();
    s.node(1, [0.0; 3]).node(2, [0.0, 4.0, 0.0]);
    s.material("steel", &[("E", E)]);
    s.section("column", &[("A", 0.01), ("I", I)]);
    s.member(1, [1, 2], "column", "steel");
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Rz]);
    s.support(2, &[Dof::Uy, Dof::Rz]);
    s.mass(2, [5000.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    let table = json!({"pairs": [[1.0, 3.0], [2.0, 1.0]], "damping": 0.05,
        "units": "periodSecondsAccelerationMetersPerSecondSquared",
        "interpolation": "linear", "extrapolation": "error"});
    let options = json!({"mode_count": 1, "mass_kind": "lumped", "modal_combination": "cqc",
        "directional_combination": "srss", "directional_factors": [1.0],
        "directions": [{"direction": [1.0, 0.0, 0.0], "spectra": [table]}]});
    let found = failure(&s.document(json!({"method": "responseSpectrum", "options": options})));
    let data = &found["data"];
    assert_eq!(data["limit"], "spectrum_period", "{found}");
    assert_eq!(data["period_range"], json!([1.0, 2.0]));
    // Both ends clamped: k = 12 E I / L³.
    let stiffness = 12.0 * E * I / 64.0;
    let period = 2.0 * std::f64::consts::PI * math::sqrt(5000.0 / stiffness);
    let given = data["period"].as_f64().unwrap();
    assert!((given - period).abs() < 1e-9 * period, "{given} {period}");
}

fn concrete(change: impl FnOnce(&mut Value)) -> Value {
    let mut s = Structure::plane();
    s.node(1, [0.0; 3]).node(2, [6.0, 0.0, 0.0]);
    s.material("c", &[("E", 26e9)]);
    s.section("b", &[("A", 0.18), ("I", 5.4e-3)]);
    s.member(1, [1, 2], "b", "c");
    s.support(1, &[Dof::Ux, Dof::Uy]).support(2, &[Dof::Uy]);
    s.uniform_load("dead", 1, [0.0, -25e3, 0.0]);
    s.node_load("dead", 2, [-3e5, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let mut design = json!({
        "concretes": [{"id": "c", "curve": {"kind": "block", "stress": 21e6, "depth_ratio": 0.85},
            "service_modulus": 26e9}],
        "steels": [{"id": "s", "curve": {"kind": "elastic_plastic", "modulus": 200e9,
            "yield_stress": 420e6}, "service_modulus": 200e9}],
        "sections": [{"id": "beam", "concrete": "c",
            "shape": {"kind": "rectangle", "width": 0.3, "height": 0.6},
            "bars": [{"steel": "s", "area": 5e-4, "layout": {"kind": "points", "points":
                [[-0.24, -0.09], [-0.24, 0.09]]}}],
            "strength": {"crushing": 0.003}, "service": {}}],
        "members": [{"members": [1], "section": "beam", "strength": ["dead"],
            "service": ["dead"]}]});
    change(&mut design);
    s.concrete_design(design).allow_experimental();
    let mut found = failure(&s.document(json!({"method": "linearStatic"})));
    assert!(found["data"]["limit"].is_string(), "{found}");
    found["data"].take()
}

#[test]
fn a_slender_member_gives_its_force_and_its_buckling_load() {
    let data = concrete(|design| {
        design["members"][0]["slenderness"] = json!({"stiffness": [1e6, 1e6]});
    });
    let load = std::f64::consts::PI * std::f64::consts::PI * 1e6 / 36.0;
    assert_eq!(data["limit"], "member_buckling");
    assert_eq!(
        (&data["member_id"], &data["case"]),
        (&json!(1), &json!("dead"))
    );
    for (key, expected) in [("compression", 3e5), ("buckling_load", load)] {
        let given = data[key].as_f64().unwrap();
        assert!((given - expected).abs() < 1e-9 * expected, "{key}: {given}");
    }
}

#[test]
fn a_section_without_equilibrium_says_which_and_where() {
    // The bar is on the compressed edge, so the 300 kN cannot act 0.375 m from the center.
    let data = concrete(|design| {
        design["sections"][0]["bars"][0]["layout"]["points"] = json!([[0.2999, 0.0]]);
        design["members"][0] = json!({"members": [1], "section": "beam", "service": ["dead"]});
    });
    assert_eq!(data["limit"], "section_equilibrium", "{data}");
    assert_eq!(data["section_id"], "beam");
    assert_eq!(data["member_id"], 1);
    assert_eq!(data["force"].as_array().map(Vec::len), Some(3));
}

#[test]
fn a_history_too_long_says_how_many_rows_it_has() {
    // 400 hinges in 2000 instants; one of each four fits.
    let run = |every: usize| {
        let mut s = Structure::space();
        s.material("m", &[("E", E), ("G", 8e10)]);
        s.section("s", &[("A", 0.01), ("J", I), ("Iy", I), ("Iz", I)]);
        let point = engine_api::HingePoint {
            axial: 0.0,
            about_y: [9e4; 2],
            about_z: [9e4; 2],
        };
        let hinge = engine_api::Hinge {
            capacity: vec![point],
            exponent: 2.0,
            curve_y: vec![[0.0, 1.0]],
            curve_z: vec![[0.0, 1.0]],
            repeated: 0.0,
        };
        s.hinge("h", &hinge);
        let mut hinges = vec![];
        for i in 1..=200 {
            s.node(i, [f64::from(i), 0.0, 0.0]).fixed(i);
            s.node(1000 + i, [f64::from(i), 0.0, 3.0]);
            s.mass(1000 + i, [1e3, 1e3, 0.0, 0.0, 0.0, 0.0]);
            s.member(i, [i, 1000 + i], "s", "m")
                .hinges(Some("h"), Some("h"));
            hinges.extend(["i", "j"].map(|end| json!({"member": i, "end": end})));
        }
        s.allow_experimental();
        let options = json!({"mode_count": 1, "mass_kind": "lumped", "damping": 0.05,
            "time_step": 0.01, "direct": {"rule": "average_acceleration"},
            "history_nodes": [], "history_members": [],
            "motions": [{"direction": [1.0, 0.0, 0.0], "accelerations": vec![0.0; 2000]}],
            "nonlinear": {"tolerance": 1e-8, "max_iterations": 25, "second_order": false,
                "histories": {"every": every, "hinges": hinges}}});
        s.document(json!({"method": "timeHistory", "options": options}))
    };
    let fits = engine_api::validate(&run(4).to_string()).unwrap();
    assert!(fits.iter().all(|d| d.severity != "error"), "{fits:?}");
    let data = &failure(&run(1))["data"];
    let expected = json!({"limit": "MAX_RESULT_ROWS", "requested_rows": 800_000,
        "available_rows": 250_000});
    assert_eq!(*data, expected);
}
