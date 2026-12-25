//! SOURCE: own derivation, provenance/ENG-ANL-017.md. No published values or oracles.
//!
//! Buildings in time whose elements can yield: against the linear integration while they do
//! not, and against the balance of energy and the strength of the mechanism when they do.
use engine_api::{
    Damper, DirectIntegration, Dof, GroundMotion, Hinge, HingePoint, LocalDamping,
    NonlinearHistory, PartDamping, PowerDamper, Rayleigh, StepRule, Structure, TimeForce,
    TimeHistoryOptions, UnitSystem,
};
use engine_core::math;
use serde_json::Value;

type Checked = Result<(), Box<dyn std::error::Error>>;

const HEIGHT: f64 = 3.0;

/// Hinge that keeps its moment, kN·m, for any axial force.
fn hinge(s: &mut Structure, id: &str, moment: f64) {
    let point = HingePoint {
        axial: 0.0,
        about_y: [moment; 2],
        about_z: [moment; 2],
    };
    let curve = vec![[0.0, 1.0]];
    s.hinge(
        id,
        &Hinge {
            capacity: vec![point],
            exponent: 2.0,
            curve_y: curve.clone(),
            curve_z: curve,
            repeated: 0.0,
        },
    );
}

/// Two eccentric floors on four columns, in kN and m, with hinges of this moment in the columns.
fn building(moment: Option<f64>, floors: u32) -> Structure {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.material("m", &[("E", 30e6), ("G", 12e6)]);
    let section = |a, i| [("A", a), ("J", 2e-3), ("Iy", i), ("Iz", 1.5 * i)];
    s.section("column", &section(0.12, 1.2e-3));
    s.section("beam", &section(0.15, 3e-3));
    if let Some(moment) = moment {
        hinge(&mut s, "h", moment);
    }
    let own = moment.map(|_| "h");
    let corners = [[0.0, 0.0], [6.0, 0.0], [6.0, 5.0], [0.0, 5.0]];
    for floor in 0..=floors {
        for (i, [x, y]) in (1..).zip(corners) {
            s.node(10 * floor + i, [x, y, HEIGHT * f64::from(floor)]);
        }
        if floor == 0 {
            (1..=4).for_each(|i| {
                s.fixed(i);
            });
            continue;
        }
        let at = |i: u32| 10 * floor + i;
        for i in 1..=4 {
            s.member(at(i), [at(i) - 10, at(i)], "column", "m")
                .hinges(own, own);
            s.member(100 + at(i), [at(i), at(i % 4 + 1)], "beam", "m");
        }
        s.diaphragm(at(3), &[1, 2, 4].map(at));
        for (i, mass) in [(1, 12.0), (2, 9.0), (3, 8.0), (4, 11.0)] {
            s.mass(at(i), [mass, mass, 0.0, 0.0, 0.0, 0.0]);
            s.node_load("G", at(i), [0.0, 0.0, -9.81 * mass, 0.0, 0.0, 0.0]);
        }
        s.node_load("P", at(2), [0.0, 40.0, 0.0, 0.0, 0.0, 0.0]);
        s.story(
            &format!("{floor}"),
            HEIGHT * f64::from(floor - 1),
            HEIGHT * f64::from(floor),
        );
    }
    s.allow_experimental();
    s
}

/// Ground motion along X, m/s², of this size.
fn motion(size: f64, direction: [f64; 3]) -> GroundMotion {
    let value = |i: i32| {
        let t = f64::from(i) * 0.02;
        size * (math::sin(9.0 * t) + 0.6 * math::sin(21.0 * t + 0.4)) * math::exp(-0.3 * t)
    };
    GroundMotion {
        direction,
        accelerations: (0..200).map(value).collect(),
    }
}

fn damper(id: &str, coefficient: f64) -> Damper {
    Damper {
        id: id.into(),
        node: 2,
        other_node: Some(13),
        direction: [0.0, 5.0, 3.0],
        coefficient,
    }
}

