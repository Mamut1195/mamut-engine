//! `connections` against forces worked by hand; see `provenance/ENG-CNX-001.md`, whose crate has
//! the tests of the mechanics.
use engine_api::{run, validate, CancelToken, Status, Structure, UnitSystem};
use engine_core::math;
use serde_json::{json, Value};

const FIXTURE: &str = include_str!("../fixtures/input/valid/connections.json");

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

fn solve(options: &Value) -> Value {
    outcome(&document(options), Status::Ok)["connections"].take()
}

/// `run` and `validate` reject it with the same code and the same words.
fn rejected(options: &Value, code: &str, words: &str) {
    let input = document(options);
    let found = outcome(&input, Status::Invalid);
    assert!(found.get("connections").is_none());
    let report = validate(&input.to_string()).unwrap();
    assert_eq!(report[0].code, code, "{report:?}");
    for text in [report[0].cause.clone(), found.to_string()] {
        assert!(text.contains(words), "{text}\nhas no\n{words}");
    }
}

fn near(actual: &Value, expected: f64, tolerance: f64) {
    let actual = actual.as_f64().unwrap();
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1.0),
        "{actual} is not {expected}"
    );
}

fn close(actual: &Value, expected: f64) {
    near(actual, expected, 1e-9);
}

#[test]
fn elastic_group_of_a_turned_grid_and_a_loose_bolt() {
    let (shear, tension) = (90e3, 140e3);
    let found = solve(&json!({"groups": [{"id": "G", "method": "elastic",
        "bolts": [{"grid": {"count": [2, 2], "spacing": [0.1, 0.16], "center": [0.03, -0.02], "angle": 0.3},
            "points": [[0.2, 0.15]], "diameter": 0.02,
            "strength": {"shear": shear, "tension": tension, "interaction": 2}}],
        "actions": [{"id": "all", "force": [20e3, -70e3, 50e3], "moment": [0, 0, 3e3], "at": [0.25, 0.04]}]}]}));
    let (s, c) = (math::sin(0.3), math::cos(0.3));
    let mut at: Vec<[f64; 2]> = [[-0.05, -0.08], [0.05, -0.08], [-0.05, 0.08], [0.05, 0.08]]
        .iter()
        .map(|[x, y]| [0.03 + x * c - y * s, -0.02 + x * s + y * c])
        .collect();
    at.push([0.2, 0.15]);
    let center = [0, 1].map(|i| at.iter().map(|p| p[i]).sum::<f64>() / 5.0);
    let polar: f64 = at
        .iter()
        .flat_map(|p| [p[0] - center[0], p[1] - center[1]])
        .map(|d| d * d)
        .sum();
    let turn = 3e3 + (0.25 - center[0]) * -70e3 - (0.04 - center[1]) * 20e3;
    let state = &found["groups"][0]["actions"][0];
    let mut most: f64 = 0.0;
    // Out of the plane, the forces of the bolts give back the force and its moments.
    let mut sum = [0.0; 3];
    for (p, force) in at.iter().zip(state["bolts"].as_array().unwrap()) {
        let x = 20e3 / 5.0 - turn * (p[1] - center[1]) / polar;
        let y = -70e3 / 5.0 + turn * (p[0] - center[0]) / polar;
        close(&force[0], x);
        close(&force[1], y);
        let z = force[2].as_f64().unwrap();
        for (total, arm) in sum.iter_mut().zip([1.0, p[0], p[1]]) {
            *total += z * arm;
        }
        let shares = [math::hypot(x, y) / shear, z.max(0.0) / tension];
        most = most.max(math::hypot(shares[0], shares[1]));
    }
    for (total, expected) in sum.iter().zip([50e3, 50e3 * 0.25, 50e3 * 0.04]) {
        close(&json!(total), expected);
    }
    close(&found["governing"]["utilization"], most);
    assert_eq!(found["governing"]["piece"], "G");
    assert_eq!(found["governing"]["limit"], "bolt");
    // Without the stiffness of the bolts, the movement has no meaning.
    assert!(state.get("motion").is_none() && found["groups"][0].get("stiffness").is_none());
}

