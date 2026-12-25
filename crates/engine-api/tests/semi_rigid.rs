//! Elastic ends of members, and `semi_rigid` joints that give their stiffness to the analysis,
//! against solutions by hand; see `provenance/ENG-CNX-002.md`.
use engine_api::{run, CancelToken, Status, Structure};
use engine_core::math;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/semi-rigid.json");
const EI: f64 = 2e7;
const L: f64 = 5.0;

fn parse(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn outcome(input: &Value, status: Status) -> Value {
    let outcome = run(&input.to_string(), &CancelToken::new(), |_| {});
    let document = parse(&outcome.document);
    assert_eq!(outcome.status, status, "{}", document["diagnostics"]);
    document
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn near(a: f64, b: f64, relative: f64) {
    assert!((a - b).abs() <= relative * b.abs(), "{a} is not {b}");
}

/// Plane column on a joint of stiffness `c`, free at the top.
fn column(c: f64, load: [f64; 2]) -> Structure {
    let mut s = Structure::plane();
    s.allow_experimental();
    s.material("m", &[("E", 2e11)]);
    s.section("s", &[("A", 0.02), ("I", EI / 2e11)]);
    s.node(1, [0.0; 3]).node(2, [0.0, L, 0.0]);
    s.member(1, [1, 2], "s", "m")
        .spring_i([None, None, Some(c)]);
    s.fixed(1);
    s.node_load("P", 2, [load[0], load[1], 0.0, 0.0, 0.0, 0.0]);
    s
}

/// `βL tan βL = cL/EI`.
#[test]
fn a_column_on_an_elastic_joint_buckles_at_its_exact_load() {
    let c = 3e6;
    let (mut low, mut high) = (0.0, std::f64::consts::FRAC_PI_2);
    for _ in 0..80 {
        let x = 0.5 * (low + high);
        if x * math::sin(x) < c * L / EI * math::cos(x) {
            low = x;
        } else {
            high = x;
        }
    }
    let exact = low * low * EI / (L * L);
    let s = column(c, [0.0, -1.0]);
    let factor = |parts: usize| {
        let options = json!({"mode_count": 1, "member_parts": parts,
            "reference": {"case": "P", "factor": 1.0}});
        let found = s.run(json!({"method": "buckling.linear", "options": options}));
        found.unwrap().buckling_modes()[0].factor
    };
    near(factor(1), exact, 1e-3);
    near(factor(8), exact, 1e-6);
}

/// From `EI y″ + P y = P Δ + H (L − x)`, with the turn of the joint at the base:
/// `M₀ = H tan(βL)/β / (1 − P tan(βL)/(cβ))`.
#[test]
fn the_second_order_moment_of_a_column_on_an_elastic_joint_is_exact() {
    let (c, h, p) = (3e6, 7e3, 3e5);
    let beta = math::sqrt(p / EI);
    let tangent = math::sin(beta * L) / math::cos(beta * L);
    let exact = h * tangent / beta / (1.0 - p * tangent / (c * beta));
    let mut s = column(c, [h, -p]);
    s.combination("U", &[("P", 1.0)]);
    let options = json!({"tolerance": 1e-12, "max_iterations": 60,
        "member_parts": 8});
    let found = s.run(json!({"method": "pDeltaCombinations", "options": options}));
    let found = found.unwrap();
    let case = found.combination("U").unwrap();
    let moment = case.member(1).unwrap().stations[0].forces[5];
    near(moment.abs(), exact, 1e-6);
    // The joint at the base turns what its moment asks for: equilibrium of the whole column.
    let top = case.node(2).unwrap().displacements[0];
    near(moment.abs(), h * L + p * top, 1e-9);
}

/// One end stays elastic and the other yields: the beam, turned in plan and between arms, by
/// slope-deflection.
#[test]
fn a_beam_and_its_joints_agree() {
    let input = parse(FIXTURE);
    let document = outcome(&input, Status::Ok);
    let (load, span, bending) = (30e3, 6.0, 2.1e11 * 1.6e-4);
    let elastic = 0.4 * 0.4 / (1.0 / 5e8 + 1.0 / 2e9);
    let plastic = 0.4 * 120e3;
    let free = load * span * span * span / (24.0 * bending);
    let moment =
        (free - plastic * span / (6.0 * bending)) / (1.0 / elastic + span / (3.0 * bending));
    let turn = free - plastic * span / (3.0 * bending) - moment * span / (6.0 * bending);
    let checks = &document["connection_design"];
    let first = &checks[0]["semi_rigid"];
    near(number(&first["stiffness"]), elastic, 1e-9);
    near(number(&first["moment"]), moment, 1e-6);
    near(number(&first["rotation"]), moment / elastic, 1e-6);
    let second = &checks[1]["semi_rigid"];
    near(number(&second["moment"]), plastic, 1e-6);
    near(number(&second["rotation"]), turn, 1e-5);
    near(number(&second["stiffness"]), plastic / turn, 1e-5);
    assert!(number(&second["initial"]) > 2.0 * plastic / turn);
    assert!(number(&second["change"]) <= 1e-8);
    // The analysis has those moments: both hog, about local z.
    let stations = document["cases"][0]["members"][0]["stations"]
        .as_array()
        .unwrap();
    let end = |i: usize| number(&stations[i]["forces_local"][5]);
    near(end(0), -moment, 1e-6);
    near(end(stations.len() - 1), -plastic, 1e-6);
    // The same as the springs written by hand.
    let mut fixed = input.clone();
    fixed["model"]["members"][0]["spring_i"] = json!({"mz": first["stiffness"]});
    fixed["model"]["members"][0]["spring_j"] = json!({"mz": second["stiffness"]});
    for check in fixed["connection_design"]["checks"].as_array_mut().unwrap() {
        check.as_object_mut().unwrap().remove("semi_rigid");
    }
    let fixed = outcome(&fixed, Status::Ok);
    assert_eq!(fixed["cases"], document["cases"]);
}

/// Several cases share one stiffness, the least, and the wind against the joint needs rows.
#[test]
fn the_case_that_turns_the_joint_most_governs() {
    let mut input = parse(FIXTURE);
    let checks = &mut input["connection_design"]["checks"];
    checks[1]["semi_rigid"] = json!(["down", "less"]);
    checks[1]["strength"] = json!(["down", "less"]);
    let document = outcome(&input, Status::Ok);
    let found = &document["connection_design"][1]["semi_rigid"];
    assert_eq!(found["from"], "down");
    input["connection_design"]["checks"][1]["semi_rigid"] = json!(["up"]);
    let document = outcome(&input, Status::Invalid);
    let cause = document["diagnostics"][0]["cause"].as_str().unwrap();
    assert!(
        cause.contains("check yields") && cause.contains("against the moment of up"),
        "{cause}"
    );
}

#[test]
fn a_search_that_does_not_end_warns() {
    let mut input = parse(FIXTURE);
    input["connection_design"]["iteration"]["max_iterations"] = json!(2);
    let document = outcome(&input, Status::Warning);
    let warning = &document["diagnostics"][0];
    assert_eq!(warning["code"], "API-W-CONNECTION-STIFFNESS");
    assert!(warning["cause"].as_str().unwrap().contains("check yields"));
    let found = &document["connection_design"][1]["semi_rigid"];
    assert!(number(&found["change"]) > 1e-4 && found["iterations"] == 2);
    // A joint that breaks before the beam stops turning it.
    let mut input = parse(FIXTURE);
    let joint = &mut input["connection_design"]["pieces"]["joints"][1];
    joint["rows"][0]["components"][0]["capacity"] = json!(0.0006);
    let document = outcome(&input, Status::Warning);
    let cause = document["diagnostics"][0]["cause"].as_str().unwrap();
    assert!(cause.contains("breaks at"), "{cause}");
}

#[test]
fn mistakes_say_what_to_change() {
    let rejected = |change: &dyn Fn(&mut Value), text: &str| {
        let mut input = parse(FIXTURE);
        change(&mut input);
        let report = format!("{:?}", engine_api::validate(&input.to_string()));
        assert!(report.contains(text), "{report}");
    };
    let member = |key: &'static str, value: Value| {
        move |d: &mut Value| d["model"]["members"][0][key] = value.clone()
    };
    rejected(
        &member("spring_i", json!({"mz": 1e6})),
        "already has a spring",
    );
    rejected(&member("spring_i", json!({"my": 0})), "must be positive");
    rejected(
        &member("release_j", json!([false, false, true])),
        "already has a spring",
    );
    rejected(
        &|d| {
            let member = &mut d["model"]["members"][0];
            member["spring_i"] = json!({"my": 1e6});
            member["release_i"] = json!([false, true, false]);
        },
        "about the same axis",
    );
    // The springs are condensed out of a stiffness that neither the axial force nor time changes.
    let whole = |analysis: Value, text: &str| {
        let change = |d: &mut Value| {
            d.as_object_mut().unwrap().remove("connection_design");
            d["analyses"] = json!([analysis]);
        };
        rejected(&change, text);
    };
    whole(
        json!({"method": "pushover", "options": {"gravity": [{"case": "down", "factor": 1}],
            "lateral": "up", "control": {"node": 3, "dof": "Ux"}, "targets": [0.01],
            "step": 0.01, "second_order": true, "tolerance": 1e-8, "max_iterations": 25}}),
        "analysis without `second_order`",
    );
    whole(
        json!({"method": "stagedConstruction", "options": {
            "materials": [{"id": "old", "parts": [2], "modulus": {"points": [[0, 0.5], [28, 1]]}}],
            "stages": [{"id": "all", "time": 0, "age": 7, "add": [1, 2],
                "add_supports": ["a", "b"], "loads": [{"case": "down"}]}]}}),
        "a material that ages",
    );
    rejected(
        &|d| d["connection_design"]["checks"][0]["offset"] = json!([0.1, 0, 0]),
        "takes no `offset`",
    );
    rejected(
        &|d| d["connection_design"]["checks"][1]["node"] = json!(1),
        "another check already",
    );
    rejected(
        &|d| d["connection_design"]["iteration"]["tolerance"] = json!(0),
        "`tolerance`",
    );
}
