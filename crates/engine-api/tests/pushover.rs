//! SOURCE: own derivation, provenance/ENG-ANL-010.md. No published values or oracles.
//!
//! A steel cantilever with an axial load P and a lateral force H at its tip. Fully plastic,
//! its base resists `H L + P Δ = fy b h²/4 − P²/(4 b fy)`.
use engine_api::{
    validate, CancelToken, Dimension, Dof, FiberBar, FiberPatch, PushoverOptions, Results, Status,
    Structure, UnitSystem,
};
use serde_json::{json, Value};

type Checked = Result<(), Box<dyn std::error::Error>>;

const FIXTURE: &str = include_str!("../fixtures/input/valid/pushover-column.json");
const HEIGHT: f64 = 3.0;
const SIDE: f64 = 0.1;
const YIELD: f64 = 250e6;
const AXIAL: f64 = 2e5;
const SWAY: f64 = 0.2;

/// Column of 8 bars, with values given in SI.
fn column(units: UnitSystem) -> Structure {
    let si = |value: f64, dimension| units.unit(dimension).from_si(value);
    let length = |value| si(value, Dimension::LENGTH);
    let mut s = Structure::plane().with_units(units);
    s.steel(
        "m",
        &[
            ("E", si(200e9, Dimension::STRESS)),
            ("fy", si(YIELD, Dimension::STRESS)),
            ("b", 0.0),
        ],
    );
    let half = length(SIDE / 2.0);
    let patch = FiberPatch {
        material: "m".into(),
        y: [-half, half],
        z: [-half, half],
        strips: 40,
    };
    s.fiber_section("s", &[patch], &[], None);
    s.node(0, [0.0; 3]).fixed(0);
    for i in 1..=8 {
        s.node(i, [0.0, length(HEIGHT * f64::from(i) / 8.0), 0.0]);
        s.fiber_member(i, [i - 1, i], "s");
    }
    s.node_load(
        "P",
        8,
        [0.0, -si(AXIAL, Dimension::FORCE), 0.0, 0.0, 0.0, 0.0],
    );
    s.node_load("H", 8, [si(1e3, Dimension::FORCE), 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    s
}

fn pushed(units: UnitSystem) -> Result<Results, Box<dyn std::error::Error>> {
    let length = |value| units.unit(Dimension::LENGTH).from_si(value);
    Ok(column(units).pushover(&PushoverOptions {
        gravity: vec![("P".into(), 1.0)],
        lateral: "H".into(),
        control: (8, Dof::Ux),
        targets: vec![length(SWAY)],
        step: length(0.01),
        second_order: true,
    })?)
}

#[test]
fn plastic_column_balances_the_overturning_in_every_unit_system() -> Checked {
    let plastic = YIELD * SIDE * SIDE * SIDE / 4.0 - AXIAL * AXIAL / (4.0 * SIDE * YIELD);
    for units in [
        UnitSystem::Si,
        UnitSystem::NewtonMillimeter,
        UnitSystem::KipInch,
    ] {
        let si = |value: f64, dimension| units.unit(dimension).to_si(value);
        let results = pushed(units)?;
        let curve = results.pushover().ok_or("curve")?;
        assert_eq!((curve.steps.len(), &curve.stopped), (21, &None));
        let last = &curve.steps[20];
        let sway = si(last.displacement, Dimension::LENGTH);
        assert!((sway - SWAY).abs() < 1e-12, "{sway}");
        let force = si(last.lateral_force, Dimension::FORCE);
        assert!((force / (1e3 * last.load_factor) - 1.0).abs() < 1e-12);
        let base = force * HEIGHT + AXIAL * SWAY;
        assert!((base / plastic - 1.0).abs() < 0.02, "{base} {plastic}");

        let end = results.case("final").ok_or("final")?;
        let support = end.node(0).ok_or("node")?;
        let shear = si(support.reactions[0], Dimension::FORCE);
        assert!(
            (shear + force).abs() < 1e-3 * force.abs(),
            "{shear} {force}"
        );
        let moment = si(support.reactions[5], Dimension::MOMENT);
        assert!((moment.abs() / base - 1.0).abs() < 1e-3, "{moment} {base}");
        let section = &end.member(1).ok_or("member")?.sections[0];
        // Plane section: the outermost strips are 39/40 of the side apart.
        let strains = &section.strains[0];
        let curvature = section.curvature / si(1.0, Dimension::LENGTH);
        let slope = (strains.max - strains.min) / (SIDE * 39.0 / 40.0);
        assert!(
            (curvature.abs() / slope - 1.0).abs() < 1e-9,
            "{curvature} {slope}"
        );
        assert!(strains.max > 4.0 * YIELD / 200e9);
        let axial = si(section.axial_force, Dimension::FORCE);
        assert!((axial / -AXIAL - 1.0).abs() < 0.01, "{axial}");
        // The curve goes past its peak, and the case `peak` is its highest point.
        let forces = curve.steps.iter().map(|p| p.lateral_force);
        let greatest = forces.fold(0.0, f64::max);
        assert!(greatest > 1.2 * last.lateral_force, "{greatest}");
        let peak = results.case("peak").and_then(|c| c.node(0)).ok_or("peak")?;
        assert!((peak.reactions[0] / -greatest - 1.0).abs() < 1e-3);
    }
    Ok(())
}

#[test]
fn a_cracked_beam_carries_the_moment_of_its_loads_under_load_control() -> Checked {
    // The beam is statically determinate: q L²/8 at midspan, whatever its stiffness.
    let mut s = Structure::plane();
    s.concrete(
        "c",
        &[("fc", 28e6), ("ec0", 0.002), ("fcu", 5.6e6), ("ecu", 0.008)],
    );
    s.steel("a", &[("E", 200e9), ("fy", 420e6), ("b", 0.01)]);
    let patch = FiberPatch {
        material: "c".into(),
        y: [-0.25, 0.25],
        z: [-0.15, 0.15],
        strips: 25,
    };
    let bar = FiberBar {
        material: "a".into(),
        area: 1e-3,
        y: -0.2,
    };
    s.fiber_section("s", &[patch], &[bar], None);
    s.node(1, [0.0; 3]).pinned(1);
    s.node(2, [3.0, 0.0, 0.0]);
    s.node(3, [6.0, 0.0, 0.0]).support(3, &[Dof::Uy]);
    s.fiber_member(1, [1, 2], "s");
    s.fiber_member(2, [2, 3], "s");
    for member in [1, 2] {
        s.uniform_load("Q", member, [0.0, -10e3, 0.0]);
    }
    s.allow_experimental();
    let results = s.run(json!({"method": "nonlinearStatic", "options": {"case": "Q",
        "load_factors": [0.5, 1.0], "tolerance": 1e-9, "max_iterations": 30,
        "force_scale": 1e4}}))?;
    let beam = results
        .case("Q")
        .and_then(|c| c.member(1))
        .ok_or("member")?;
    let moment = beam.stations.last().ok_or("station")?.forces[5];
    assert!((moment / 45e3 - 1.0).abs() < 1e-6, "{moment}");
    let steel = beam.sections[6].strains.iter().find(|r| r.material == "a");
    // Cracked: the steel works far above the strain of the whole section.
    assert!(steel.ok_or("steel")?.max > 5e-4);
    Ok(())
}

#[test]
fn a_curve_that_cannot_reach_the_target_keeps_its_points_and_warns() -> Checked {
    let mut input: Value = serde_json::from_str(FIXTURE)?;
    input["analyses"][0]["options"]["targets"] = json!([2.0]);
    input["analyses"][0]["options"]["step"] = json!(0.05);
    let outcome = engine_api::run(&input.to_string(), &CancelToken::new(), |_| {});
    assert_eq!(outcome.status, Status::Warning, "{}", outcome.document);
    let document: Value = serde_json::from_str(&outcome.document)?;
    assert!(document["pushover"]["stopped"].is_string());
    assert!(document["pushover"]["steps"]
        .as_array()
        .is_some_and(|s| s.len() > 1));
    assert_eq!(document["cases"].as_array().map(Vec::len), Some(3));
    assert!(outcome.document.contains("API-W-PUSHOVER-STOPPED"));
    Ok(())
}

#[test]
fn rejected_inputs_agree_with_validate() -> Checked {
    let valid: Value = serde_json::from_str(FIXTURE)?;
    let run = |input: &Value| {
        let outcome = engine_api::run(&input.to_string(), &CancelToken::new(), |_| {});
        (outcome.status, outcome.document)
    };
    let (status, text) = run(&valid);
    assert_eq!(status, Status::Ok, "{text}");
    assert!(validate(FIXTURE)?.is_empty());
    for (pointer, value, expected) in [
        ("/options", json!({}), Status::Invalid),
        ("/analyses/0/options/lateral", json!("Q"), Status::Invalid),
        ("/analyses/0/options/step", json!(0.0), Status::Invalid),
        ("/analyses/0/options/step", json!(1e-9), Status::Invalid),
        ("/analyses/0/options/targets", json!([]), Status::Invalid),
        (
            "/analyses/0/options/control/node",
            json!(1),
            Status::Invalid,
        ),
        (
            "/analyses/0/options/control/node",
            json!(77),
            Status::Invalid,
        ),
        ("/model/members/0/law", json!("acero"), Status::Invalid),
        (
            "/model/members/0/element",
            json!("frame2d.euler_elastic"),
            Status::Invalid,
        ),
        (
            "/model/sections/0/fibers/patches/0/strips",
            json!(0),
            Status::Invalid,
        ),
        (
            "/model/sections/0/fibers/patches/0/strips",
            json!(1001),
            Status::Invalid,
        ),
        (
            "/model/sections/0/fibers/patches/0/y",
            json!([0.2, -0.2]),
            Status::Invalid,
        ),
        (
            "/model/sections/0/fibers/crushing_length",
            json!(0.0),
            Status::Invalid,
        ),
        (
            "/model/sections/0/fibers/bars/0/law",
            json!("otra"),
            Status::Invalid,
        ),
        (
            "/analyses/0",
            json!({"method": "linearStatic"}),
            Status::Unsupported,
        ),
    ] {
        let mut input = valid.clone();
        *input.pointer_mut(pointer).ok_or(pointer)? = value.clone();
        let (status, text) = run(&input);
        assert_eq!(status, expected, "{pointer} {value}: {text}");
        if let Ok(diagnostics) = validate(&input.to_string()) {
            assert!(!diagnostics.is_empty(), "{pointer} {value}");
        }
    }
    Ok(())
}