#[test]
fn bolts_and_welds_share_by_stiffness_and_the_center_takes_curves() {
    let found = solve(&json!({"groups": [
        {"id": "mixed", "method": "elastic",
            "bolts": [{"points": [[0, 0.1], [0, -0.1]], "diameter": 0.02,
                "stiffness": {"shear": 1e8, "axial": 1e8}}],
            "welds": [{"path": [[0, -0.05], [0, 0.05]], "throat": 0.005, "strength": 200e6,
                "stiffness": {"shear": 6e11, "axial": 6e11}}],
            "actions": [{"id": "push", "force": [100e3, 0, 0]}]},
        {"id": "couple", "method": "instantaneous_center",
            "bolts": [{"points": [[0.12, 0], [-0.12, 0]], "diameter": 0.02,
                "curve": {"points": [[0.001, 80e3], [0.004, 100e3]]}}],
            "actions": [{"id": "turn", "moment": [0, 0, 6e3]}, {"id": "rest"}]},
        {"id": "ends", "method": "instantaneous_center",
            "welds": [{"path": [[0, 0], [0.1, 0]], "throat": 0.005, "curve": {"angles": [
                {"angle": 0, "points": [[0.001, 200e6]]},
                {"angle": std::f64::consts::FRAC_PI_2, "points": [[0.0006, 300e6]]}]}}],
            "actions": [{"id": "along", "force": [40e3, 0, 0]},
                {"id": "across", "force": [0, 40e3, 0], "at": [0.05, 0]}]}]}));
    // Two bolts of 1e8 N/m and a weld of 6e11 × 0.005 × 0.1 = 3e8 N/m.
    let mixed = &found["groups"][0];
    close(&mixed["stiffness"][0][0], 5e8);
    let state = &mixed["actions"][0];
    close(&state["bolts"][0][0], 20e3);
    close(&state["welds"][0][1][0], 60e3 / 0.1);
    close(&state["motion"]["translation"][0], 100e3 / 5e8);
    close(
        &state["governing"]["utilization"],
        60e3 / (0.1 * 0.005 * 200e6),
    );
    let turn = &found["groups"][1]["actions"];
    close(
        &turn[0]["governing"]["utilization"],
        6e3 / (2.0 * 0.12 * 100e3),
    );
    near(&turn[0]["bolts"][0][1], 100e3, 1e-7);
    assert!(turn[1].get("governing").is_none(), "nothing acts");
    let weld = &found["groups"][2]["actions"];
    close(&weld[0]["governing"]["utilization"], 40e3 / (5e-4 * 200e6));
    close(&weld[1]["governing"]["utilization"], 40e3 / (5e-4 * 300e6));
}

#[test]
fn a_plate_tears_on_the_side_that_its_bolt_pushes() {
    let group = |loaded: bool| {
        let found = solve(&json!({"groups": [{"id": "G", "method": "elastic",
            "bolts": [{"points": [[0, 0]], "diameter": 0.02, "hole": 0.022}],
            "plates": [{"outline": [[-0.03, -0.05], [0.07, -0.05], [0.07, 0.05], [-0.03, 0.05]],
                "thickness": 0.01, "crushing": 900e6, "tearing": 450e6, "loaded": loaded}],
            "actions": [{"id": "pull", "force": [50e3, 0, 0]}]}]}));
        found["governing"].clone()
    };
    // The bolt holds a loaded plate back, toward the edge at 30 mm.
    let near_edge = group(true);
    assert_eq!(near_edge["limit"], "tearing");
    close(&near_edge["utilization"], 50e3 / (450e6 * 0.01 * 0.019));
    let far_edge = group(false);
    assert_eq!(far_edge["limit"], "bearing");
    close(&far_edge["utilization"], 50e3 / (900e6 * 0.01 * 0.02));
}

