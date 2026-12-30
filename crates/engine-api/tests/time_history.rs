//! SOURCE: own derivation, provenance/ENG-ANL-009.md. No published values or oracles.
//!
//! A cantilever with a mass at its tip under a constant acceleration `a` from t = 0,
//! without damping: `u = −a/ω² (1 − cos ωt)`.
use engine_api::{
    AnalysisFault, CancelToken, Dimension, Force, GroundMotion, Results, Status, Structure,
    TimeHistoryOptions, UnitSystem,
};
use engine_core::math;
use serde_json::{json, Value};

type Checked = Result<(), Box<dyn std::error::Error>>;

const HEIGHT: f64 = 4.0;
const MASS: f64 = 500.0;
const STIFFNESS: f64 = 3.0 * 2e6 / (HEIGHT * HEIGHT * HEIGHT);
const STEP: f64 = 0.02;
const ACCELERATION: f64 = 3.0;

fn close(actual: f64, expected: f64, scale: f64) {
    assert!(
        (actual - expected).abs() <= 1e-9 * scale.abs(),
        "{actual} != {expected}"
    );
}

/// The column, with values given in SI.
fn column(units: UnitSystem) -> Structure {
    let si = |value: f64, dimension| units.unit(dimension).from_si(value);
    let mut s = Structure::plane().with_units(units);
    s.node(1, [0.0; 3])
        .node(2, [0.0, si(HEIGHT, Dimension::LENGTH), 0.0])
        .fixed(1);
    s.material("m", &[("E", si(2e10, Dimension::STRESS))]);
    s.section(
        "s",
        &[
            ("A", si(1.0, Dimension::AREA)),
            ("I", si(1e-4, Dimension::INERTIA)),
        ],
    );
    s.member(1, [1, 2], "s", "m");
    s.mass(2, [si(MASS, Dimension::MASS), 0.0, 0.0, 0.0, 0.0, 0.0]);
    // A case that is not in the static loads must not change the response.
    s.node_load(
        "G",
        2,
        [0.0, si(-1e5, Dimension::FORCE), 0.0, 0.0, 0.0, 0.0],
    );
    s.allow_experimental();
    s
}

fn shaken(s: &Structure, units: UnitSystem) -> Result<Results, AnalysisFault> {
    let acceleration = units.unit(Dimension::ACCELERATION).from_si(ACCELERATION);
    let motion = GroundMotion {
        direction: [2.0, 0.0, 0.0],
        accelerations: vec![acceleration; 101],
    };
    s.time_history(&TimeHistoryOptions {
        modes: 1,
        motions: vec![motion],
        time_step: STEP,
        nodes: vec![2],
        members: vec![1],
        ..Default::default()
    })
}

#[test]
fn constant_acceleration_in_every_unit_system() -> Checked {
    let omega = math::sqrt(STIFFNESS / MASS);
    let peak = 2.0 * ACCELERATION / (omega * omega);
    for units in UnitSystem::ALL {
        let to_si = |value: f64, dimension| units.unit(dimension).to_si(value);
        let results = shaken(&column(units), units)?;
        let history = results.time_history().ok_or("history")?;
        assert_eq!(history.base_shear.len(), 101);
        close(history.periods[0], std::f64::consts::TAU / omega, 1.0);
        close(history.mass_fractions[0].ok_or("fraction")?, 1.0, 1.0);
        let node = history.node(2).ok_or("node")?;
        let actions = &history.member(1).ok_or("member")?.end_forces;
        assert_eq!(actions.len(), 101);
        for (i, action) in actions.iter().enumerate() {
            let cosine = math::cos(omega * STEP * i as f64);
            let u = -ACCELERATION / (omega * omega) * (1.0 - cosine);
            close(to_si(node.displacements[i][0], Dimension::LENGTH), u, peak);
            close(
                to_si(node.accelerations[i][0], Dimension::ACCELERATION),
                ACCELERATION * (1.0 - cosine),
                ACCELERATION,
            );
            close(
                to_si(history.base_shear[i][0], Dimension::FORCE),
                STIFFNESS * u,
                STIFFNESS * peak,
            );
            // The tip force k u in X turns the column by −k u H; the base gives the opposite.
            close(
                to_si(action[2], Dimension::MOMENT),
                STIFFNESS * u * HEIGHT,
                STIFFNESS * peak * HEIGHT,
            );
        }
        let [maximum, minimum] = ["maximum", "minimum"].map(|name| results.case(name));
        let (maximum, minimum) = maximum.zip(minimum).ok_or("cases")?;
        let ux = |case: &engine_api::CaseResults| case.node(2).map_or(f64::NAN, |n| n.ux());
        // The peak of the oscillation, −2 a/ω², between two points of the record.
        let least = to_si(ux(minimum), Dimension::LENGTH);
        assert!((0.997..=1.0 + 1e-12).contains(&(-least / peak)), "{least}");
        close(ux(maximum), 0.0, 1.0);
        // The support moment is k u H, and the diagram keeps its extremes at the base.
        let range = |case: &engine_api::CaseResults| {
            case.member(1)
                .and_then(|m| m.range(Force::Mz))
                .map_or(f64::NAN, |(a, b)| a.abs().max(b.abs()))
        };
        close(
            to_si(range(maximum).max(range(minimum)), Dimension::MOMENT),
            STIFFNESS * least.abs() * HEIGHT,
            STIFFNESS * peak * HEIGHT,
        );
    }
    Ok(())
}