fn options(motions: Vec<GroundMotion>) -> TimeHistoryOptions {
    TimeHistoryOptions {
        motions,
        time_step: 0.02,
        direct: Some(DirectIntegration::default()),
        nonlinear: Some(NonlinearHistory::default()),
        static_loads: vec![("G".into(), 1.0)],
        nodes: vec![13],
        members: vec![11],
        ..TimeHistoryOptions::default()
    }
}

/// Compares every number with those of the same field.
fn same(a: &Value, b: &Value, path: &str, scale: &dyn Fn(&str) -> f64) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (key, b) in b {
                // What only one of both has, or means another thing in each one.
                if !["energy", "factor", "hinges", "at_station", "node"].contains(&key.as_str()) {
                    same(&a[key], b, key, scale);
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}");
            a.iter().zip(b).for_each(|(a, b)| same(a, b, path, scale));
        }
        (Value::Number(a), Value::Number(b)) => {
            let [a, b] = [a, b].map(|v| v.as_f64().unwrap());
            // A drift, or an extreme of a force.
            let scale = match path {
                "value" if b.abs() < 1.0 => 0.1,
                "value" => 1e5,
                _ => scale(path),
            };
            assert!((a - b).abs() <= 1e-6 * scale, "{path}: {a} {b}");
        }
        _ => assert_eq!(a, b, "{path}"),
    }
}

#[test]
fn without_yielding_it_is_the_linear_integration() -> Checked {
    let s = building(Some(1e6), 2);
    let mut options = options(vec![motion(2.0, [1.0, 0.5, 0.0])]);
    options.rayleigh = Some(Rayleigh::Factors([0.4, 1e-3]));
    options.forces = vec![TimeForce {
        case: "P".into(),
        points: vec![[0.0, 1.0], [1.0, -1.0], [3.0, 0.4]],
        factor: 0.7,
        delay: 0.1,
    }];
    options.direct = Some(DirectIntegration {
        rule: StepRule::HhtAlpha(-0.05),
        substeps: 2,
        damping: LocalDamping {
            dampers: vec![damper("d", 300.0)],
            parts: vec![PartDamping {
                members: vec![11, 112],
                stiffness: 2e-3,
                ..PartDamping::default()
            }],
        },
    });
    let found = s.time_history(&options)?;
    options.nonlinear = None;
    // Without hinges, which a linear analysis rejects.
    let expected = building(None, 2).time_history(&options)?;
    let [a, b] = [&found, &expected].map(|r| serde_json::from_str::<Value>(r.to_json()));
    let (a, b) = (a?, b?);
    let scale = |field: &str| match field {
        "displacements" => 1e-2,
        "velocities" => 0.2,
        "accelerations" => 3.0,
        "time" | "position" | "direction" | "time_step" => 1e-6,
        _ => 1e5,
    };
    for field in ["cases", "time_history"] {
        same(&a[field], &b[field], field, &scale);
    }
    Ok(())
}