#[test]
fn base_plate_inside_its_core_and_in_uplift() {
    let anchors = json!([{"grid": {"count": [2, 2], "spacing": [0.4, 0.3]}, "stiffness": 2e8, "strength": 100e3}]);
    let found = solve(&json!({"base_plates": [
        {"id": "pressed", "method": "elastic", "plate": {"size": [0.5, 0.4], "thickness": 0.03},
            "modulus": 5e10, "strength": 10e6,
            "bending": {"column": [0.3, 0.2], "stress": 250e6},
            "actions": [{"id": "down", "force": [0, 0, -600e3], "moment": [0, 20e3, 0]},
                {"id": "up", "force": [0, 0, 1e3]}]},
        {"id": "held", "method": "plastic", "plate": {"size": [0.5, 0.4], "thickness": 0.03},
            "modulus": 5e10, "strength": 10e6, "anchors": anchors,
            "actions": [{"id": "up", "force": [0, 0, 250e3]}, {"id": "too much", "force": [0, 0, 500e3]},
                {"id": "down", "force": [0, 0, -1e6]}]}]}));
    let plate = &found["base_plates"][0];
    let down = &plate["actions"][0];
    // N/A + 6 M / (h B²)
    let (mean, more) = (600e3 / 0.2, 6.0 * 20e3 / (0.4 * 0.25));
    close(&down["state"]["peak_pressure"], mean + more);
    close(&down["state"]["compression_at"][0], 20e3 / 600e3);
    // From x = 0.15 to 0.25: the mean of the pressure and its slope.
    let slope = more / 0.25;
    let moment = 0.4 * (mean * 0.005 + slope * (0.15 * 0.005 + 0.001 / 3.0));
    close(&down["bending"][0]["pressure"], moment);
    let plastic = 0.03 * 0.03 * 250e6 / 4.0;
    let used = (moment / 0.4 / plastic).max((mean + more) / 10e6);
    close(&plate["governing"]["utilization"], used);
    // Nothing pulls: the action has no utilization, and the piece says so.
    assert_eq!(plate["unstable"], json!(["up"]));
    assert_eq!(found["unstable"], json!(["pressed"]));

    let held = &found["base_plates"][1]["actions"];
    near(&held[0]["governing"]["utilization"], 250e3 / 400e3, 1e-7);
    near(&held[0]["state"]["anchors"][3], 250e3 / 4.0, 1e-7);
    near(&held[1]["governing"]["utilization"], 500e3 / 400e3, 1e-7);
    assert!(held[1].get("state").is_none());
    near(
        &held[2]["governing"]["utilization"],
        1e6 / (0.2 * 10e6),
        1e-7,
    );
}