/// Two masses, a load that stays, and only one mode: the parts of the tip, with an oscillator
/// computed here, give its displacement in every step.
#[test]
fn the_parts_of_a_node_add_up_to_its_displacement() -> Checked {
    for units in UnitSystem::ALL {
        let si = |value: f64, dimension| units.unit(dimension).from_si(value);
        let mut s = column(units);
        s.node(3, [0.0, si(2.0 * HEIGHT, Dimension::LENGTH), 0.0]);
        s.member(2, [2, 3], "s", "m");
        s.mass(3, [si(MASS, Dimension::MASS), 0.0, 0.0, 0.0, 0.0, 0.0]);
        let load = [si(700.0, Dimension::FORCE), 0.0, 0.0, 0.0, 0.0, 0.0];
        s.node_load("W", 3, load);
        let shaken = [ACCELERATION, -0.4 * ACCELERATION];
        let motions = shaken.map(|a| GroundMotion {
            direction: [1.0, 0.0, 0.0],
            accelerations: vec![si(a, Dimension::ACCELERATION); 101],
        });
        let results = s.time_history(&TimeHistoryOptions {
            modes: 1,
            motions: motions.to_vec(),
            time_step: STEP,
            nodes: vec![3],
            static_loads: vec![("W".into(), 2.0)],
            ..Default::default()
        })?;
        let history = results.time_history().ok_or("history")?;
        let node = history.node(3).ok_or("node")?;
        let parts = node.parts.as_ref().ok_or("parts")?;
        let omega = std::f64::consts::TAU / history.periods[0];
        let to_si = |value: f64| units.unit(Dimension::LENGTH).to_si(value);
        let constant = to_si(parts.constant[0]);
        // A cantilever of length 2 H under 2 · 700 N.
        close(
            constant,
            1400.0 * math::powi(2.0 * HEIGHT, 3) / 6e6,
            constant,
        );
        // Both the mode and what it leaves out count.
        assert!(parts.modes[0][0][0] > 1.1);
        assert!(parts.rest[0][0].abs() * omega * omega > 1e-3);
        for (i, row) in node.displacements.iter().enumerate() {
            let cosine = math::cos(omega * STEP * i as f64);
            let moved = shaken.iter().enumerate().map(|(d, a)| {
                let oscillator = -a / (omega * omega) * (1.0 - cosine);
                parts.modes[d][0][0] * oscillator - parts.rest[d][0] * a
            });
            close(to_si(row[0]), constant + moved.sum::<f64>(), constant);
        }
    }
    Ok(())
}

fn status(document: &Value) -> (Status, String) {
    let outcome = engine_api::run(&document.to_string(), &CancelToken::new(), |_| {});
    (outcome.status, outcome.document)
}

#[test]
fn mass_from_a_case_and_rejected_inputs() -> Checked {
    let s = column(UnitSystem::Si);
    let direct = shaken(&s, UnitSystem::Si)?;
    let valid: Value = s.document(json!({"method": "timeHistory", "options": {
        "mode_count": 1, "mass_kind": "lumped", "damping": 0.05, "time_step": 0.02,
        "motions": [{"direction": [1.0, 0.0, 0.0], "accelerations": [0.0, 1.0, 0.5]}],
        "history_nodes": []}}));
    let (accepted, text) = status(&valid);
    assert_eq!(accepted, Status::Ok, "{text}");
    let rejected = |pointer: &str, value: Value| -> Result<String, String> {
        let mut document = valid.clone();
        *document.pointer_mut(pointer).ok_or(pointer)? = value;
        let (status, text) = status(&document);
        assert_eq!(status, Status::Invalid, "{pointer}: {text}");
        assert!(!text.contains("time_history\""), "{text}");
        Ok(text)
    };
    rejected("/options", json!({}))?;
    let options = "/analyses/0/options";
    rejected(&format!("{options}/history_nodes"), json!([7]))?;
    rejected(&format!("{options}/time_step"), json!(0.0))?;
    let mut extended = valid["analyses"][0]["options"].clone();
    extended["history_members"] = json!([7]);
    let text = rejected(options, extended.clone())?;
    assert!(text.contains("history_members"), "{text}");
    extended["history_members"] = json!([1]);
    extended["static_loads"] = json!([{"case": "Q", "factor": 1.0}]);
    let text = rejected(options, extended)?;
    assert!(text.contains("static_loads"), "{text}");
    rejected(&format!("{options}/damping"), json!(1.0))?;
    rejected(&format!("{options}/mode_count"), json!(0))?;
    rejected(&format!("{options}/motions"), json!([]))?;
    let uneven = json!([
        {"direction": [1.0, 0.0, 0.0], "accelerations": [0.0, 1.0]},
        {"direction": [0.0, 1.0, 0.0], "accelerations": [0.0]}]);
    rejected(&format!("{options}/motions"), uneven)?;

    let mut by_case = Structure::plane();
    by_case
        .node(1, [0.0; 3])
        .node(2, [0.0, HEIGHT, 0.0])
        .fixed(1);
    by_case.material("m", &[("E", 2e10)]);
    by_case.section("s", &[("A", 1.0), ("I", 1e-4)]);
    by_case.member(1, [1, 2], "s", "m");
    by_case.node_load("W", 2, [0.0, -MASS * 9.81, 0.0, 0.0, 0.0, 0.0]);
    by_case.mass_from_case("W", 1.0, 9.81).allow_experimental();
    let (a, b) = (shaken(&by_case, UnitSystem::Si)?, direct);
    let (a, b) = a.time_history().zip(b.time_history()).ok_or("history")?;
    for (a, b) in a.base_shear.iter().zip(&b.base_shear) {
        close(a[0], b[0], 2.0 * MASS * ACCELERATION);
    }
    Ok(())
}
