//! SOURCE: own derivation, provenance/ENG-ANL-010.md. No published values or oracles.
//!
//! A steel cantilever with an axial load P and a lateral force H at its tip. Fully plastic,
//! its base resists `H L + P Δ = fy b h²/4 − P²/(4 b fy)`.
use engine_api::{
    validate, CancelToken, Dimension, Dof, FiberBar, FiberPatch, PushoverOptions, Results,
    SeismicLoad, SeismicShear, Status, Structure, UnitSystem,
};
use engine_core::math;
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
        eccentricity: 0.0,
        control: (8, Dof::Ux).into(),
        targets: vec![length(SWAY)],
        step: length(0.01),
        second_order: true,
        states: vec![],
        performance: None,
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

/// A portal of fiber columns and beam, 6 m by 3 m per story, whose lateral load is seismic.
fn portal() -> Structure {
    let mut s = Structure::plane();
    s.steel("m", &[("E", 200e9), ("fy", YIELD), ("b", 0.01)]);
    let half = 0.1;
    let patch = FiberPatch {
        material: "m".into(),
        y: [-half, half],
        z: [-half / 4.0, half / 4.0],
        strips: 20,
    };
    s.fiber_section("s", &[patch], &[], None);
    for floor in 0..3 {
        for (k, x) in [0.0, 6.0].into_iter().enumerate() {
            s.node(10 * floor + k as u32, [x, HEIGHT * f64::from(floor), 0.0]);
        }
    }
    s.fixed(0).fixed(1);
    for top in [10, 20] {
        s.fiber_member(top, [top - 10, top], "s");
        s.fiber_member(top + 1, [top - 9, top + 1], "s");
        s.fiber_member(top + 2, [top, top + 1], "s");
        for node in [top, top + 1] {
            s.node_load("D", node, [0.0, -2e4, 0.0, 0.0, 0.0, 0.0]);
        }
        s.uniform_load("Q", top + 2, [0.0, -2e3, 0.0]);
    }
    s.story("P1", 0.0, HEIGHT).story("P2", HEIGHT, 2.0 * HEIGHT);
    s.group("left", &[10, 20], &[]);
    s.seismic_load(
        "E",
        &SeismicLoad {
            direction: [1.0, 0.0, 0.0],
            weight: vec![("D".into(), 1.0), ("Q".into(), 0.5)],
            shear: SeismicShear::Total(3e3),
            exponent: 1.0,
            eccentricity: 0.0,
            torsion_amplification: None,
            base: None,
        },
    );
    s.allow_experimental();
    s
}

#[test]
fn a_seismic_load_pushes_the_building_and_each_story_answers() -> Checked {
    let results = portal().pushover(&PushoverOptions {
        gravity: vec![("D".into(), 1.0), ("Q".into(), 0.5)],
        lateral: "E".into(),
        eccentricity: 0.0,
        control: (20, Dof::Ux).into(),
        targets: vec![0.3],
        step: 0.01,
        second_order: true,
        states: vec![],
        performance: None,
    })?;
    // Both floors weigh the same, so they get 1/3 and 2/3 of the force.
    let forces = &results.seismic_load("E").ok_or("load")?.stories;
    assert!((forces[0].force - 1e3).abs() < 1e-6 && (forces[1].force - 2e3).abs() < 1e-6);
    let curve = results.pushover().ok_or("curve")?;
    let last = curve.steps.last().ok_or("step")?;
    let state = results.case("final").ok_or("final")?;
    let scale = last.lateral_force;
    for (story, share) in state.stories.iter().zip([1.0, 2.0 / 3.0]) {
        // The second order moves the axial force, not the horizontal balance.
        for cut in [story.bottom, story.top] {
            assert!(
                (cut[0] - share * scale).abs() < 1e-3 * scale,
                "{cut:?} {scale}"
            );
        }
    }
    let weight = 4.0 * 2e4 + 0.5 * 2.0 * 2e3 * 6.0;
    assert!((state.stories[0].bottom[1] / -weight - 1.0).abs() < 1e-3);
    let left = state.stories[0].groups[0].bottom;
    let support = state.node(0).ok_or("node")?.reactions;
    assert!((left[0] + support[0]).abs() < 1e-3 * scale);
    let place = |id: u32| state.node(id).map_or(0.0, |n| n.displacements[0]);
    let drift = state.stories[1].drift_x.ok_or("drift")?;
    let lines = [20, 21].map(|id| (place(id) - place(id - 10)) / HEIGHT);
    assert!((drift.max.value - lines[0].max(lines[1])).abs() < 1e-12);
    assert!((last.displacement - 0.3).abs() < 1e-9);
    Ok(())
}