#[test]
fn plates_that_bend_and_tear() {
    let thin = 0.01 * 0.01 * 240e6 / 4.0;
    let found = solve(&json!({
        "tees": [{"id": "tee", "arm": 0.04, "overhang": 0.05, "lengths": [0.1, 0.08], "thickness": 0.02,
            "stress": 240e6, "bolt": 120e3, "actions": [{"id": "a", "force": 70e3}, {"id": "b", "force": 130e3}]}],
        "yield_lines": [{"id": "square", "thickness": 0.01, "stress": 240e6,
            "nodes": [[-1, -1, 0], [1, -1, 0], [1, 1, 0], [-1, 1, 0], [0, 0, 1]],
            "pieces": [{"corners": [0, 1, 4]}, {"corners": [1, 2, 4]}, {"corners": [2, 3, 4]}, {"corners": [3, 0, 4]}],
            "fixed": [{"corners": [0, 1]}, {"corners": [1, 2]}, {"corners": [2, 3]}, {"corners": [3, 0]}],
            "actions": [{"id": "a", "force": 20e3}]}],
        "tube_faces": [{"id": "tube", "width": 0.2, "patch": [0.08, 0.12], "thickness": 0.01, "stress": 240e6,
            "actions": [{"id": "a", "force": -30e3, "moments": [2e3, -1e3]}]}],
        "block_shears": [{"id": "block", "plate": {"size": [0.2, 0.14], "thickness": 0.01},
            "holes": [{"grid": {"count": [2, 1], "spacing": [0.08, 0]}, "hole": 0.022}],
            "direction": [2, 0], "tension": 400e6, "shear_net": 240e6, "shear_gross": 140e6,
            "actions": [{"id": "a", "force": 100e3}]}],
        "whitmore_sections": [{"id": "wide", "plate": {"size": [1, 1], "thickness": 0.01},
            "points": [[0.2, -0.03], [0.2, 0.03], [0.05, -0.03], [0.05, 0.03]], "direction": [-1, 0],
            "angle": std::f64::consts::FRAC_PI_6, "stress": 200e6, "actions": [{"id": "a", "force": 200e3}]}]}));
    // T-stub: 24 kN·m/m over 100 and 80 mm. The bolt breaks with prying first.
    let tee = &found["tees"][0];
    let [stem, line] = [2.4e3, 1.92e3];
    close(&tee["flange"], (stem + line) / 0.04);
    close(&tee["flange_and_bolt"], (stem + 120e3 * 0.05) / 0.09);
    assert_eq!(tee["failure"], "flange_and_bolt");
    let prying = (70e3 * 0.04 - stem) / 0.05;
    close(&tee["actions"][0]["plastic"]["bolt"], 70e3 + prying);
    assert!(tee["actions"][1].get("plastic").is_none(), "it breaks");
    // A fixed square with a load at its center: P = 16 m.
    close(&found["yield_lines"][0]["strength"], 16.0 * thin);
    // The three parts add up, whatever their signs.
    let tube = &found["tube_faces"][0];
    let used = [
        ("force", 30e3),
        ("moment_along", 2e3),
        ("moment_across", 1e3),
    ];
    let used = used.map(|(name, load)| load / tube[name].as_f64().unwrap());
    close(&tube["governing"]["utilization"], used.iter().sum());
    // One line tears out alone: two planes of 140 mm, less one hole and a half.
    let block = &found["block_shears"][0];
    let shear = (140e6 * 0.14_f64).min(240e6 * (0.14 - 0.033)) * 2.0 * 0.01;
    close(&block["strength"], shear);
    assert_eq!(block["torn"], json!([]));
    let wide = &found["whitmore_sections"][0];
    let width = 0.06 + 2.0 * 0.15 * math::tan(std::f64::consts::FRAC_PI_6);
    close(&wide["width"], width);
    close(
        &wide["governing"]["utilization"],
        200e3 / (width * 0.01 * 200e6),
    );
}

