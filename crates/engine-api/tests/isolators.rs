//! SOURCE: own derivation, provenance/ENG-ANL-018.md. No published values or oracles.
//!
//! Isolators and dampers that yield, through the public interface: against the equilibrium by
//! hand of a rigid block, and against its motion integrated here.
use engine_api::{
    AnalysisFault, DirectIntegration, Dof, GroundMotion, Isolator, IsolatorBehavior,
    LateralPattern, NonlinearHistory, PushoverOptions, Structure, TimeHistoryOptions, UnitSystem,
};
use engine_core::math;

type Checked = Result<(), Box<dyn std::error::Error>>;

const WEIGHT: f64 = 1400.0;
const MASS: f64 = 140.0;
const HEIGHT: f64 = 0.4;
const LEAD: IsolatorBehavior = IsolatorBehavior::LeadRubber {
    stiffness: 900.0,
    initial_stiffness: 8000.0,
    strength: 70.0,
};
const PENDULUM: IsolatorBehavior = IsolatorBehavior::FrictionPendulum {
    radius: 2.2,
    friction: 0.05,
    initial_stiffness: 40e3,
};

/// Stiffness after yielding, stiffness of what yields, and its strength, in kN and m.
fn parts(behavior: IsolatorBehavior) -> [f64; 3] {
    match behavior {
        IsolatorBehavior::Rubber { stiffness } => [stiffness, 1.0, 0.0],
        IsolatorBehavior::LeadRubber {
            stiffness,
            initial_stiffness,
            strength,
        } => [stiffness, initial_stiffness - stiffness, strength],
        IsolatorBehavior::FrictionPendulum {
            radius,
            friction,
            initial_stiffness,
        } => [WEIGHT / radius, initial_stiffness, friction * WEIGHT],
    }
}