#[test]
fn a_linear_structure_has_the_same_stories_in_newton() -> Checked {
    let mut s = Structure::plane();
    s.material("m", &[("E", 2e10)]);
    s.section("s", &[("A", 0.1), ("I", 1e-3)]);
    s.node(0, [0.0; 3]).node(1, [4.0, 0.0, 0.0]);
    s.node(2, [0.0, 3.0, 0.0]).node(3, [4.0, 3.0, 0.0]);
    s.fixed(0).fixed(1);
    s.member(1, [0, 2], "s", "m");
    s.member(2, [1, 3], "s", "m");
    s.member(3, [2, 3], "s", "m");
    s.section("t", &[("A", 0.01)]);
    s.truss(4, [0, 3], "t", "m");
    s.temperature_load("L", 4, 1e-5, 25.0, [0.0; 2]);
    s.uniform_load("L", 1, [2e3, 0.0, 0.0]);
    s.uniform_load("L", 3, [0.0, -5e3, 0.0]);
    s.node_load("L", 2, [4e3, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.story("P1", 0.0, 3.0);
    s.allow_experimental();
    let linear = s.static_linear()?;
    let newton = s.run(json!({"method": "nonlinearStatic", "options": {
        "case": "L", "load_factors": [0.5, 1.0], "tolerance": 1e-10,
        "max_iterations": 20, "force_scale": 1e3}}))?;
    // The heated brace pushes the floor in both.
    let bars = [&linear, &newton].map(|r| r.cases[0].members[3].end_forces[0]);
    assert!((bars[0] - bars[1]).abs() < 1e-5, "{bars:?}");
    let [a, b] = [&linear, &newton].map(|r| &r.cases[0].stories[0]);
    for (a, b) in [(a.bottom, b.bottom), (a.top, b.top)] {
        for (a, b) in a.iter().zip(b) {
            assert!((a - b).abs() < 1e-6, "{a} {b}");
        }
    }
    let [a, b] = [a, b].map(|s| s.drift_x.map_or(0.0, |d| d.max.value));
    assert!((a / b - 1.0).abs() < 1e-9, "{a} {b}");
    Ok(())
}

#[test]
fn a_spring_with_other_limits_on_each_side_follows_its_law() -> Checked {
    // A footing that lifts, and sinks at 30 kN; beside it, a weak spring that always holds.
    for (limits, path) in [
        (
            [Some(0.0), Some(30.0)],
            [(-0.05, -30.0), (0.1, 0.0), (-0.03, -10.0)],
        ),
        (
            [Some(20.0), Some(30.0)],
            [(0.05, 20.0), (-0.05, -30.0), (0.0, 20.0)],
        ),
        (
            [None, Some(30.0)],
            [(0.05, 50.0), (-0.05, -30.0), (0.0, 20.0)],
        ),
    ] {
        for (units, kilo) in [(UnitSystem::KilonewtonMeter, 1.0), (UnitSystem::Si, 1e3)] {
            let mut s = Structure::plane().with_units(units);
            s.node(1, [0.0; 3]).support(1, &[Dof::Ux]);
            let limits = limits.map(|l| l.map(|v| v * kilo));
            s.limited_spring(1, &[1], Dof::Uy, 1e3 * kilo, limits);
            s.spring(2, &[1], Dof::Uy, 10.0 * kilo);
            s.node_load("P", 1, [0.0, kilo, 0.0, 0.0, 0.0, 0.0]);
            s.allow_experimental();
            let found = s.pushover(&PushoverOptions {
                gravity: vec![],
                lateral: "P".into(),
                eccentricity: 0.0,
                control: (1, Dof::Uy).into(),
                targets: path.iter().map(|(u, _)| *u).collect(),
                step: 0.01,
                second_order: false,
                states: vec![],
                performance: None,
            })?;
            let steps = &found.pushover().ok_or("curve")?.steps;
            let mut from = 0;
            for (u, force) in path {
                let at = steps[from..]
                    .iter()
                    .position(|s| (s.displacement - u).abs() < 1e-12);
                from += at.ok_or("point")?;
                let expected = force + 10.0 * u;
                assert!(
                    (steps[from].load_factor - expected).abs() < 1e-6,
                    "{u} {expected}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn a_fiber_section_gives_its_strains_on_the_law_as_written() -> Checked {
    // Weights of the seven sections of Gauss-Lobatto over [0, 1].
    let root = 7.0 * math::sqrt(15.0);
    let [a, b] = [(124.0 - root) / 700.0, (124.0 + root) / 700.0];
    let weights = [1.0 / 42.0, a, b, 128.0 / 525.0, b, a, 1.0 / 42.0];
    let (height, depth, peak) = (3.0, 0.4, 2e-3);
    let mut s = Structure::plane();
    s.concrete(
        "concrete",
        &[("fc", 25e6), ("ec0", peak), ("fcu", 5e6), ("ecu", 4e-3)],
    );
    s.steel("bars", &[("E", 200e9), ("fy", 420e6), ("b", 0.01)]);
    let patch = FiberPatch {
        material: "concrete".into(),
        y: [-depth / 2.0, depth / 2.0],
        z: [-0.2, 0.2],
        strips: 20,
    };
    let bars = [-0.16, 0.16].map(|y| FiberBar {
        material: "bars".into(),
        area: 8e-4,
        y,
    });
    s.fiber_section("column", &[patch], &bars, None);
    s.node(1, [0.0; 3]).node(2, [0.0, height, 0.0]).fixed(1);
    s.fiber_member(1, [1, 2], "column");
    s.node_load("G", 2, [0.0, -6e5, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("E", 2, [1e3, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    let options = PushoverOptions {
        gravity: vec![("G".into(), 1.0)],
        lateral: "E".into(),
        eccentricity: 0.0,
        control: (2, Dof::Ux).into(),
        targets: vec![0.06],
        step: 0.005,
        second_order: true,
        states: vec![],
        performance: None,
    };
    let plain = s.pushover(&options)?;
    s.law_strains("column");
    let found = s.pushover(&options)?;
    let mut crushed = 0;
    for (before, after) in plain.cases.iter().zip(&found.cases) {
        let sections = before.members[0].sections.iter();
        for (k, (old, new)) in sections.zip(&after.members[0].sections).enumerate() {
            for (old, s) in old.strains.iter().zip(&new.strains) {
                assert_eq!((old.min, old.max, old.law_min), (s.min, s.max, None));
                let (low, high) = (s.law_min.ok_or("min")?, s.law_max.ok_or("max")?);
                let past = -s.min - peak;
                if s.material != "concrete" || past <= 0.0 {
                    assert_eq!((low, high), (s.min, s.max));
                    continue;
                }
                crushed += 1;
                let stretch = (depth / (weights[k] * height)).max(1.0);
                assert!((low + peak + past / stretch).abs() < 1e-12, "{low}");
            }
        }
    }
    assert!(crushed > 0);
    assert!(s.law_strains("missing").pushover(&options).is_err());
    Ok(())
}