#[test]
fn connections_send_their_forces_to_groups() {
    let bolts = |id: &str, x: f64| {
        json!({"id": id, "method": "elastic", "bolts": [{"points": [[x, -0.1], [x, 0.1]],
            "diameter": 0.02, "strength": {"shear": 100e3, "tension": 100e3}}]})
    };
    let found = solve(&json!({
        "groups": [bolts("web", 0.08), bolts("tab", 0.06), bolts("beam leg", 0.06),
            bolts("support leg", 0.05), bolts("beam joint", 0.5), bolts("column joint", 0.2)],
        "splices": [{"id": "S", "section": {"depth": 0.4, "widths": [0.2, 0.2], "flanges": [0.02, 0.02], "web": 0.01},
            "sharing": "flanges", "flange_strengths": [500e3, 400e3], "web_group": "web",
            "actions": [{"id": "a", "axial": 40e3, "shear": 60e3, "moment": -76e3}]}],
        "shear_plates": [{"id": "P", "hinge": [0, 0], "groups": ["tab"],
            "sections": [{"at": [0.06, 0], "height": 0.3, "thickness": 0.01, "normal_stress": 200e6, "shear_stress": 100e6}],
            "actions": [{"id": "a", "force": [0, -90e3]}]}],
        "double_angles": [{"id": "D", "web_group": "beam leg", "support_group": "support leg",
            "actions": [{"id": "a", "force": [10e3, -80e3]}]}],
        "gussets": [{"id": "B", "beam": 0.25, "column": 0.2, "along_beam": 0.3, "along_column": 0.2, "angle": 0.7,
            "beam_group": "beam joint", "column_group": "column joint",
            "actions": [{"id": "a", "force": 200e3, "shift": 10e3}]}]}));
    let two = |shear: f64, turn: f64| math::hypot(shear / 2.0, turn / 0.2);
    let row = |i: usize| &found["groups"][i]["actions"][0];
    // Splice: a couple of 200 kN at 0.38 m, and half of the axial force.
    let splice = &found["splices"][0]["actions"][0];
    close(&splice["top"], 20e3 - 200e3);
    close(&splice["bottom"], 20e3 + 200e3);
    assert_eq!(splice["governing"]["limit"], "bottom_flange");
    close(&splice["governing"]["utilization"], 220e3 / 400e3);
    assert_eq!(row(0)["piece"], "S");
    close(
        &row(0)["governing"]["utilization"],
        two(60e3, 60e3 * 0.08) / 100e3,
    );
    // Shear plate: V x at its section, which pulls the bottom, and the group governs.
    let plate = &found["shear_plates"][0]["actions"][0];
    close(
        &plate["sections"][0]["edges"][1],
        90e3 * 0.06 * 6.0 / (0.01 * 0.09),
    );
    let used = two(90e3, 90e3 * 0.06) / 100e3;
    close(&plate["governing"]["utilization"], used);
    assert_eq!(plate["governing"]["piece"], "tab");
    // Angles: each leg takes half the force and the couple of its shear.
    let angle = &found["double_angles"][0]["actions"][0];
    close(&angle["support_leg"]["force"][2], 5e3);
    close(&angle["support_leg"]["moment"][2], 40e3 * 0.05);
    close(&row(3)["bolts"][0][2], 2.5e3);
    // Brace: both joints give back its force, and the group in the beam its moment.
    let brace = &found["gussets"][0]["actions"][0];
    for (i, part) in [math::sin(0.7), math::cos(0.7)].into_iter().enumerate() {
        let [a, b] = ["on_beam", "on_column"].map(|n| brace[n]["force"][i].as_f64().unwrap());
        close(&json!(a + b), 200e3 * part);
    }
    close(&brace["on_beam"]["moment"][2], 10e3 * 0.3);
    let total: f64 = [0, 1]
        .map(|i| row(4)["bolts"][i][1].as_f64().unwrap())
        .iter()
        .sum();
    close(&brace["on_beam"]["force"][1], total);
}