/// Block that does not turn, on an isolator, with its weight in `W` and an oblique unit force
/// in `P`.
fn block(behavior: IsolatorBehavior, moment_at_bottom: Option<f64>) -> Structure {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.node(1, [2.0, 1.0, 0.0])
        .node(2, [2.0, 1.0, HEIGHT])
        .fixed(1);
    s.support(2, &[Dof::Rx, Dof::Ry, Dof::Rz]);
    s.isolator(
        5,
        &[1, 2],
        &Isolator {
            behavior,
            vertical_stiffness: 2e6,
            tension_stiffness: None,
            moment_at_bottom,
        },
    );
    s.mass(2, [MASS, MASS, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("W", 2, [0.0, 0.0, -WEIGHT, 0.0, 0.0, 0.0]);
    s.node_load("P", 2, [0.6, -0.8, 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    s
}

#[test]
fn a_cycle_follows_its_two_branches_and_the_weight_bends_its_ends() -> Checked {
    for (behavior, part) in [(LEAD, None), (PENDULUM, Some(1.0))] {
        let [after, yields, strength] = parts(behavior);
        let s = block(behavior, part);
        let reach = 0.18;
        for sense in [1.0, -1.0] {
            let found = s.pushover(&PushoverOptions {
                gravity: vec![("W".into(), 1.0)],
                lateral: LateralPattern::Cases(vec![("P".into(), 1.0)]),
                control: (2, Dof::Ux),
                targets: [1.0, -1.0, 1.0].map(|t| 0.6 * sense * t * reach).to_vec(),
                step: 0.6 * reach / 8.0,
                second_order: false,
                states: vec![0.6 * sense * reach],
                performance: None,
            })?;
            let curve = found.pushover().ok_or("curve")?;
            let mut slid = 0.0;
            for point in &curve.steps {
                let d = point.displacement / 0.6;
                let own = (yields * (d - slid)).clamp(-strength, strength);
                slid = d - own / yields;
                let expected = after * d + own;
                assert!(
                    (point.load_factor - expected).abs() < 1e-5 * strength,
                    "{d}: {} {expected}",
                    point.load_factor
                );
            }
            assert!(curve.steps.len() > 30);
            let state = found.case("state1").ok_or("state")?;
            let isolator = state.member(5).and_then(|m| m.isolator).ok_or("isolator")?;
            let push = sense * (after * reach + strength);
            let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-6 * WEIGHT, "{a} {b}");
            close(isolator.force[0], 0.6 * push);
            close(isolator.force[1], -0.8 * push);
            close(isolator.axial_force, -WEIGHT);
            assert!((isolator.displacement[1] + 0.8 * sense * reach).abs() < 1e-9);
            // The lower end takes its part of the moment of the force and of the weight.
            let moment = push * HEIGHT + WEIGHT * sense * reach;
            let base = state.node(1).ok_or("base")?.reactions;
            close(base[4], -part.unwrap_or(0.5) * 0.6 * moment);
            close(base[3], -part.unwrap_or(0.5) * 0.8 * moment);
            close(base[2], WEIGHT);
        }
    }
    Ok(())
}

/// Accelerations of the ground along X and Y, every 0.02 s.
fn ground() -> [Vec<f64>; 2] {
    [(4.0, 5.0, 0.0), (3.0, 7.3, 0.7)].map(|(size, w, phase)| {
        let value = |i: i32| {
            let t = f64::from(i) * 0.02;
            size * math::sin(w * t + phase) * math::sin(1.05 * t)
        };
        (0..150).map(value).collect()
    })
}

/// Displacements at the instants of [`ground`], by central differences with short steps and
/// the return to the circle of the strength.
fn integrated([after, yields, strength]: [f64; 3], substeps: usize) -> Vec<[f64; 2]> {
    let ground = ground();
    let h = 0.02 / substeps as f64;
    let (mut before, mut now, mut slid) = ([0.0; 2], [0.0; 2], [0.0; 2]);
    let mut found = vec![now];
    for i in 0..(ground[0].len() - 1) * substeps {
        let (k, part) = (i / substeps, (i % substeps) as f64 / substeps as f64);
        let mut own = [0, 1].map(|a| yields * (now[a] - slid[a]));
        let size = math::hypot(own[0], own[1]);
        if size > strength {
            own = own.map(|f| f * strength / size);
            slid = [0, 1].map(|a| now[a] - own[a] / yields);
        }
        let next = [0, 1].map(|a| {
            let shaken = ground[a][k] + part * (ground[a][k + 1] - ground[a][k]);
            let acceleration = -shaken - (own[a] + after * now[a]) / MASS;
            let start = if i == 0 { 0.5 } else { 1.0 };
            2.0 * now[a] - before[a] + start * h * h * acceleration
        });
        (before, now) = (now, next);
        if (i + 1) % substeps == 0 {
            found.push(now);
        }
    }
    found
}

fn shaken(s: &Structure, units: UnitSystem) -> Result<engine_api::Results, AnalysisFault> {
    use engine_api::Dimension as D;
    let own = |value: f64| {
        let si = UnitSystem::KilonewtonMeter
            .unit(D::ACCELERATION)
            .to_si(value);
        units.unit(D::ACCELERATION).from_si(si)
    };
    let [x, y] = ground().map(|values| values.into_iter().map(own).collect::<Vec<_>>());
    let motion = |direction, accelerations| GroundMotion {
        direction,
        accelerations,
    };
    s.time_history(&TimeHistoryOptions {
        motions: vec![motion([1.0, 0.0, 0.0], x), motion([0.0, 1.0, 0.0], y)],
        time_step: 0.02,
        direct: Some(DirectIntegration {
            substeps: 10,
            ..DirectIntegration::default()
        }),
        nonlinear: Some(NonlinearHistory::default()),
        static_loads: vec![("W".into(), 1.0)],
        nodes: vec![2],
        members: vec![5],
        ..TimeHistoryOptions::default()
    })
}

#[test]
fn in_two_directions_it_moves_as_its_own_equation() -> Checked {
    for behavior in [LEAD, PENDULUM] {
        let found = shaken(&block(behavior, None), UnitSystem::KilonewtonMeter)?;
        let history = found.time_history().ok_or("history")?;
        assert_eq!(history.stopped, None);
        let expected = integrated(parts(behavior), 800);
        let most = expected.iter().fold(0.0_f64, |m, d| m.max(d[0].abs()));
        assert!(most > 0.05, "{most}");
        for (found, expected) in history.nodes[0].displacements.iter().zip(&expected) {
            for a in 0..2 {
                assert!(
                    (found[a] - expected[a]).abs() < 2e-3 * most,
                    "{behavior:?} {found:?} {expected:?}"
                );
            }
        }
        for [kinetic, strain, damped, input] in &history.energy {
            assert!((kinetic + strain + damped - input).abs() < 1e-6 * input.abs().max(1.0));
        }
        let case = found.case(&history.peaks[0].case).ok_or("peak")?;
        let isolator = case.member(5).and_then(|m| m.isolator).ok_or("isolator")?;
        let base = case.node(1).ok_or("base")?.reactions;
        for (force, reaction) in isolator.force.iter().zip(base) {
            assert!((force + reaction).abs() < 1e-6 * WEIGHT);
        }
    }
    Ok(())
}

/// Three eccentric floors, in kN and m, on isolators of the three kinds, with a brace that
/// yields in the first story.
fn isolated() -> Structure {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.material("m", &[("E", 30e6), ("G", 12e6)]);
    let section = |a, i| [("A", a), ("J", 2e-3), ("Iy", i), ("Iz", 1.5 * i)];
    s.section("column", &section(0.12, 1.2e-3));
    s.section("beam", &section(0.15, 3e-3));
    let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 5.0], [0.0, 5.0]];
    for floor in 0..4 {
        let at = |i: u32| 10 * floor + i;
        for (i, [x, y]) in (1..).zip(corners) {
            s.node(at(i), [x, y, 3.0 * f64::from(floor)]);
        }
        for (i, mass) in [(1, 12.0), (2, 9.0), (3, 8.0), (4, 11.0)] {
            if floor > 0 {
                s.member(at(i), [at(i) - 10, at(i)], "column", "m");
            }
            s.member(100 + at(i), [at(i), at(i % 4 + 1)], "beam", "m");
            s.mass(at(i), [mass, mass, 0.0, 0.0, 0.0, 0.0]);
            s.node_load("W", at(i), [0.0, 0.0, -9.81 * mass, 0.0, 0.0, 0.0]);
        }
        s.diaphragm(at(3), &[1, 2, 4].map(at));
    }
    let lead = IsolatorBehavior::LeadRubber {
        stiffness: 200.0,
        initial_stiffness: 2000.0,
        strength: 15.0,
    };
    let rubber = IsolatorBehavior::Rubber { stiffness: 250.0 };
    let kinds = [lead, PENDULUM, rubber, PENDULUM];
    for (id, behavior) in (1..).zip(kinds) {
        let isolator = Isolator {
            behavior,
            vertical_stiffness: 5e5,
            tension_stiffness: None,
            moment_at_bottom: None,
        };
        s.isolator(300 + id, &[id], &isolator);
    }
    s.yielding_spring(400, &[1, 12], [6.0, 0.0, 3.0], (2e4, 20.0, 0.02));
    s.allow_experimental();
    s
}

#[test]
fn the_fast_analysis_tends_to_the_direct_one() -> Checked {
    let run = |ritz_vectors| -> Result<engine_api::Results, AnalysisFault> {
        let [x, y] = ground();
        let motion = |direction, accelerations| GroundMotion {
            direction,
            accelerations,
        };
        isolated().time_history(&TimeHistoryOptions {
            motions: vec![motion([1.0, 0.0, 0.0], x), motion([0.0, 1.0, 0.0], y)],
            time_step: 0.02,
            direct: Some(DirectIntegration::default()),
            nonlinear: Some(NonlinearHistory {
                ritz_vectors,
                ..NonlinearHistory::default()
            }),
            static_loads: vec![("W".into(), 1.0)],
            nodes: vec![1, 33],
            members: vec![],
            ..TimeHistoryOptions::default()
        })
    };
    let direct = run(None)?;
    let exact = direct.time_history().ok_or("history")?;
    let error = |found: &engine_api::Results| -> Result<[f64; 3], Box<dyn std::error::Error>> {
        let history = found.time_history().ok_or("history")?;
        assert_eq!(history.stopped, None);
        let differs = |a: Vec<f64>, b: Vec<f64>| {
            let left = a.iter().zip(&b).map(|(a, b)| (a - b).abs());
            left.fold(0.0, f64::max) / b.iter().fold(0.0_f64, |m, v| m.max(v.abs()))
        };
        let moved = |h: &engine_api::TimeHistory, node: usize| -> Vec<f64> {
            h.nodes[node].displacements.iter().map(|d| d[0]).collect()
        };
        let shear = |h: &engine_api::TimeHistory| h.base_shear.iter().map(|v| v[0]).collect();
        Ok([
            differs(moved(history, 0), moved(exact, 0)),
            differs(moved(history, 1), moved(exact, 1)),
            differs(shear(history), shear(exact)),
        ])
    };
    // The masses, loads, and forces reach 26 shapes; asking for more gives those.
    // The warning has to be there when the error is large, and only then.
    assert_eq!(exact.ritz_residual, None);
    for (count, least, most, warns) in [
        (18, 0.03, 0.05, true),
        (24, 0.0, 5e-3, false),
        (60, 0.0, 1e-6, false),
    ] {
        let results = run(Some(count))?;
        let found = error(&results)?;
        let worst = found.iter().fold(0.0_f64, |m, e| m.max(*e));
        assert!(least <= worst && worst < most, "{count}: {found:?}");
        let residual = results.time_history().and_then(|h| h.ritz_residual);
        let residual = residual.ok_or("residual")?;
        // Less than the error, but not than a twentieth of it.
        assert!(residual < worst.max(1e-9), "{count}: {residual}");
        assert!(20.0 * residual + 1e-6 > worst, "{count}: {residual}");
        let warned = results.to_json().contains("API-W-RITZ-VECTORS");
        assert_eq!(warned, warns, "{count}: {residual}");
    }
    let few = run(Some(2)).err().ok_or("few")?.to_string();
    assert!(few.contains("Ritz vectors or more"), "{few}");
    Ok(())
}

#[test]
fn it_gives_the_same_in_other_units() -> Checked {
    use engine_api::Dimension as D;
    let kn = UnitSystem::KilonewtonMeter;
    let mut found = Vec::new();
    for units in [kn, UnitSystem::KipInch] {
        let own = |value: f64, dimension| {
            units
                .unit(dimension)
                .from_si(kn.unit(dimension).to_si(value))
        };
        let mut s = Structure::space().with_units(units);
        // On the ground, with one node.
        s.node(2, [0.0, 0.0, own(1.0, D::LENGTH)]);
        s.support(2, &[Dof::Rx, Dof::Ry, Dof::Rz]);
        s.isolator(
            5,
            &[2],
            &Isolator {
                behavior: IsolatorBehavior::FrictionPendulum {
                    radius: own(2.2, D::LENGTH),
                    friction: 0.05,
                    initial_stiffness: own(40e3, D::FORCE_PER_LENGTH),
                },
                vertical_stiffness: own(2e6, D::FORCE_PER_LENGTH),
                tension_stiffness: None,
                moment_at_bottom: None,
            },
        );
        let mass = own(MASS, D::MASS);
        s.mass(2, [mass, mass, 0.0, 0.0, 0.0, 0.0]);
        s.node_load("W", 2, [0.0, 0.0, -own(WEIGHT, D::FORCE), 0.0, 0.0, 0.0]);
        s.allow_experimental();
        let results = shaken(&s, units)?;
        let history = results.time_history().ok_or("history")?;
        let case = results.case(&history.peaks[0].case).ok_or("peak")?;
        let isolator = case.member(5).and_then(|m| m.isolator).ok_or("isolator")?;
        found.push([
            isolator.displacement[0] / own(1.0, D::LENGTH),
            isolator.force[1] / own(1.0, D::FORCE),
            isolator.axial_force / own(1.0, D::FORCE),
        ]);
    }
    for (a, b) in found[0].iter().zip(found[1]) {
        assert!(a.abs() > 1e-3 && (a - b).abs() < 1e-5 * a.abs(), "{a} {b}");
    }
    Ok(())
}

#[test]
fn a_yielding_damper_hardens_and_comes_back_elastic() -> Checked {
    // At 53.13° from the horizontal: the push along X is 0.6 times its force.
    let (stiffness, strength, hardening) = (9000.0, 45.0, 0.04);
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.node(1, [0.0; 3]).node(2, [3.0, 0.0, 4.0]).fixed(1);
    s.support(2, &[Dof::Uy, Dof::Uz]);
    s.yielding_spring(
        1,
        &[1, 2],
        [3.0, 0.0, 4.0],
        (stiffness, strength, hardening),
    );
    s.node_load("P", 2, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    let found = s.pushover(&PushoverOptions {
        gravity: vec![],
        lateral: LateralPattern::Cases(vec![("P".into(), 1.0)]),
        control: (2, Dof::Ux),
        targets: vec![0.05, -0.05, 0.03],
        step: 0.01,
        second_order: false,
        states: vec![],
        performance: None,
    })?;
    // Force of an elastic part, and of one that yields without hardening.
    let first = (1.0 - hardening) * stiffness;
    let limit = (1.0 - hardening) * strength;
    let mut slid = 0.0;
    for point in &found.pushover().ok_or("curve")?.steps {
        let long = 0.6 * point.displacement;
        let own = (first * (long - slid)).clamp(-limit, limit);
        slid = long - own / first;
        let expected = 0.6 * (hardening * stiffness * long + own);
        assert!(
            (point.load_factor - expected).abs() < 1e-6 * strength,
            "{long}: {} {expected}",
            point.load_factor
        );
    }
    Ok(())
}

#[test]
fn a_pendulum_lifts_and_wrong_uses_are_rejected() -> Checked {
    let code = |fault: AnalysisFault| fault.to_string();
    let mut s = block(PENDULUM, None);
    let linear = code(s.static_linear().err().ok_or("linear")?);
    assert!(
        linear.contains("ENG-E-0013") && linear.contains("springs"),
        "{linear}"
    );
    // Three pendulums under a beam. The first one lifts, and the others take what statics says.
    s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.material("m", &[("E", 200e6), ("G", 80e6)]);
    s.section(
        "beam",
        &[("A", 0.1), ("J", 1e-2), ("Iy", 1e-2), ("Iz", 1e-2)],
    );
    for (id, x, load) in [(1, 0.0, 30.0), (2, 4.0, -100.0), (3, 8.0, -100.0)] {
        s.node(id, [x, 0.0, 0.0]).support(id, &[Dof::Uy, Dof::Rx]);
        s.isolator(
            id,
            &[id],
            &Isolator {
                behavior: PENDULUM,
                vertical_stiffness: 2e6,
                tension_stiffness: None,
                moment_at_bottom: None,
            },
        );
        s.node_load("P", id, [0.0, 0.0, load, 0.0, 0.0, 0.0]);
    }
    s.member(11, [1, 2], "beam", "m");
    s.member(12, [2, 3], "beam", "m");
    s.allow_experimental();
    let found = s.static_nonlinear("P", &[1.0], 100.0)?;
    let states = [1, 2, 3].map(|id| found.cases[0].member(id).and_then(|m| m.isolator));
    for (state, axial) in states.into_iter().zip([0.0, -40.0, -130.0]) {
        let state = state.ok_or("isolator")?;
        assert!((state.axial_force - axial).abs() < 0.01, "{state:?}");
        assert_eq!(state.elongation > 0.0, axial == 0.0);
    }
    // A repeated ID.
    let mut s = block(LEAD, None);
    s.yielding_spring(5, &[1, 2], [1.0, 0.0, 0.0], (1.0, 1.0, 0.1));
    let repeated = code(s.static_nonlinear("P", &[1.0], 1.0).err().ok_or("id")?);
    assert!(repeated.contains("ENG-E-0002"), "{repeated}");
    Ok(())
}