#[test]
fn a_floor_that_yields_stops_at_its_mechanism_and_balances_its_energy() -> Checked {
    // Every column turns at both ends: 2 M/h each one.
    let strength = 4.0 * 2.0 * 60.0 / HEIGHT;
    let run = |sense: f64, damped: usize| -> Result<_, Box<dyn std::error::Error>> {
        let mut options = options(vec![motion(sense * 5.0, [1.0, 0.0, 0.0])]);
        // Modal damping, and a damper that is not linear.
        options.modes = damped;
        options.damping = 0.05;
        if let Some(nonlinear) = &mut options.nonlinear {
            nonlinear.dampers = vec![PowerDamper {
                damper: damper("d", 8.0),
                exponent: 0.4,
            }];
        }
        let found = building(Some(60.0), 1).time_history(&options)?;
        assert_eq!(found.time_history().and_then(|h| h.stopped.clone()), None);
        Ok(found)
    };
    let found = run(1.0, 3)?;
    let history = found.time_history().ok_or("history")?;
    let shear =
        |h: &engine_api::TimeHistory| -> Vec<f64> { h.base_shear.iter().map(|v| v[0]).collect() };
    let most = shear(history).iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    assert!(
        most <= strength * (1.0 + 1e-7) && most > 0.97 * strength,
        "{most}"
    );
    for [kinetic, strain, damped, input] in &history.energy {
        assert!((kinetic + strain + damped - input).abs() < 1e-6 * (1.0 + input.abs()));
    }
    let last = history.energy.last().ok_or("energy")?;
    assert!(last[1] > 5.0 && last[2] > 1.0, "{last:?}");
    // The other sense is its mirror, but for the moments of gravity.
    let mirror = run(-1.0, 3)?;
    let mirrored = shear(mirror.time_history().ok_or("history")?);
    for (a, b) in shear(history).iter().zip(&mirrored) {
        assert!((a + b).abs() < 3e-3 * strength, "{a} {b}");
    }
    // The case of the peak has the forces of its instant.
    let peak = &history.peaks[0];
    let case = found.case(&peak.case).ok_or("peak")?;
    let index = (peak.time / history.time_step).round() as usize;
    let base: f64 = (1..=4)
        .filter_map(|i| case.node(i))
        .map(|n| n.reactions[0])
        .sum();
    assert!((base + history.base_shear[index][0]).abs() < 1e-6 * strength);
    let turned = case.member(11).ok_or("member")?;
    assert_eq!(turned.hinges.len(), 2);
    Ok(())
}

#[test]
fn a_damper_keeps_its_force_in_other_units() -> Checked {
    let force = |units: UnitSystem| -> Result<f64, Box<dyn std::error::Error>> {
        use engine_api::Dimension as D;
        let own = |value: f64, dimension| units.unit(dimension).from_si(value);
        let mut s = Structure::plane().with_units(units);
        s.node(1, [0.0; 3])
            .node(2, [own(1.0, D::LENGTH), 0.0, 0.0])
            .fixed(1);
        s.support(2, &[Dof::Uy, Dof::Rz]);
        s.spring(1, &[1, 2], Dof::Ux, own(1e4, D::FORCE_PER_LENGTH));
        s.mass(2, [own(50.0, D::MASS), 0.0, 0.0, 0.0, 0.0, 0.0]);
        s.allow_experimental();
        let mut options = options(vec![motion(own(4.0, D::ACCELERATION), [1.0, 0.0, 0.0])]);
        (options.static_loads, options.nodes, options.members) = (vec![], vec![2], vec![]);
        // N·(s/m)^0.3 to this system.
        let unit = own(1.0, D::FORCE) / math::powf(own(1.0, D::LENGTH), 0.3);
        options.nonlinear = Some(NonlinearHistory {
            dampers: vec![PowerDamper {
                damper: Damper {
                    id: "d".into(),
                    node: 1,
                    other_node: Some(2),
                    direction: [1.0, 0.0, 0.0],
                    coefficient: 60.0 * unit,
                },
                exponent: 0.3,
            }],
            ..NonlinearHistory::default()
        });
        let found = s.time_history(&options)?;
        let history = found.time_history().ok_or("history")?;
        let forces = &history.dampers[0].forces;
        let speeds = &history.nodes[0].velocities;
        for (force, v) in forces.iter().zip(speeds) {
            let v = v[0] / own(1.0, D::LENGTH);
            if v.abs() > 1e-3 {
                let expected = 60.0 * math::powf(v.abs(), 0.3) * v.signum();
                assert!((force / own(1.0, D::FORCE) - expected).abs() < 1e-6 * 60.0);
            }
        }
        Ok(forces[100] / own(1.0, D::FORCE))
    };
    let [a, b] = [force(UnitSystem::Si)?, force(UnitSystem::KipInch)?];
    assert!(a.abs() > 1.0 && (a - b).abs() < 1e-5 * a.abs(), "{a} {b}");
    Ok(())
}