#[test]
fn panel_and_joint_by_components() {
    let found = solve(&json!({
        "panels": [{"id": "Z", "width": 0.3, "height": 0.5, "thickness": 0.01, "shear_modulus": 80e9,
            "yield_stress": 140e6, "actions": [{"id": "a", "moments": [100e3, 50e3], "column_shear": 60e3}]}],
        "joints": [{"id": "J", "rotations": [0.0005, 1],
            "rows": [
                {"height": 0.4, "side": "tension", "components": [{"stiffness": 4e8, "strength": 200e3},
                    {"parallel": [{"stiffness": 2e8, "strength": 150e3}, {"stiffness": 2e8, "strength": 150e3}]}]},
                {"height": 0, "side": "compression", "components": [{"stiffness": 2e8, "strength": 500e3, "capacity": 0.05}]},
                {"height": 0.4, "side": "compression", "components": [{"stiffness": 2e8, "strength": 500e3}]},
                {"height": 0, "side": "tension", "components": [{"stiffness": 2e8, "strength": 120e3}]}],
            "row_groups": [{"rows": [0], "strength": 180e3}],
            "actions": [{"id": "up", "moment": 40e3}, {"id": "down", "moment": -60e3}, {"id": "pulled", "axial": 400e3}]}]}));
    let panel = &found["panels"][0];
    close(&panel["actions"][0]["shear"], 150e3 / 0.5 - 60e3);
    close(&panel["governing"]["utilization"], 240e3 / 420e3);
    close(&panel["rotational_stiffness"], 80e9 * 0.003 * 0.5);
    let joint = &found["joints"][0]["actions"];
    // 4e8 in series with 2 × 2e8 are 2e8, and with the row below, 0.4² × 1e8 N·m/rad.
    let up = &joint[0];
    close(&up["strength"], 180e3 * 0.4);
    near(&up["initial_stiffness"], 16e6, 1e-8);
    near(&up["rotation"], 40e3 / 16e6, 1e-8);
    near(&up["forces"][0], 100e3, 1e-8);
    near(&up["curve"][0][1], 8e3, 1e-8);
    // The second rotation would break nothing but the row below, whose capacity is 50 mm.
    assert_eq!(up["curve"].as_array().unwrap().len(), 2);
    // Turned the other way, the row at 0 pulls and that at 0.4 m pushes.
    let down = &joint[1];
    close(&down["strength"], -120e3 * 0.4);
    close(&down["governing"]["utilization"], 60.0 / 48.0);
    assert!(down.get("rotation").is_none());
    assert_eq!(found["joints"][0]["unstable"], json!(["pulled"]));
}

#[test]
fn units_of_the_facade() {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.allow_experimental();
    let found = s.run(fixture()["analyses"][0].take()).unwrap().connections;
    let si = outcome(&fixture(), Status::Ok)["connections"].take();
    // Every force, moment, stress, and stiffness is a thousandth, and lengths and areas stay.
    let same = |actual: f64, value: &Value| {
        near(&json!(actual * 1e3), value.as_f64().unwrap(), 1e-12);
    };
    let bolts = &si["groups"][1]["actions"][0];
    same(
        found.groups[1].actions[0].bolts[2][1],
        &bolts["bolts"][2][1],
    );
    same(
        found.groups[1].actions[0].welds[0][1][0],
        &bolts["welds"][0][1][0],
    );
    same(
        found.groups[1].stiffness.unwrap()[1][5],
        &si["groups"][1]["stiffness"][1][5],
    );
    let (base, plain) = (
        &found.base_plates[0].actions[1],
        &si["base_plates"][0]["actions"][1],
    );
    let state = base.state.as_ref().unwrap();
    same(state.peak_pressure, &plain["state"]["peak_pressure"]);
    same(state.stiffness[2][2], &plain["state"]["stiffness"][2][2]);
    close(&plain["state"]["contact_area"], state.contact_area);
    same(
        base.bending[0].moment_per_width,
        &plain["bending"][0]["moment_per_width"],
    );
    same(found.tees[0].strength, &si["tees"][0]["strength"]);
    same(
        found.end_plates[0].strength,
        &si["end_plates"][0]["strength"],
    );
    same(
        found.held_bolts[0].strength,
        &si["held_bolts"][0]["strength"],
    );
    same(
        found.shear_plates[0].actions[0].sections[0].edges[0],
        &si["shear_plates"][0]["actions"][0]["sections"][0]["edges"][0],
    );
    let joint = &found.joints[0].actions[0];
    same(
        joint.curve[1][1],
        &si["joints"][0]["actions"][0]["curve"][1][1],
    );
    close(
        &si["joints"][0]["actions"][0]["curve"][1][0],
        joint.curve[1][0],
    );
    // In mm, a moment per rotation, a force per rotation, and a force per length differ.
    let mut s = Structure::space().with_units(UnitSystem::NewtonMillimeter);
    s.allow_experimental();
    let small = s.run(fixture()["analyses"][0].take()).unwrap().connections;
    let (k, plain) = (
        small.groups[1].stiffness.unwrap(),
        &si["groups"][1]["stiffness"],
    );
    for (i, j, size) in [(0, 0, 1e3), (1, 5, 1.0), (5, 1, 1.0), (5, 5, 1e-3)] {
        near(&json!(k[i][j] * size), plain[i][j].as_f64().unwrap(), 1e-12);
    }
    let panel = &small.panels[0];
    near(
        &si["panels"][0]["rotational_stiffness"],
        panel.rotational_stiffness * 1e-3,
        1e-12,
    );
    let governing = found.governing.unwrap();
    assert_eq!(governing.piece.as_deref(), Some("hanger"));
    assert!(governing.utilization <= 1.0 && found.unstable.is_empty());
}

