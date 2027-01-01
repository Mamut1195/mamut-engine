//! SOURCE: own derivation, provenance/ENG-ELM-017.md. No published values or oracles.
//!
//! Column fixed at its base by a plastic hinge, with an axial load P and a force H at its tip.
//! Once the hinge turns, `H·L + P·Δ` in each plane is on the interaction surface of P.
use engine_api::{
    AnalysisFault, Dimension, DirectIntegration, Dof, FiberArea, FiberPatch, GroundMotion, Hinge,
    HingeEnd, HingePoint, HistoryStates, NonlinearHistory, PushoverOptions, Results, StepRule,
    Structure, TimeForce, TimeHistoryOptions, UnitSystem,
};
use engine_core::math;
use serde_json::json;

type Checked = Result<(), Box<dyn std::error::Error>>;

const HEIGHT: f64 = 3.0;
/// kN.
const AXIAL: f64 = 300.0;

/// Values in kN and m; the hinge loses half its capacity between 0.01 and 0.04 rad.
fn hinge() -> Hinge {
    let point = |axial, scale: f64| HingePoint {
        axial,
        about_y: [80.0 * scale, 60.0 * scale],
        about_z: [150.0 * scale, 120.0 * scale],
    };
    Hinge {
        capacity: vec![point(-1000.0, 0.2), point(0.0, 1.0)],
        exponent: 2.0,
        curve_y: vec![[0.0, 1.0], [0.01, 1.0], [0.04, 0.5]],
        curve_z: vec![[0.0, 1.0], [0.01, 1.0], [0.04, 0.5]],
        repeated: 0.0,
    }
}

