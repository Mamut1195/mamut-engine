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

const NODE: &str = include_str!("../fixtures/input/valid/semi-rigid-node.json");

/// Least axial force, or largest, in the first member by its temperature.
fn axial(force: f64) -> Value {
    json!([{"member": 1, "alpha_per_kelvin": 1e-5,
        "delta_t_kelvin": -force / (2.1e11 * 0.0076 * 1e-5)}])
}

/// What the joint of a check has after the search, and its rotation by the beam itself.
fn end(document: &Value, check: usize, name: &str) -> f64 {
    number(&document["connection_design"][check]["semi_rigid"][name])
}

fn cause(document: &Value) -> String {
    document["diagnostics"][0]["cause"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// A tension loosens the rows and a compression holds them. One end stays elastic and the other
/// yields: with `T` and `C` in the rows, `T − C = N` and `(T + C) h = M`.
#[test]
fn an_axial_force_changes_the_moment_that_a_joint_keeps() {
    let (load, span, bending, h) = (30e3, 6.0, 2.1e11 * 1.6e-4, 0.2);
    let (pulled, pushed) = (5e8, 2e9);
    for force in [60e3, -60e3] {
        let mut input = parse(FIXTURE);
        input["cases"][0]["temperature_loads"] = axial(force);
        for check in input["connection_design"]["checks"].as_array_mut().unwrap() {
            check["axial"] = json!(true);
        }
        let document = outcome(&input, Status::Ok);
        // The weak row yields at 120 kN.
        let plastic = h * (120e3 + 120e3 - force);
        let free = load * span * span * span / (24.0 * bending);
        // θ = (T/k + C/k')/2h in the other one.
        let slope = (1.0 / pulled + 1.0 / pushed) / (4.0 * h * h);
        let start = force * (1.0 / pulled - 1.0 / pushed) / (4.0 * h);
        let moment =
            (free - plastic * span / (6.0 * bending) - start) / (slope + span / (3.0 * bending));
        let turn = free - plastic * span / (3.0 * bending) - moment * span / (6.0 * bending);
        near(end(&document, 0, "axial"), force, 1e-9);
        near(end(&document, 0, "moment"), moment, 1e-7);
        near(end(&document, 0, "rotation"), slope * moment + start, 1e-7);
        near(end(&document, 1, "moment"), plastic, 1e-7);
        near(end(&document, 1, "rotation"), turn, 1e-6);
        let used = &document["connection_design"][1]["governing"]["utilization"];
        near(number(used), 1.0, 1e-7);
    }
}

/// The joint starts with a moment against its own when the rows that the compression loads first
/// are on the other side. It turns more, and the search still finds it.
#[test]
fn an_axial_force_can_turn_the_joint_back_at_first() {
    let mut input = parse(FIXTURE);
    input["cases"][0]["temperature_loads"] = axial(-60e3);
    input["cases"][0]["member_loads"][0]["force_per_length"] = json!([0, 0, -3e3]);
    let joint = &mut input["connection_design"]["pieces"]["joints"][0]["rows"];
    joint
        .as_array_mut()
        .unwrap()
        .push(json!({"height": 0.25, "side": "compression", "components": [{"stiffness": 2e10, "strength": 1e6}]}));
    let design = &mut input["connection_design"];
    design["checks"].as_array_mut().unwrap().truncate(1);
    design["checks"][0]["axial"] = json!(true);
    let document = outcome(&input, Status::Ok);
    // Both compression rows work: N = k₁ u₁ + k₂ u₂ and M = 0.2 k₁ u₁ − 0.25 k₂ u₂.
    let (force, span, bending) = (60e3, 6.0, 2.1e11 * 1.6e-4);
    let (low, high) = (2e9, 2e10);
    let turn = end(&document, 0, "rotation");
    let shut = (force - low * 0.45 * turn) / (low + high);
    let moment = 0.2 * low * (shut + 0.45 * turn) - 0.25 * high * shut;
    assert!(shut > 0.0 && 0.2 * low - 0.25 * high < 0.0);
    near(end(&document, 0, "moment"), moment, 1e-6);
    // The other end is fixed: θ = wL³/48EI − ML/4EI.
    let free = 3e3 * span * span * span / (48.0 * bending);
    near(turn, free - moment * span / (4.0 * bending), 1e-6);
}

#[test]
fn what_no_spring_does_is_an_error() {
    let with = |force: f64, load: f64| {
        let mut input = parse(FIXTURE);
        input["cases"][0]["temperature_loads"] = axial(force);
        input["cases"][0]["member_loads"][0]["force_per_length"] = json!([0, 0, -load]);
        input["connection_design"]["checks"][1]["axial"] = json!(true);
        cause(&outcome(&input, Status::Invalid))
    };
    let text = with(121e3, 30e3);
    assert!(
        text.contains("check yields") && text.contains("alone uses up the joint"),
        "{text}"
    );
    // The force alone gives 0.2 N = 12 kN·m, and the beam has wL²/12 = 9 or nothing.
    let text = with(60e3, 3e3);
    assert!(text.contains("without turning toward it"), "{text}");
    let text = with(60e3, 0.0);
    assert!(
        text.contains("a moment that the member does not have"),
        "{text}"
    );
    // By hand, the other beam turns this joint 0.05 mrad against its moment.
    let text = cause(&outcome(&two_beams([30e3, 12e3], 0.0), Status::Invalid));
    assert!(
        text.contains("check beam 2") && text.contains("without turning toward it"),
        "{text}"
    );
    let mut input = parse(NODE);
    input["connection_design"]["iteration"]["max_iterations"] = json!(3);
    let text = cause(&outcome(&input, Status::Invalid));
    assert!(text.contains("the search ended in down"), "{text}");
}

/// Rows of the joint of `NODE` and its panel, by sense: each row pulled and pushed.
const ROWS: [[f64; 2]; 2] = [[8e8, 2e9], [6e8, 1.5e9]];
const ARM: f64 = 0.4;
const PANEL: f64 = 75e9 * 0.331 * 0.012 / ARM;
const SPANS: [f64; 2] = [6.0, 5.0];

fn two_beams(loads: [f64; 2], force: f64) -> Value {
    let mut input = parse(NODE);
    let case = &mut input["cases"][0];
    case["temperature_loads"] = axial(force);
    for (own, load) in case["member_loads"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(loads)
    {
        own["force_per_length"] = json!([0, 0, -load]);
    }
    input
}

/// Two beams on a column: `θᵢ = f Mᵢ + p (Mᵢ − Mⱼ)` in the joint and `θᵢ = (M₀ − Mᵢ) L/4EI` in the
/// beam, whose other end is fixed. Different moments, and of opposite sign.
#[test]
fn two_beams_shear_one_panel_with_the_difference_of_their_moments() {
    let bending = 2.1e11 * 1.6e-4;
    for loads in [[30e3, 24e3], [30e3, 14e3], [30e3, -24e3], [-9e3, 20e3]] {
        let document = outcome(&two_beams(loads, 0.0), Status::Ok);
        let p = 1.0 / (PANEL * ARM * ARM);
        let of = |i: usize| {
            let sense = usize::from(loads[i] < 0.0);
            let own: f64 = ROWS[sense].iter().map(|k| 1.0 / k).sum();
            let beam = SPANS[i] / (4.0 * bending);
            let fixed = loads[i] * SPANS[i] * SPANS[i] / 12.0;
            (own / (ARM * ARM), beam, fixed * beam)
        };
        let ((f, b, free), (g, c, other)) = (of(0), of(1));
        let (whole, rest) = (f + p + b, g + p + c);
        let det = whole * rest - p * p;
        let moments = [
            (free * rest + p * other) / det,
            (other * whole + p * free) / det,
        ];
        for i in [0, 1] {
            near(end(&document, i, "moment"), moments[i], 1e-7);
            let ratio = 1.0 - moments[1 - i] / moments[i];
            near(end(&document, i, "shear_ratio"), ratio, 1e-6);
            let turn = [f, g][i] * moments[i] + p * (moments[i] - moments[1 - i]);
            near(end(&document, i, "rotation"), turn, 1e-6);
            near(end(&document, i, "stiffness"), moments[i] / turn, 1e-6);
        }
    }
}

/// The same with an axial force in one beam, whose row of the panel takes it with the moment.
#[test]
fn a_panel_and_an_axial_force_act_together() {
    let bending = 2.1e11 * 1.6e-4;
    for force in [80e3, -80e3] {
        let document = outcome(&two_beams([30e3, 24e3], force), Status::Ok);
        let [moment, other] = [0, 1].map(|i| end(&document, i, "moment"));
        let (pull, push) = (
            0.5 * (moment * 2.0 / ARM + force),
            0.5 * (moment * 2.0 / ARM - force),
        );
        let ratio = 1.0 - other / moment;
        let [soft, hard] = ROWS[0];
        let turn = (pull / soft + push / hard + push * ratio / PANEL) / ARM;
        near(end(&document, 0, "rotation"), turn, 1e-7);
        let free = 30e3 * 216.0 / (48.0 * bending);
        near(turn, free - moment * 6.0 / (4.0 * bending), 1e-7);
        // The other one has no axial force, and its panel turns back.
        let turn = other * (1.0 / soft + 1.0 / hard + (1.0 - moment / other) / PANEL);
        near(end(&document, 1, "rotation"), turn / (ARM * ARM), 1e-7);
        near(end(&document, 0, "axial"), force, 1e-9);
        assert!(end(&document, 1, "axial").abs() < 1e-3);
    }
}

/// With the panel as the weakest part, the shear that it takes is that of both moments.
#[test]
fn the_strength_of_the_panel_is_that_of_the_difference() {
    let mut input = two_beams([30e3, -24e3], 0.0);
    let stress = 2.5e7;
    let rows = &mut input["connection_design"]["pieces"]["joints"][0]["rows"];
    for i in [1, 3] {
        rows[i]["components"][1]["part"]["yield_stress"] = json!(stress);
    }
    let document = outcome(&input, Status::Ok);
    let strength = stress * 0.331 * 0.012 * ARM;
    let [one, two] = [0, 1].map(|i| end(&document, i, "moment"));
    // Both search the same plateau.
    near(one - two, strength, 1e-5);
    // In the same sense, the larger one yields it against the smaller one.
    let mut input = two_beams([30e3, 3e3], 0.0);
    let rows = &mut input["connection_design"]["pieces"]["joints"][0]["rows"];
    for i in [1, 3] {
        rows[i]["components"][1]["part"]["yield_stress"] = json!(stress);
    }
    let text = cause(&outcome(&input, Status::Invalid));
    assert!(
        text.contains("check beam 2") && text.contains("yields under the other beam"),
        "{text}"
    );
}

#[test]
fn mistakes_in_a_shared_panel_say_what_to_change() {
    let rejected = |change: &dyn Fn(&mut Value), text: &str| {
        let mut input = parse(NODE);
        change(&mut input["connection_design"]);
        let report = format!("{:?}", engine_api::validate(&input.to_string()));
        assert!(report.contains(text), "{report}");
    };
    rejected(
        &|d| d["checks"][0]["semi_rigid"] = json!([]),
        "`axial` is of the stiffness",
    );
    // The column is not at the other side, and neither is the beam itself.
    rejected(&|d| d["checks"][0]["opposite"] = json!(3), "the other side");
    rejected(&|d| d["checks"][0]["opposite"] = json!(1), "the other side");
    rejected(
        &|d| {
            let rows = d["pieces"]["joints"][0]["rows"].as_array_mut().unwrap();
            for row in rows {
                row["components"].as_array_mut().unwrap().truncate(1);
            }
        },
        "needs its `panel`",
    );
    rejected(
        &|d| {
            let rows = d["pieces"]["joints"][0]["rows"].as_array_mut().unwrap();
            rows[1]["components"].as_array_mut().unwrap().remove(0);
        },
        "needs its `panel`",
    );
    rejected(
        &|d| {
            d["checks"][0].as_object_mut().unwrap().remove("semi_rigid");
            d["checks"][0].as_object_mut().unwrap().remove("axial");
            d["checks"][0]["offset"] = json!([0.1, 0, 0]);
        },
        "without `offset`",
    );
}

/// A spectrum has no signs: each moment of a beam meets both extremes of the other one.
#[test]
fn a_spectrum_pairs_the_extremes_of_both_beams() {
    let mut input = parse(NODE);
    let all = ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"];
    let model = &mut input["model"];
    model["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": 5, "dim": "D3", "coordinates": [3.6, 4.8, 0], "dofs": all}));
    model["members"].as_array_mut().unwrap().push(
        json!({"id": 4, "nodes": [5, 2], "section": "beam", "law": "steel",
            "orientation": [1, 0, 0]}),
    );
    let slides = &all[2..];
    model["supports"] = json!([{"id": "a", "node": 1, "restrained": slides},
        {"id": "b", "node": 3, "restrained": slides}, {"id": "c", "node": 5, "restrained": all}]);
    let heavy = ["Ux", "Uy", "Uz"].map(|dof| json!({"dof": dof, "value": 4e3}));
    let mass = |node: u32| json!({"id": format!("m{node}"), "node": node, "values": heavy});
    model["masses"] = json!([mass(2), mass(4)]);
    let spectrum = json!([{"pairs": [[0.0, 3.0], [20.0, 3.0]], "damping": 0.05,
        "units": "periodSecondsAccelerationMetersPerSecondSquared",
        "interpolation": "linear", "extrapolation": "error"}]);
    input["analyses"] = json!([{"method": "responseSpectrum", "options": {"mode_count": 4,
        "mass_kind": "lumped", "modal_combination": "cqc", "directional_combination": "srss",
        "directional_factors": [1.0],
        "directions": [{"direction": [1.0, 0.0, 0.0], "residual_acceleration": 3.0,
            "spectra": spectrum}],
        "combinations": [{"id": "D+E", "static_loads": [{"case": "down", "factor": 1.0}],
            "spectrum_factor": 1.0}]}}]);
    input["connection_design"]["iteration"]["tolerance"] = json!(1e-8);
    for check in input["connection_design"]["checks"].as_array_mut().unwrap() {
        check["strength"] = json!(["D+E"]);
        check["semi_rigid"] = json!(["D+E"]);
    }
    let document = outcome(&input, Status::Ok);
    // The rows [N, My, Mz] of the end of each beam at the joint.
    let rows = |member: u32| -> Vec<[f64; 2]> {
        let sides = ["maximum", "minimum"].map(|side| {
            let members = document["seismic_combinations"][0][side]["members"].as_array();
            let own = members.unwrap().iter().find(|m| m["id"] == member).unwrap();
            let last = own["stations"].as_array().unwrap().last().unwrap();
            let rows = last["concurrent"].as_array().unwrap().iter();
            rows.map(|r| [number(&r[0]), -number(&r[2])])
                .collect::<Vec<_>>()
        });
        sides.concat()
    };
    for (i, (own, other)) in [(1, 2), (2, 1)].into_iter().enumerate() {
        let others = rows(other);
        let most = others.iter().fold(f64::MIN, |m, r| m.max(r[1]));
        let least = others.iter().fold(f64::MAX, |m, r| m.min(r[1]));
        assert!(most > least);
        let mut actions = Vec::new();
        for [force, moment] in rows(own) {
            for m in [most, least] {
                actions.push(json!({"id": actions.len().to_string(), "axial": force,
                    "moment": moment, "shear_ratio": 1.0 - m / moment}));
            }
        }
        let found = &document["connection_design"][i];
        let ends = &found["semi_rigid"];
        actions.push(
            json!({"id": "end", "axial": ends["axial"], "moment": ends["moment"],
            "shear_ratio": ends["shear_ratio"]}),
        );
        let mut joint = input["connection_design"]["pieces"]["joints"][0].clone();
        joint["actions"] = json!(actions);
        joint["secant"] = json!(true);
        let hand = json!({"schema": "engine-input/1", "units": "SI",
            "model": {"axes": "Z-up", "nodes": [], "members": [], "sections": [], "laws": [],
                "supports": [], "masses": []},
            "cases": [], "combinations": [],
            "analyses": [{"method": "connections", "options": {"joints": [joint]}}],
            "options": {"allow_experimental": true}});
        let hand = outcome(&hand, Status::Ok);
        let hand = &hand["connections"]["joints"][0];
        near(
            number(&found["governing"]["utilization"]),
            number(&hand["governing"]["utilization"]),
            1e-9,
        );
        // The stiffness is the least of all the states.
        let states = hand["actions"].as_array().unwrap();
        let secant = |s: &Value| s["secant_stiffness"].as_f64();
        near(
            secant(states.last().unwrap()).unwrap(),
            number(&ends["stiffness"]),
            1e-6,
        );
        let least = states.iter().filter_map(secant).fold(f64::MAX, f64::min);
        near(least, number(&ends["stiffness"]), 1e-6);
    }
}