#[test]
fn errors_name_the_piece_and_the_fix() {
    let bad = |path: &str, value: Value, code: &str, words: &str| {
        let mut options = fixture()["analyses"][0]["options"].take();
        *options.pointer_mut(path).unwrap() = value;
        rejected(&options, code, words);
    };
    for (path, value, code, words) in [
        ("/tees/0/id", json!("bracket"), "ENG-E-0002", "Duplicate piece bracket"),
        ("/splices/0/web_group", json!("none"), "ENG-E-0003", "splice beam splice: group none is missing"),
        ("/groups/0/bolts/0/strength", json!({"shear": 1e5}), "ENG-E-0010",
            "group bracket: action wind: A bolt has tension without a tension strength"),
        ("/groups/1/welds/0", json!({"path": [[0.05, -0.12], [0.05, 0.12]], "throat": 0.0042}), "ENG-E-0010",
            "group mixed: bolts with welds, or bolts of several diameters, share the load by `stiffness`"),
        ("/groups/2/bolts/0/curve", json!({"ultimate": 2e5}), "ENG-E-0010", "`curve` needs `ultimate`, `rate`"),
        // A group that only another piece loads, and cannot resist its moment.
        ("/groups/4/bolts/0/grid/count", json!([1, 1]), "ENG-E-0010",
            "splice beam splice: action dead: group splice web: One point cannot resist a moment"),
        ("/base_plates/0/actions/0/force", json!([1e3, 0, -1e5]), "ENG-E-0010", "give its shear to a group"),
        ("/base_plates/1/strength", json!(-1), "ENG-E-0010", "must be strictly positive"),
        ("/base_plates/0/bending", json!({"column": [0.29, 0.24], "stress": 235e6}), "ENG-E-0003", "`anchor_width`"),
        ("/base_plates/0/bending/column", json!([0.6, 0.24]), "ENG-E-0010", "does not cross the plate"),
        ("/whitmore_sections/0/actions/0/force", json!(-1), "ENG-E-0010", "whitmore section gusset end: action wind"),
        ("/joints/0/row_groups/0/rows", json!([0, 7]), "ENG-E-0010", "joint end plate joint: Row 7 of a group"),
        ("/groups/0/bolts/0/grid/count", json!([4_000_000, 4_000_000]), "API-E-SFC-OPTIONS", "MAX_RESULT_ROWS"),
    ] {
        bad(path, value, code, words);
    }
    rejected(&json!({}), "ENG-E-0010", "it needs at least one piece");
    let mut options = fixture()["analyses"][0]["options"].take();
    options["base_plates"][1]
        .as_object_mut()
        .unwrap()
        .remove("strength");
    rejected(
        &options,
        "ENG-E-0003",
        "`plastic` needs the `strength` of the support",
    );
    let mut input = fixture();
    input["cases"] = json!([{"name": "D", "loads": []}]);
    assert!(outcome(&input, Status::Invalid)
        .to_string()
        .contains("empty structural model"));
}