fn column(units: UnitSystem, push: [f64; 2]) -> Structure {
    let from = UnitSystem::KilonewtonMeter;
    let to = |v: f64, d| units.unit(d).from_si(from.unit(d).to_si(v));
    let mut s = Structure::space().with_units(units);
    s.material(
        "m",
        &[
            ("E", to(200e6, Dimension::STRESS)),
            ("G", to(77e6, Dimension::STRESS)),
        ],
    );
    s.section(
        "s",
        &[
            ("A", to(0.01, Dimension::AREA)),
            ("J", to(1e-4, Dimension::INERTIA)),
            ("Iy", to(4e-4, Dimension::INERTIA)),
            ("Iz", to(8e-4, Dimension::INERTIA)),
        ],
    );
    let mut h = hinge();
    for p in &mut h.capacity {
        p.axial = to(p.axial, Dimension::FORCE);
        p.about_y = p.about_y.map(|v| to(v, Dimension::MOMENT));
        p.about_z = p.about_z.map(|v| to(v, Dimension::MOMENT));
    }
    s.hinge("h", &h);
    s.node(0, [0.0; 3]).fixed(0);
    s.node(1, [0.0, 0.0, to(HEIGHT, Dimension::LENGTH)]);
    s.member(1, [0, 1], "s", "m").hinges(Some("h"), None);
    let force = |v| to(v, Dimension::FORCE);
    s.node_load("P", 1, [0.0, 0.0, force(-AXIAL), 0.0, 0.0, 0.0]);
    s.node_load("H", 1, [force(push[0]), force(push[1]), 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    s
}

fn push(
    units: UnitSystem,
    force: [f64; 2],
    dof: Dof,
    target: f64,
) -> Result<Results, Box<dyn std::error::Error>> {
    let length = |v: f64| units.unit(Dimension::LENGTH).from_si(v);
    Ok(column(units, force).pushover(&PushoverOptions {
        gravity: vec![("P".into(), 1.0)],
        lateral: "H".into(),
        eccentricity: 0.0,
        control: (1, dof).into(),
        targets: vec![length(target)],
        step: length(0.005),
        second_order: true,
        states: vec![],
        performance: None,
    })?)
}

#[test]
fn hinge_with_axial_force_balances_both_moments_in_each_sense() -> Checked {
    // The four senses of a skew force, in two unit systems.
    for (units, sx, sy) in [
        (UnitSystem::KilonewtonMeter, 1.0, 1.0),
        (UnitSystem::KilonewtonMeter, -1.0, 1.0),
        (UnitSystem::NewtonMillimeter, 1.0, -1.0),
        (UnitSystem::KilonewtonMeter, -1.0, -1.0),
    ] {
        let si = |v: f64, d| units.unit(d).to_si(v);
        let results = push(units, [0.8 * sx, 0.6 * sy], Dof::Ux, 0.09 * sx)?;
        let curve = results.pushover().ok_or("curve")?;
        assert_eq!(curve.stopped, None);
        let last = results.case("final").ok_or("final")?;
        let top = last.node(1).ok_or("top")?.displacements;
        let sway = [0, 1].map(|i| si(top[i], Dimension::LENGTH));
        let force = curve.steps.last().ok_or("steps")?.load_factor;
        // Local x is up, y is −Y, and z is +X, so a force along +X gives a negative My, and
        // one along +Y, a negative Mz.
        let push = [0.8 * sx, 0.6 * sy];
        let expected = [0, 1].map(|i| -(force * push[i] * HEIGHT + AXIAL * sway[i]));
        let hinges = &last.member(1).ok_or("member")?.hinges;
        let [state] = hinges.as_slice() else {
            return Err("one hinge".into());
        };
        let moment = state.moment.map(|m| si(m, Dimension::MOMENT) / 1e3);
        for (a, b) in moment.iter().zip(&expected) {
            assert!((a - b).abs() < 1e-3 * b.abs(), "{moment:?} {expected:?}");
        }
        // By hand: with 300 kN of compression the capacity is 1 − 0.8 · 0.3 of that without it.
        let turned = math::hypot(state.plastic_rotation[0], state.plastic_rotation[1]);
        assert!((0.02..0.04).contains(&turned), "{turned}");
        let part = (1.0 - 0.8 * 0.3) * (1.0 - 0.5 * (turned - 0.01) / 0.03);
        let pick = |m: f64, sides: [f64; 2]| if m < 0.0 { sides[0] } else { sides[1] };
        let about = [
            moment[0] / pick(moment[0], [80.0, 60.0]),
            moment[1] / pick(moment[1], [150.0, 120.0]),
        ];
        let used = math::hypot(about[0], about[1]) / part;
        assert!((used - 1.0).abs() < 1e-3, "{used} {state:?}");
        assert!((state.usage - 1.0).abs() < 1e-9, "{state:?}");
    }
    Ok(())
}

#[test]
fn hinges_say_where_they_do_not_belong() {
    let linear = column(UnitSystem::Si, [1.0, 0.0]);
    let run = |s: &Structure, analysis| match s.run(analysis) {
        Ok(_) => String::new(),
        Err(error) => error.to_string(),
    };
    let text = run(&linear, json!({"method": "linearStatic"}));
    assert!(text.contains("Hinges require nonlinearStatic"), "{text}");
    let nonlinear = json!({"method": "nonlinearStatic", "options": {"case": "H",
        "load_factors": [1.0], "tolerance": 1e-9, "max_iterations": 20, "force_scale": 1.0}});
    let mut missing = column(UnitSystem::Si, [1.0, 0.0]);
    missing.node(2, [1.0, 0.0, 3.0]);
    missing
        .member(2, [1, 2], "s", "m")
        .hinges(None, Some("other"));
    let text = run(&missing, nonlinear.clone());
    assert!(text.contains("Hinge other is not in `hinges`"), "{text}");
    let mut released = column(UnitSystem::Si, [1.0, 0.0]);
    released.node(2, [1.0, 0.0, 3.0]);
    let member = released.member(2, [1, 2], "s", "m");
    member
        .hinges(Some("h"), None)
        .release_i([false, true, false]);
    let text = run(&released, nonlinear);
    assert!(text.contains("a release and a hinge"), "{text}");
}

/// A hinge inside a bar is one at the end of one of its two parts; the node adds nothing.
#[test]
fn a_hinge_inside_a_beam_is_at_the_end_of_a_part() -> Checked {
    let (left, right, strength, stiffness) = (2.4, 3.6, 90.0, 200e6 * 4e-4);
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.material("m", &[("E", 200e6), ("G", 77e6)]);
    s.section("s", &[("A", 0.01), ("J", 1e-4), ("Iy", 4e-4), ("Iz", 8e-4)]);
    let point = |axial| HingePoint {
        axial,
        about_y: [strength; 2],
        about_z: [strength; 2],
    };
    s.hinge(
        "h",
        &Hinge {
            capacity: vec![point(-1e4), point(1e4)],
            exponent: 2.0,
            curve_y: vec![[0.0, 1.0], [1.0, 1.0]],
            curve_z: vec![[0.0, 1.0], [1.0, 1.0]],
            repeated: 0.0,
        },
    );
    s.node(1, [0.0; 3]).node(2, [left, 0.0, 0.0]);
    s.node(3, [left + right, 0.0, 0.0]);
    s.support(1, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx]);
    s.support(3, &[Dof::Uy, Dof::Uz]);
    s.member(1, [1, 2], "s", "m").hinges(None, Some("h"));
    s.member(2, [2, 3], "s", "m");
    s.node_load("P", 2, [0.0, 0.0, -1.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    // By hand: k = 3 E I L/(a² b²), and M = P a b/L stops at the strength of the hinge.
    let length = left + right;
    let k = 3.0 * stiffness * length / (left * left * right * right);
    let most = strength * length / (left * right);
    let found = s.pushover(&PushoverOptions {
        gravity: vec![],
        lateral: "P".into(),
        eccentricity: 0.0,
        control: (2, Dof::Uz).into(),
        targets: vec![-0.5 * most / k, -4.0 * most / k],
        step: most / k,
        second_order: false,
        states: vec![],
        performance: None,
    })?;
    let steps = &found.pushover().ok_or("curve")?.steps;
    let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 1e-6, "{a} is not {b}");
    near(steps[1].load_factor, 0.5 * most);
    near(steps.last().ok_or("last")?.load_factor, most);
    let end = found.case("final").ok_or("final")?;
    let hinges = &end.member(1).ok_or("member")?.hinges;
    assert_eq!(hinges.len(), 1);
    assert_eq!(hinges[0].position, 1.0);
    near(hinges[0].moment[0].abs(), strength);
    // What the elastic beam does not move is the turn of both parts.
    near(
        hinges[0].plastic_rotation[0].abs(),
        3.0 * most / k * (1.0 / left + 1.0 / right),
    );
    Ok(())
}

/// What an analysis says of a heated bar, in the state where it is hot.
type Hot = Vec<(&'static str, Results)>;

/// The same heat as one step, before a push, and before a motion. The case `T` is the whole of it.
fn heated(s: &Structure, control: (u32, Dof), second_order: bool) -> Result<Hot, AnalysisFault> {
    let newton = match second_order {
        true => s.static_second_order("T", &[0.5, 1.0], 100.0)?,
        false => s.static_nonlinear("T", &[0.5, 1.0], 100.0)?,
    };
    let pushed = s.pushover(&PushoverOptions {
        gravity: vec![("T".into(), 1.0)],
        lateral: "H".into(),
        eccentricity: 0.0,
        control: control.into(),
        targets: vec![0.0],
        step: 1.0,
        second_order,
        states: vec![],
        performance: None,
    })?;
    let moved = s.time_history(&TimeHistoryOptions {
        time_step: 0.01,
        steps: 3,
        motions: vec![GroundMotion {
            direction: [1.0, 0.0, 0.0],
            accelerations: vec![0.0; 3],
        }],
        direct: Some(DirectIntegration::default()),
        nonlinear: Some(NonlinearHistory {
            second_order,
            ..NonlinearHistory::default()
        }),
        static_loads: vec![("T".into(), 1.0)],
        ..TimeHistoryOptions::default()
    })?;
    Ok(vec![("T", newton), ("gravity", pushed), ("maximum", moved)])
}

/// Ends of [`clamped`], and the place of its middle node.
const SPAN: [f64; 3] = [0.0, 1.5, 4.0];
/// Strength of its hinges, kN·m.
const STRENGTH: f64 = 100.0;

/// Beam held at both ends, with a hinge in each one. `T` heats it by 30 K and 300 K/m along
/// local z.
fn clamped() -> Structure {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.material("m", &[("E", 200e6), ("G", 77e6)]);
    s.section("s", &[("A", 0.01), ("J", 1e-4), ("Iy", 4e-4), ("Iz", 8e-4)]);
    let point = HingePoint {
        axial: 0.0,
        about_y: [STRENGTH; 2],
        about_z: [STRENGTH; 2],
    };
    s.hinge(
        "h",
        &Hinge {
            capacity: vec![point],
            curve_y: vec![[0.0, 1.0]],
            curve_z: vec![[0.0, 1.0]],
            ..hinge()
        },
    );
    for (id, x) in (1..).zip(SPAN) {
        s.node(id, [x, 0.0, 0.0]);
    }
    s.fixed(1).fixed(3);
    s.member(1, [1, 2], "s", "m")
        .orientation([0.0, 0.0, 1.0])
        .hinges(Some("h"), None);
    s.member(2, [2, 3], "s", "m")
        .orientation([0.0, 0.0, 1.0])
        .hinges(None, Some("h"));
    for member in [1, 2] {
        s.temperature_load("T", member, 1.2e-5, 30.0, [0.0, 300.0]);
    }
    s.node_load("H", 2, [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
    s.mass(2, [0.1, 0.1, 0.1, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    s
}

/// The gradient wants a curvature αG. The ends hold all of it up to the strength of the hinges,
/// and then each one turns half of what is left: `θ = (αG − Mp/EI) L/2`.
#[test]
fn a_heated_beam_turns_its_hinges_what_the_gradient_asks() -> Checked {
    let curvature = 1.2e-5 * 300.0 - STRENGTH / (200e6 * 4e-4);
    let turn = curvature * SPAN[2] / 2.0;
    let sag = curvature * SPAN[1] * (SPAN[2] - SPAN[1]) / 2.0;
    let axial = -200e6 * 0.01 * 1.2e-5 * 30.0;
    for (name, found) in heated(&clamped(), (2, Dof::Uz), false)? {
        let case = found.case(name).ok_or(name)?;
        let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 1e-6, "{name}: {a} {b}");
        near(case.node(2).ok_or("middle")?.displacements[2], sag);
        for (id, end) in [(1, 0), (2, 0)] {
            let member = case.member(id).ok_or("member")?;
            near(member.hinges[end].plastic_rotation[0].abs(), turn);
            near(member.hinges[end].moment[0].abs(), STRENGTH);
            near(member.end_forces[6], axial);
        }
    }
    Ok(())
}

/// Pinned and held along its axis, with half of its critical load from the heat and a small
/// gradient: `w = αG/k² (cos k(x − L/2)/cos(kL/2) − 1)`.
#[test]
fn a_heated_bar_bows_as_the_exact_beam_column() -> Checked {
    let (side, strips, length) = (0.1, 20, SPAN[2]);
    let (area, e, gradient) = (side * side, 200e6, 2.0);
    for fibers in [None, Some(false), Some(true)] {
        let plane = fibers == Some(true);
        let mut inertia = area * area / 12.0;
        if fibers.is_some() {
            inertia *= 1.0 - 1.0 / f64::from(strips * strips);
        }
        let critical =
            std::f64::consts::PI * std::f64::consts::PI * e * inertia / (length * length);
        let change = 0.5 * critical / (e * area * 1.2e-5);
        let mut s = match plane {
            true => Structure::plane(),
            false => Structure::space(),
        }
        .with_units(UnitSystem::KilonewtonMeter);
        s.material("m", &[("E", e), ("G", 77e6)]);
        let (half, strips) = (side / 2.0, strips as usize);
        match fibers {
            None => {
                let own = [("A", area), ("J", 1e-5), ("Iy", inertia), ("Iz", inertia)];
                s.section("s", &own);
            }
            Some(false) => {
                let square = FiberArea::Rectangle {
                    material: "m".into(),
                    y: [-half, half],
                    z: [-half, half],
                    strips: [strips, strips],
                };
                s.spatial_fiber_section("s", &[square], &[], 1e3, None);
            }
            Some(true) => {
                let square = FiberPatch {
                    material: "m".into(),
                    y: [-half, half],
                    z: [-half, half],
                    strips,
                };
                s.fiber_section("s", &[square], &[], None);
            }
        }
        let (up, along) = if plane { (1, 0) } else { (2, 1) };
        for (id, x) in (1..).zip(SPAN) {
            s.node(id, [x, 0.0, 0.0]);
            if id != 2 {
                let held: &[Dof] = match plane {
                    true => &[Dof::Ux, Dof::Uy],
                    false => &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx],
                };
                s.support(id, held);
            }
        }
        for (id, nodes) in [(1, [1, 2]), (2, [2, 3])] {
            if fibers.is_some() {
                let member = s.fiber_member(id, nodes, "s");
                if !plane {
                    member.orientation([0.0, 0.0, 1.0]);
                }
            } else {
                s.member(id, nodes, "s", "m").orientation([0.0, 0.0, 1.0]);
            }
            let mut slope = [0.0; 2];
            slope[along] = gradient;
            s.temperature_load("T", id, 1.2e-5, change, slope);
        }
        let mut push = [0.0; 6];
        push[up] = 1.0;
        s.node_load("H", 2, push);
        s.mass(2, [0.1, 0.1, if plane { 0.0 } else { 0.1 }, 0.0, 0.0, 0.0]);
        s.allow_experimental();
        let k = math::sqrt(0.5 * critical / (e * inertia));
        let shape = math::cos(k * (SPAN[1] - length / 2.0)) / math::cos(k * length / 2.0) - 1.0;
        let bow = 1.2e-5 * gradient / (k * k) * shape;
        let control = (2, if plane { Dof::Uy } else { Dof::Uz });
        for (name, found) in heated(&s, control, true)? {
            let case = found.case(name).ok_or(name)?;
            let own = case.node(2).ok_or("middle")?.displacements[up];
            assert!(
                (own / bow - 1.0).abs() < 2e-3,
                "{fibers:?} {name}: {own} {bow}"
            );
            for member in &case.members {
                let forces = &member.end_forces;
                let axial = forces[forces.len() / 2];
                assert!((axial / (-0.5 * critical) - 1.0).abs() < 1e-3, "{axial}");
            }
        }
    }
    Ok(())
}

/// Heat that changes in time besides one that stays, in parts without mass, so each instant is
/// the static one: a bar with hinges, and two trusses of which one is hot.
#[test]
fn heat_that_grows_in_time_gives_each_instant_its_static_answer() -> Checked {
    let mut s = clamped();
    s.node(4, [0.0, 1.0, 0.0]).node(5, [SPAN[1], 1.0, 0.0]);
    s.node(6, [SPAN[2], 1.0, 0.0]).fixed(4).fixed(6);
    s.support(5, &[Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz]);
    s.section("t", &[("A", 0.01)]);
    s.truss(4, [4, 5], "t", "m").truss(5, [5, 6], "t", "m");
    s.temperature_load("T", 4, 1.2e-5, 30.0, [0.0; 2]);
    let found = s.time_history(&TimeHistoryOptions {
        time_step: 0.5,
        steps: 21,
        forces: vec![TimeForce {
            case: "T".into(),
            points: vec![[0.0, 0.0], [10.0, 0.75]],
            factor: 1.0,
            delay: 0.0,
        }],
        direct: Some(DirectIntegration {
            rule: StepRule::Newmark {
                beta: 1.0,
                gamma: 1.5,
            },
            ..DirectIntegration::default()
        }),
        nonlinear: Some(NonlinearHistory {
            histories: Some(HistoryStates {
                hinges: vec![(1, HingeEnd::I)],
                ..HistoryStates::default()
            }),
            ..NonlinearHistory::default()
        }),
        static_loads: vec![("T".into(), 0.25)],
        members: vec![4, 5],
        ..TimeHistoryOptions::default()
    })?;
    let history = found.time_history().ok_or("history")?;
    assert_eq!(history.stopped, None);
    let states = history.histories.as_ref().ok_or("histories")?;
    let rigidity = 200e6 * 4e-4;
    let hot = -200e6 * 0.01 * 1.2e-5 * 30.0 * SPAN[1] / SPAN[2];
    for i in 0..21 {
        let part = 0.25 + 0.75 * f64::from(i) / 20.0;
        for member in &history.members {
            let axial = member.end_forces[i as usize][3];
            assert!((axial - part * hot).abs() < 1e-4, "{i}: {axial}");
        }
        let curvature = part * 1.2e-5 * 300.0 - STRENGTH / rigidity;
        let turn = curvature.max(0.0) * SPAN[2] / 2.0;
        let own = states.hinges[0].plastic_rotation[i as usize][0].abs();
        assert!((own - turn).abs() < 1e-5, "{i}: {own} {turn}");
    }
    Ok(())
}
