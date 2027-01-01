//! SOURCE: own derivation, provenance/ENG-ANL-017.md. No published values or oracles.
//!
//! Buildings in time whose elements can yield: against the linear integration while they do
//! not, and against the balance of energy and the strength of the mechanism when they do.
use engine_api::{
    CancelToken, Damper, DampingState, DirectIntegration, Dof, EnergyGroup, GroundMotion, Hinge,
    HingeEnd, HingePoint, HistoryStates, LocalDamping, NonlinearHistory, PartDamping, PowerDamper,
    Rayleigh, StepRule, Structure, TimeForce, TimeHistoryOptions, UnitSystem,
};
use engine_core::math;
use serde_json::{json, Value};

mod support;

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
        rotation: false,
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
                    rotation: false,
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

/// Both ends of every column of a building of one floor.
fn ends() -> Vec<(u32, HingeEnd)> {
    let both = |id| [HingeEnd::I, HingeEnd::J].map(|end| (id, end));
    (11..15).flat_map(both).collect()
}

#[test]
fn what_is_written_in_time_is_what_the_cases_have() -> Checked {
    let run = |every: usize| {
        let mut shaken = motion(9.0, [1.0, 0.4, 0.0]);
        shaken.accelerations.truncate(24);
        let mut options = options(vec![shaken]);
        options.nonlinear = Some(NonlinearHistory {
            histories: Some(HistoryStates {
                every,
                hinges: ends(),
                stories: true,
                ..HistoryStates::default()
            }),
            energy_groups: Some(vec![]),
            ..NonlinearHistory::default()
        });
        building(Some(60.0), 1).time_history(&options)
    };
    let (found, some) = (run(1)?, run(7)?);
    let history = found.time_history().ok_or("history")?;
    let all = history.histories.as_ref().ok_or("states")?;
    let few = some.time_history().and_then(|h| h.histories.as_ref());
    let few = few.ok_or("states")?;
    assert_eq!(all.index, (0..24).collect::<Vec<_>>());
    assert_eq!(few.index, [0, 7, 14, 21, 23]);
    assert_eq!(few.hinges.len(), 8);

    let peak = &history.peaks[0];
    let at = (peak.time / history.time_step).round() as usize;
    assert!(at > 0);
    let case = |name: &str| found.case(name).ok_or("case");
    let (most, least, then) = (case("maximum")?, case("minimum")?, case(&peak.case)?);
    let close = |a: f64, b: f64| assert!((a - b).abs() <= 1e-9 * (1.0 + b.abs()), "{a} {b}");
    let (mut energy, mut turned) = (vec![0.0; 24], 0.0_f64);
    for (own, less) in all.hinges.iter().zip(&few.hinges) {
        let state = |case: &engine_api::CaseResults| {
            let position = if own.end == HingeEnd::I { 0.0 } else { 1.0 };
            let mut hinges = case.member(own.member).into_iter().flat_map(|m| &m.hinges);
            hinges
                .find(|h| h.position == position)
                .cloned()
                .ok_or("hinge")
        };
        let (most, least, then) = (state(most)?, state(least)?, state(then)?);
        let extremes = |values: &mut dyn Iterator<Item = f64>| {
            values.fold([f64::MIN, f64::MAX], |[a, b], v| [a.max(v), b.min(v)])
        };
        for axis in [0, 1] {
            let [a, b] = extremes(&mut own.moment.iter().map(|m| m[axis]));
            close(a, most.moment[axis]);
            close(b, least.moment[axis]);
            let [a, b] = extremes(&mut own.plastic_rotation.iter().map(|m| m[axis]));
            close(a, most.plastic_rotation[axis]);
            close(b, least.plastic_rotation[axis]);
        }
        let [a, b] = extremes(&mut own.axial_force.iter().copied());
        close(a, most.axial_force);
        close(b, least.axial_force);
        close(extremes(&mut own.usage.iter().copied())[0], most.usage);
        close(own.traveled[23], most.traveled);
        assert_eq!(own.moment[at], then.moment);
        assert_eq!(own.plastic_rotation[at], then.plastic_rotation);
        for (row, index) in few.index.iter().enumerate() {
            assert_eq!(less.moment[row], own.moment[*index]);
            assert_eq!(less.usage[row], own.usage[*index]);
        }
        // It only turns with its whole strength, and the sum of its work is that of the floor.
        let mut work = 0.0;
        for (i, energy) in energy.iter_mut().enumerate().skip(1) {
            let turn = [0, 1].map(|a| own.plastic_rotation[i][a] - own.plastic_rotation[i - 1][a]);
            if turn != [0.0; 2] {
                close(own.usage[i], 1.0);
            }
            turned = turned.max(own.plastic_rotation[i][0].abs());
            for (axis, turn) in turn.iter().enumerate() {
                work += turn * (own.moment[i][axis] + own.moment[i - 1][axis]) / 2.0;
            }
            *energy += work;
        }
    }
    assert!(turned > 1e-3, "{turned}");
    assert_eq!(history.hinge_energy.len(), 24);
    assert!(history.energy_groups.is_empty());
    for (a, b) in history.hinge_energy.iter().zip(&energy) {
        assert!((a - b).abs() < 1e-9 * (1.0 + energy[23]), "{a} {b}");
    }
    assert!(energy[23] > 1.0 && energy[23] < history.energy[23][1]);

    // The floor, by its four vertical lines.
    let story = all.story("1").ok_or("story")?;
    let drifts = |case: &engine_api::CaseResults| {
        let own = case.stories[0].drift_x.as_ref().ok_or("drift")?;
        Ok::<_, &str>([own.max.value, own.min.value])
    };
    let greatest = story.drift_x.iter().fold(0.0_f64, |m, d| m.max(d.abs()));
    let [a, b] = [drifts(most)?[0], drifts(least)?[1]];
    close(greatest, a.abs().max(b.abs()));
    let [a, b] = drifts(then)?;
    close(story.drift_x[at], if b.abs() > a.abs() { b } else { a });
    Ok(())
}

#[test]
fn groups_of_a_building_share_its_energy() -> Checked {
    // Yields in its columns, with a wall, and with a footing that lifts.
    let run = |substeps: usize| {
        let mut s = building(Some(60.0), 1);
        s.node(50, [3.0, 0.0, 0.0]).node(51, [3.0, 0.0, 3.0]);
        s.shell(70, [50, 2, 12, 51], 0.02, "m", None);
        for dof in [Dof::Ux, Dof::Uy] {
            s.spring(80 + dof as u32, &[50], dof, 1e5);
        }
        s.support(51, &[Dof::Uy]);
        s.limited_spring(90, &[50], Dof::Uz, 2e5, [Some(0.0), None]);
        let mut options = options(vec![motion(6.0, [1.0, 0.5, 0.0])]);
        options.direct = Some(DirectIntegration {
            rule: StepRule::HhtAlpha(-0.05),
            substeps,
            damping: LocalDamping {
                dampers: vec![damper("line", 30.0)],
                // Over two groups.
                parts: vec![PartDamping {
                    members: vec![11, 12, 111],
                    shells: vec![70],
                    stiffness: 2e-3,
                    ..PartDamping::default()
                }],
            },
        });
        options.nonlinear = Some(NonlinearHistory {
            dampers: vec![PowerDamper {
                damper: damper("power", 8.0),
                exponent: 0.4,
            }],
            energy_groups: Some(vec![
                EnergyGroup {
                    id: "columns".into(),
                    members: vec![11, 12, 13, 14],
                    dampers: vec!["power".into()],
                    ..EnergyGroup::default()
                },
                EnergyGroup {
                    id: "floor".into(),
                    members: vec![111, 112, 113, 114],
                    ..EnergyGroup::default()
                },
                EnergyGroup {
                    id: "wall".into(),
                    shells: vec![70],
                    dampers: vec!["line".into()],
                    ..EnergyGroup::default()
                },
                EnergyGroup {
                    id: "ground".into(),
                    members: vec![80 + Dof::Ux as u32, 80 + Dof::Uy as u32, 90],
                    ..EnergyGroup::default()
                },
            ]),
            ..NonlinearHistory::default()
        });
        s.time_history(&options)
    };
    for substeps in [1, 2] {
        let found = run(substeps)?;
        let history = found.time_history().ok_or("history")?;
        assert_eq!(history.stopped, None);
        let groups = &history.energy_groups;
        let most = |k: usize| {
            history
                .energy
                .iter()
                .fold(0.0_f64, |m, e| m.max(e[k].abs()))
        };
        for (i, [_, strain, damped, _]) in history.energy.iter().enumerate() {
            let work: f64 = groups.iter().map(|g| g.work[i]).sum();
            let spent: f64 = groups.iter().map(|g| g.damped[i]).sum();
            assert!(
                (work - strain).abs() < 1e-9 * most(1),
                "{i}: {work} {strain}"
            );
            assert!(
                (spent - damped).abs() < 1e-9 * most(2),
                "{i}: {spent} {damped}"
            );
        }
        for group in groups {
            let size = |v: &[f64]| v.iter().fold(0.0_f64, |m, e| m.max(e.abs()));
            assert!(size(&group.work) > 1e-4 * most(1), "{}", group.id);
            assert_eq!(size(&group.damped) > 0.0, group.id != "ground");
        }
        // Those of the hinges are in the columns.
        let (hinges, columns) = (history.hinge_energy[199], groups[0].work[199]);
        assert!(
            hinges > 1.0 && hinges < columns * 1.001,
            "{hinges} {columns}"
        );
    }
    Ok(())
}

#[test]
fn a_linear_spring_and_its_damper_share_what_a_push_gives() -> Checked {
    // 24 kN at once on 2 MN/m with critical damping, 2 √(k m) = 200 kN·s/m: it ends at 12 mm.
    // The push gives 24 kN · 12 mm = 288 J; the spring keeps ½ k u² = 144 J, and the rest is
    // of the damper, whose force is the same as that of c/k by the stiffness of the spring.
    let run = |apart: bool| {
        let mut s = Structure::space();
        s.node(1, [0.0; 3]).node(2, [1.0, 0.0, 0.0]).fixed(1);
        s.support(2, &[Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz]);
        s.spring(5, &[1, 2], Dof::Ux, 2e6);
        s.mass(2, [5000.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        s.node_load("P", 2, [24e3, 0.0, 0.0, 0.0, 0.0, 0.0]);
        s.allow_experimental();
        let mut options = options(vec![]);
        (options.static_loads, options.nodes, options.members) = (vec![], vec![2], vec![]);
        options.forces = vec![TimeForce {
            case: "P".into(),
            points: vec![[0.0, 1.0], [2.0, 1.0]],
            factor: 1.0,
            delay: 0.0,
        }];
        options.steps = 76;
        let damping = if apart {
            LocalDamping {
                dampers: vec![Damper {
                    id: "d".into(),
                    node: 1,
                    other_node: Some(2),
                    direction: [1.0, 0.0, 0.0],
                    coefficient: 2e5,
                    rotation: false,
                }],
                parts: vec![],
            }
        } else {
            LocalDamping {
                dampers: vec![],
                parts: vec![PartDamping {
                    members: vec![5],
                    stiffness: 0.1,
                    ..PartDamping::default()
                }],
            }
        };
        options.direct = Some(DirectIntegration {
            damping,
            ..DirectIntegration::default()
        });
        options.nonlinear = Some(NonlinearHistory {
            energy_groups: Some(vec![EnergyGroup {
                id: "link".into(),
                members: vec![5],
                dampers: if apart { vec!["d".into()] } else { vec![] },
                ..EnergyGroup::default()
            }]),
            ..NonlinearHistory::default()
        });
        s.time_history(&options)
    };
    let (apart, inside) = (run(true)?, run(false)?);
    let [apart, inside] = [&apart, &inside].map(|r| r.time_history());
    let (apart, inside) = (apart.ok_or("history")?, inside.ok_or("history")?);
    let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-5, "{a} {b}");
    let u = |i: usize| apart.nodes[0].displacements[i][0];
    let forces = &apart.dampers[0].forces;
    let (one, other) = (&apart.energy_groups[0], &inside.energy_groups[0]);
    let mut damped = 0.0;
    for i in 0..one.work.len() {
        if i > 0 {
            damped += (u(i) - u(i - 1)) * (forces[i] + forces[i - 1]) / 2.0;
        }
        close(one.work[i], 1e6 * u(i) * u(i));
        close(one.damped[i], damped);
        close(other.work[i], one.work[i]);
        close(other.damped[i], one.damped[i]);
    }
    let last = one.work.len() - 1;
    for (value, expected) in [(one.work[last], 144.0), (one.damped[last], 144.0)] {
        assert!((value - expected).abs() < 1e-3, "{value} {expected}");
    }
    assert!((apart.energy[last][3] - 288.0).abs() < 1e-3);
    Ok(())
}

/// Column of 3 m with 500 kN on top, whose hinge loses 95 % of its moment, in SI.
fn falling() -> Structure {
    let mut s = Structure::space();
    s.node(1, [0.0; 3]).node(2, [0.0, 0.0, 3.0]).fixed(1);
    s.material("m", &[("E", 2e11), ("G", 8e10)]);
    s.section("s", &[("A", 0.01), ("J", 1e-5), ("Iy", 1e-4), ("Iz", 1e-4)]);
    let curve = vec![[0.0, 1.0], [0.05, 0.05]];
    let point = HingePoint {
        axial: 0.0,
        about_y: [9e4; 2],
        about_z: [9e4; 2],
    };
    s.hinge(
        "h",
        &Hinge {
            capacity: vec![point],
            exponent: 2.0,
            curve_y: curve.clone(),
            curve_z: curve,
            repeated: 1.0,
        },
    );
    s.member(1, [1, 2], "s", "m").hinges(Some("h"), None);
    s.mass(2, [5e4, 5e4, 0.0, 0.0, 0.0, 0.0]);
    s.node_load("G", 2, [0.0, 0.0, -5e5, 0.0, 0.0, 0.0]);
    s.story("1", 0.0, 3.0);
    s.allow_experimental();
    s
}

#[test]
fn a_column_that_falls_stops_where_rotations_are_no_longer_small() -> Checked {
    let run = |rotation_limit: Option<f64>| {
        let mut options = options(vec![motion(5.0, [1.0, 0.0, 0.0])]);
        (options.nodes, options.members) = (vec![2], vec![1]);
        options.nonlinear = Some(NonlinearHistory {
            second_order: true,
            rotation_limit,
            histories: Some(HistoryStates {
                hinges: vec![(1, HingeEnd::I)],
                every: 4,
                ..HistoryStates::default()
            }),
            ..NonlinearHistory::default()
        });
        falling().time_history(&options)
    };
    let (whole, found) = (run(None)?, run(Some(0.1))?);
    let free = &whole.time_history().ok_or("history")?;
    let history = found.time_history().ok_or("history")?;
    let rows = &history.nodes[0].displacements;
    let count = rows.len();
    assert!(count > 10 && count < free.nodes[0].displacements.len());
    assert_eq!(rows[..], free.nodes[0].displacements[..count]);
    assert_eq!(history.energy[..], free.energy[..count]);
    assert_eq!(history.base_shear[..], free.base_shear[..count]);
    // The chord of the column, from above, and its end.
    let turns = |u: &[f64; 6]| {
        [
            math::hypot(u[0], u[1]) / 3.0,
            math::sqrt(u[3] * u[3] + u[4] * u[4] + u[5] * u[5]),
        ]
    };
    assert!(rows.iter().all(|u| turns(u).iter().all(|t| *t <= 0.1)));
    assert!(rows.iter().all(|u| math::hypot(u[0], u[1]) <= 0.3));
    let [chord, end] = turns(&free.nodes[0].displacements[count]);
    assert!(chord.max(end) > 0.1);
    let states = history.histories.as_ref().ok_or("states")?;
    assert_eq!(states.index.last(), Some(&(count - 1)));
    assert!(
        states.hinges[0].plastic_rotation[states.index.len() - 1][1].abs()
            + states.hinges[0].plastic_rotation[states.index.len() - 1][0].abs()
            > 0.01
    );
    // The greatest drift is that of its last row, which is valid.
    let drift = found.case("maximum").ok_or("case")?.stories[0]
        .drift_x
        .as_ref()
        .ok_or("x")?;
    assert!(drift.max.value.abs() <= 0.1);

    let document: Value = serde_json::from_str(found.to_json())?;
    let warnings = document["diagnostics"].as_array().ok_or("diagnostics")?;
    let stop = |w: &&Value| w["code"] == "API-W-HISTORY-STOPPED";
    let warning = warnings.iter().find(stop).ok_or("warning")?;
    let (data, kind) = (
        &warning["data"],
        if end > chord { "node" } else { "member" },
    );
    assert_eq!(data["limit"], "rotation_limit");
    assert_eq!(data["rotation_limit"], 0.1);
    assert_eq!(data[format!("{kind}_id")], if end > chord { 2 } else { 1 });
    let number = |key: &str| data[key].as_f64().ok_or("number");
    assert!((number("rotation")? - chord.max(end)).abs() < 1e-12);
    assert!((number("time")? - 0.02 * count as f64).abs() < 1e-12);
    let stopped = history.stopped.as_ref().ok_or("stopped")?;
    assert!(stopped.contains(&format!("The {kind} ")), "{stopped}");
    assert!(stopped.contains("rotation_limit"), "{stopped}");
    Ok(())
}

#[test]
fn an_oblique_line_turns_what_its_ends_say() -> Checked {
    // From (0, 0, 0) to (3, 0, 4), whose end moves (0.3, 0.2, 0.1) against three springs: 0.26 m
    // along it and √(0.14 − 0.26²) = 0.26907 m across, over 5 m.
    let expected = math::sqrt(0.14 - 0.26 * 0.26) / 5.0;
    assert!((expected - 0.05381).abs() < 1e-5);
    for kind in ["member", "shell"] {
        let run = |rotation_limit: f64| {
            let mut s = Structure::space();
            s.node(1, [0.0; 3]).node(2, [3.0, 0.0, 4.0]).fixed(1);
            s.support(2, &[Dof::Rx, Dof::Ry, Dof::Rz]);
            s.material("soft", &[("E", 1e-3), ("G", 4e-4)]);
            if kind == "member" {
                s.section("s", &[("A", 1.0), ("J", 1.0), ("Iy", 1.0), ("Iz", 1.0)]);
                s.member(7, [1, 2], "s", "soft");
            } else {
                // Its other sides turn less.
                s.node(3, [3.0, 8.0, 4.0]).fixed(3);
                s.shell(7, [1, 2, 3], 0.1, "soft", None);
            }
            for (id, dof) in [(21, Dof::Ux), (22, Dof::Uy), (23, Dof::Uz)] {
                s.spring(id, &[2], dof, 1e6);
            }
            s.mass(2, [100.0, 100.0, 100.0, 0.0, 0.0, 0.0]);
            s.node_load("G", 2, [3e5, 2e5, 1e5, 0.0, 0.0, 0.0]);
            s.allow_experimental();
            let mut options = options(vec![motion(0.0, [1.0, 0.0, 0.0])]);
            options.motions[0].accelerations.truncate(3);
            (options.nodes, options.members) = (vec![2], vec![]);
            options.nonlinear = Some(NonlinearHistory {
                rotation_limit: Some(rotation_limit),
                ..NonlinearHistory::default()
            });
            s.time_history(&options)
        };
        let whole = run(expected * (1.0 + 1e-6))?;
        assert_eq!(whole.time_history().and_then(|h| h.stopped.clone()), None);
        let fault = run(expected * (1.0 - 1e-6))
            .err()
            .ok_or("fault")?
            .to_string();
        for part in ["ENG-E-0010", "static_loads", &format!("{kind} 7"), "0.0538"] {
            assert!(fault.contains(part), "{fault}");
        }
    }
    Ok(())
}

/// The falling column as a document, with what `nonlinear` has.
fn document(steps: usize, size: f64, nonlinear: &Value) -> Value {
    let mut shaken = motion(size, [1.0, 0.0, 0.0]).accelerations;
    shaken.resize(steps, 0.0);
    let mut own = json!({"tolerance": 1e-8, "max_iterations": 25, "second_order": true});
    for (key, value) in nonlinear.as_object().into_iter().flatten() {
        own[key] = value.clone();
    }
    let options = json!({"mode_count": 1, "mass_kind": "lumped", "damping": 0.05, "time_step": 0.02,
        "motions": [{"direction": [1.0, 0.0, 0.0], "accelerations": shaken}],
        "direct": {"rule": "average_acceleration"}, "nonlinear": own,
        "history_nodes": [], "history_members": [],
        "static_loads": [{"case": "G", "factor": 1.0}]});
    falling().document(json!({"method": "timeHistory", "options": options}))
}

#[test]
fn every_instant_says_how_far_it_is() -> Checked {
    let run = |steps, size, nonlinear: Value| {
        let mut seen = vec![];
        let text = document(steps, size, &nonlinear).to_string();
        let found = support::checked_run(&text, &CancelToken::new(), |p| {
            seen.push((p.stage, p.completed, p.total));
        });
        (seen, found.document)
    };
    let (seen, text) = run(1000, 0.1, json!({}));
    assert!(
        seen.iter().all(|(_, _, total)| *total == 1005),
        "{text:.500}"
    );
    assert!(seen.windows(2).all(|pair| pair[0].1 < pair[1].1));
    let steps: Vec<_> = seen.iter().filter(|s| s.0 == "timeHistoryStep").collect();
    assert_eq!(steps.len(), 999);
    assert_eq!((steps[0].1, steps[998].1), (4, 1002));
    let last = seen[seen.len() - 3..].iter().map(|s| (s.0, s.1));
    let ends = [
        ("timeHistory", 1003),
        ("recovery", 1004),
        ("serialization", 1005),
    ];
    assert_eq!(last.collect::<Vec<_>>(), ends);
    // One that stops goes from where it is to the end.
    let (seen, _) = run(200, 5.0, json!({"rotation_limit": 0.1}));
    let steps = seen.iter().filter(|s| s.0 == "timeHistoryStep").count();
    assert!(steps > 10 && steps < 199, "{steps}");
    assert!(seen.windows(2).all(|pair| pair[0].1 < pair[1].1));
    assert_eq!(seen.last(), Some(&("serialization", 205, 205)));
    Ok(())
}

#[test]
fn what_cannot_be_written_is_rejected_with_its_place() -> Checked {
    let (i, j) = (
        json!({"member": 1, "end": "i"}),
        json!({"member": 1, "end": "j"}),
    );
    let group = |id: &str| json!({"id": id, "members": [1]});
    for (own, code, cause) in [
        (json!({"histories": {"hinges": [j]}}), "ENG-E-0010", "end j"),
        (
            json!({"histories": {"hinges": [i, i]}}),
            "ENG-E-0002",
            "repeated",
        ),
        (
            json!({"histories": {"hinges": [{"member": 9, "end": "i"}]}}),
            "ENG-E-0003",
            "9",
        ),
        (
            json!({"histories": {"isolators": [4]}}),
            "ENG-E-0003",
            "isolator 4",
        ),
        (
            json!({"histories": {"every": 3}}),
            "ENG-E-0010",
            "asks for nothing",
        ),
        (
            json!({"histories": {"every": 0, "stories": true}}),
            "",
            "every",
        ),
        (
            json!({"energy_groups": [group("a"), group("a")]}),
            "ENG-E-0002",
            "a",
        ),
        (
            json!({"energy_groups": [group("a"), group("b")]}),
            "ENG-E-0010",
            "member 1",
        ),
        (
            json!({"energy_groups": [{"id": "a"}]}),
            "ENG-E-0010",
            "energy_groups a",
        ),
        (
            json!({"energy_groups": [{"id": "a", "members": [8]}]}),
            "ENG-E-0003",
            "8",
        ),
        (
            json!({"energy_groups": [{"id": "a", "shells": [8]}]}),
            "ENG-E-0003",
            "shell 8",
        ),
        (
            json!({"energy_groups": [{"id": "a", "dampers": ["d"]}]}),
            "ENG-E-0003",
            "damper d",
        ),
        (json!({"rotation_limit": 0.0}), "", "rotation_limit"),
    ] {
        let text = document(5, 1.0, &own).to_string();
        let found = support::checked_run(&text, &CancelToken::new(), |_| {});
        let found: Value = serde_json::from_str(&found.document)?;
        let first = &found["diagnostics"][0];
        assert_eq!(first["severity"], "error", "{own}: {first}");
        if !code.is_empty() {
            assert_eq!(first["code"], code, "{own}: {first}");
        }
        assert!(
            first["cause"].as_str().ok_or("cause")?.contains(cause),
            "{own}: {first}"
        );
    }
    // Without stories.
    let mut none = document(5, 1.0, &json!({"histories": {"stories": true}}));
    none["model"]["stories"] = json!([]);
    let found = engine_api::run(&none.to_string(), &CancelToken::new(), |_| {});
    assert!(
        found.document.contains("has no `stories`"),
        "{}",
        found.document
    );
    Ok(())
}

#[test]
fn a_damping_that_means_nothing_is_rejected_with_its_place() -> Checked {
    let part = |own: Value| json!({"rule": "average_acceleration", "part_damping": [own]});
    let elastic = json!({"members": [1], "stiffness": 1e-3, "elastic_part": true});
    // What changes in `options`, whether the structure still has its hinge, and the cause.
    for (change, hinged, cause) in [
        (json!({"direct": part(elastic.clone())}), true, ""),
        (
            json!({"direct": part(elastic.clone()), "nonlinear": null, "mode_count": null,
                "damping": null}),
            false,
            "part_damping[0]: `elastic_part` needs `nonlinear`",
        ),
        (
            json!({"direct": part(json!({"members": [1, 5], "stiffness": 1e-3,
                "elastic_part": true}))}),
            true,
            "part_damping[0]: `elastic_part` is only for bars that are elastic between their hinges, not for member 5",
        ),
        (
            json!({"direct": part(json!({"members": [1], "elastic_part": true}))}),
            true,
            "part_damping[0]: it needs a factor",
        ),
        (
            json!({"mode_count": null, "damping": null}),
            true,
            "`damping_state` says where",
        ),
    ] {
        let mut own = document(5, 1.0, &json!({"damping_state": "after_static_loads"}));
        own["model"]["springs"] =
            json!([{"id": 5, "kind": "spring.linear", "nodes": [2], "dof": "Ux", "k": 10.0}]);
        if !hinged {
            let beam = own["model"]["members"][0].as_object_mut().ok_or("member")?;
            beam.retain(|key, _| !key.starts_with("hinge"));
        }
        let options = own["analyses"][0]["options"]
            .as_object_mut()
            .ok_or("options")?;
        for (key, value) in change.as_object().into_iter().flatten() {
            options.remove(key);
            if !value.is_null() {
                options.insert(key.clone(), value.clone());
            }
        }
        let found = support::checked_run(&own.to_string(), &CancelToken::new(), |_| {});
        let found: Value = serde_json::from_str(&found.document)?;
        let first = &found["diagnostics"][0];
        if cause.is_empty() {
            assert!(found["time_history"]["periods"][0].is_number(), "{first}");
        } else {
            assert_eq!(first["severity"], "error", "{first}");
            let text = first["cause"].as_str().ok_or("cause")?;
            assert!(text.contains(cause), "{text}");
        }
    }
    Ok(())
}

/// Mast of 3 m, in kN and m, with a hinge of 300 kN·m at its foot and 500 kN of weight on top:
/// `k = 3EI/H³` = 4444 kN/m and `ω = √(k/m)` = 9.337 rad/s. Its foot is `arm` over its node.
fn mast(strength: f64, arm: f64) -> Structure {
    let mut s = Structure::space().with_units(UnitSystem::KilonewtonMeter);
    s.node(1, [0.0, 0.0, -arm])
        .node(2, [0.0, 0.0, HEIGHT])
        .fixed(1);
    s.material("m", &[("E", 2e8), ("G", 8e7)]);
    s.section("s", &[("A", 0.01), ("J", 1e-5), ("Iy", 2e-4), ("Iz", 2e-4)]);
    let point = HingePoint {
        axial: 0.0,
        about_y: [strength; 2],
        about_z: [strength; 2],
    };
    let curve = vec![[0.0, 1.0]];
    s.hinge(
        "h",
        &Hinge {
            capacity: vec![point],
            exponent: 2.0,
            curve_y: curve.clone(),
            curve_z: curve,
            repeated: 1.0,
        },
    );
    let bar = s.member(1, [1, 2], "s", "m").hinges(Some("h"), None);
    if arm != 0.0 {
        bar.offsets([0.0, 0.0, arm], [0.0; 3]);
    }
    s.mass(2, [MAST, MAST, MAST, 0.0, 0.0, 0.0]);
    s.node_load("G", 2, [0.0, 0.0, -500.0, 0.0, 0.0, 0.0]);
    s.node_load("P", 2, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    s.allow_experimental();
    s
}

const MAST: f64 = 500.0 / 9.80665;

fn mast_options(motions: Vec<GroundMotion>) -> TimeHistoryOptions {
    let mut options = options(motions);
    (options.static_loads, options.nodes, options.members) = (vec![], vec![2], vec![1]);
    options.nonlinear = Some(NonlinearHistory {
        histories: Some(HistoryStates {
            hinges: vec![(1, HingeEnd::I)],
            ..HistoryStates::default()
        }),
        energy_groups: Some(vec![EnergyGroup {
            id: "mast".into(),
            members: vec![1],
            ..EnergyGroup::default()
        }]),
        ..NonlinearHistory::default()
    });
    options
}

#[test]
fn the_damping_of_the_elastic_part_never_adds_to_what_a_hinge_resists() -> Checked {
    let strength = 300.0;
    let omega = math::sqrt(3.0 * 4e4 / (HEIGHT * HEIGHT * HEIGHT) / MAST);
    let time = 2.0 * 0.05 / omega;
    let run = |strength: f64, arm: f64, elastic_part: bool| {
        let mut options = mast_options(vec![motion(6.0, [1.0, 0.0, 0.0])]);
        options.direct = Some(DirectIntegration {
            substeps: 10,
            damping: LocalDamping {
                dampers: vec![],
                parts: vec![PartDamping {
                    members: vec![1],
                    stiffness: time,
                    elastic_part,
                    ..PartDamping::default()
                }],
            },
            ..DirectIntegration::default()
        });
        mast(strength, arm).time_history(&options)
    };
    // All of the moment at the foot, with that of the damping, holds the mass.
    let foot = |found: &engine_api::TimeHistory| -> Vec<f64> {
        let rows = found.nodes[0].accelerations.iter();
        rows.map(|a| MAST * a[0] * HEIGHT).collect()
    };
    let most = |values: &[f64]| values.iter().fold(0.0_f64, |m, v| m.max(v.abs()));

    let (found, before) = (run(strength, 0.0, true)?, run(strength, 0.0, false)?);
    let [found, before] = [&found, &before].map(|r| r.time_history().ok_or("history"));
    let (found, before) = (found?, before?);
    let moments = foot(found);
    assert!((most(&moments) - strength).abs() < 1e-5 * strength);
    assert!(
        most(&foot(before)) > 1.05 * strength,
        "{}",
        most(&foot(before))
    );
    let hinge = &found.histories.as_ref().ok_or("states")?.hinges[0];
    let mut work = 0.0;
    for (i, moment) in moments.iter().enumerate() {
        let own = hinge.moment[i];
        assert!((own[0].abs() - moment.abs()).abs() < 1e-5 * strength);
        assert!(own[1].abs() < 1e-6 * strength);
        if i > 0 {
            let turn = hinge.traveled[i] - hinge.traveled[i - 1];
            work += turn * strength;
        }
        let [kinetic, strain, damped, input] = found.energy[i];
        assert!((kinetic + strain + damped - input).abs() < 1e-6 * (1.0 + input.abs()));
        let group = &found.energy_groups[0];
        assert!((group.work[i] - strain).abs() < 1e-9 * (1.0 + input));
        assert!((group.damped[i] - damped).abs() < 1e-9 * (1.0 + input));
        // The steps that start to turn do so with a little less.
        assert!(found.hinge_energy[i] <= work * (1.0 + 1e-9) + 1e-9);
        assert!(found.hinge_energy[i] >= 0.98 * work, "{i}");
    }
    assert!(hinge.traveled[199] > 0.02, "{}", hinge.traveled[199]);
    // What is left of the work of the bar is what it can give back, M²/2K, and its damping only
    // takes energy, but for the error of a step.
    let kept = |i: usize| found.energy[i][1] - found.hinge_energy[i];
    let bound = strength * strength / (2.0 * 3.0 * 4e4 / HEIGHT);
    for i in 1..200 {
        assert!(
            kept(i) > -1e-3 * bound && kept(i) < 1.02 * bound,
            "{i} {}",
            kept(i)
        );
        assert!(
            found.energy[i][2] >= found.energy[i - 1][2] - 1e-4 * bound,
            "{i} {}",
            (found.energy[i][2] - found.energy[i - 1][2]) / bound
        );
    }
    assert!((1..200).any(|i| kept(i) > 0.95 * bound));

    // The same bar on its own: `M = K (e + a e')`, with e the elastic rotation of its chord and
    // K = 3EI/H, up to the strength. Then `e' = (Mp/K − e)/a`, and the hinge turns the rest.
    let stiffness = 3.0 * 4e4 / HEIGHT;
    let ground = motion(6.0, [1.0, 0.0, 0.0]).accelerations;
    let steps = 200;
    let h = 0.02 / f64::from(steps);
    let rate = |[_, v, e]: [f64; 3], ground: f64| {
        let free = stiffness * (e + time * v / HEIGHT);
        let moment = free.clamp(-strength, strength);
        let slow = if free == moment {
            v / HEIGHT
        } else {
            (moment / stiffness - e) / time
        };
        [v, -moment / HEIGHT / MAST - ground, slow]
    };
    let (mut state, mut largest, mut apart) = ([0.0; 3], 0.0_f64, 0.0_f64);
    for (i, pair) in ground.windows(2).enumerate() {
        for k in 0..steps {
            let at = |part: f64| {
                let part = (f64::from(k) + part) / f64::from(steps);
                pair[0] + part * (pair[1] - pair[0])
            };
            let ahead = |s: [f64; 3], d: [f64; 3], by: f64| -> [f64; 3] {
                [0, 1, 2].map(|j| s[j] + by * d[j])
            };
            let a = rate(state, at(0.0));
            let b = rate(ahead(state, a, h / 2.0), at(0.5));
            let c = rate(ahead(state, b, h / 2.0), at(0.5));
            let d = rate(ahead(state, c, h), at(1.0));
            let sum = [0, 1, 2].map(|j| a[j] + 2.0 * b[j] + 2.0 * c[j] + d[j]);
            state = ahead(state, sum, h / 6.0);
        }
        let own = found.nodes[0].displacements[i + 1][0];
        largest = largest.max(state[0].abs());
        apart = apart.max((own - state[0]).abs());
    }
    assert!(
        largest > 0.05 && apart < 3e-3 * largest,
        "{apart} of {largest}"
    );

    // With rigid arms the bar is the same one.
    let arms = run(strength, 0.5, true)?;
    let arms = arms.time_history().ok_or("history")?;
    for (a, b) in arms.hinge_energy.iter().zip(&found.hinge_energy) {
        assert!((a - b).abs() < 1e-6 * found.hinge_energy[199], "{a} {b}");
    }
    // Without yielding, it is the damping of the whole bar.
    let (one, other) = (run(1e6, 0.0, true)?, run(1e6, 0.0, false)?);
    let [one, other] = [&one, &other].map(|r| r.time_history().ok_or("history"));
    let (one, other) = (one?, other?);
    let size = most(&foot(other));
    for (a, b) in foot(one).iter().zip(foot(other)) {
        assert!((a - b).abs() < 1e-7 * size, "{a} {b}");
    }
    let last = one.energy[199][3];
    for (a, b) in one.energy.iter().zip(&other.energy) {
        assert!((a[2] - b[2]).abs() < 1e-7 * last);
    }
    Ok(())
}

#[test]
fn a_hinge_says_when_it_starts_to_turn() -> Checked {
    // Under 80 kN at once, `k u = 80 (1 − cos ωt)` is 100 kN, what the hinge resists over 3 m,
    // when `cos ωt = −1/4`: at 0.1953 s, in the step 391 of 0.5 ms. Under 40 kN it is never.
    let run = |force: f64, every: usize| {
        let mut options = mast_options(vec![GroundMotion {
            direction: [1.0, 0.0, 0.0],
            accelerations: vec![-force / MAST; 500],
        }]);
        options.time_step = 5e-4;
        if let Some(states) = options
            .nonlinear
            .as_mut()
            .and_then(|n| n.histories.as_mut())
        {
            states.every = every;
        }
        let found = mast(300.0, 0.0).time_history(&options)?;
        let history = found.time_history().ok_or("history")?;
        let states = history.histories.as_ref().ok_or("states")?;
        Ok::<_, Box<dyn std::error::Error>>(states.hinges[0].first_turn)
    };
    for every in [1, 7, 100] {
        let found = run(80.0, every)?.ok_or("it turns")?;
        assert!((390..=392).contains(&found), "{found}");
    }
    assert_eq!(run(40.0, 7)?, None);
    Ok(())
}

#[test]
fn a_damper_of_rotation_gives_its_moment() -> Checked {
    use engine_api::Dimension as D;
    // A spring of 2 MN·m/rad with c = 2·10⁵ N·m·s, alone or as c/k by its stiffness.
    let run = |units: UnitSystem, apart: bool, exponent: f64, nonlinear: bool| {
        let own = |value: f64, dimension| units.unit(dimension).from_si(value);
        let mut s = Structure::space().with_units(units);
        s.node(1, [0.0; 3])
            .node(2, [own(1.0, D::LENGTH), 0.0, 0.0])
            .fixed(1);
        s.support(2, &[Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Rz]);
        s.spring(5, &[1, 2], Dof::Ry, own(2e6, D::MOMENT));
        let inertia = own(5000.0, D::MASS) * own(1.0, D::LENGTH) * own(1.0, D::LENGTH);
        s.mass(2, [0.0, 0.0, 0.0, 0.0, inertia, 0.0]);
        s.node_load("P", 2, [0.0, 0.0, 0.0, 0.0, own(2.4e4, D::MOMENT), 0.0]);
        s.allow_experimental();
        let mut options = options(vec![]);
        (options.static_loads, options.nodes, options.members) = (vec![], vec![2], vec![]);
        options.forces = vec![TimeForce {
            case: "P".into(),
            points: vec![[0.0, 1.0], [2.0, 1.0]],
            factor: 1.0,
            delay: 0.0,
        }];
        options.steps = 60;
        let damper = Damper {
            id: "d".into(),
            node: 1,
            other_node: Some(2),
            direction: [0.0, 2.0, 0.0],
            coefficient: own(2e5, D::MOMENT),
            rotation: true,
        };
        let mut damping = LocalDamping::default();
        let mut powers = vec![];
        if !apart {
            damping.parts.push(PartDamping {
                members: vec![5],
                stiffness: 0.1,
                ..PartDamping::default()
            });
        } else if exponent == 1.0 {
            damping.dampers.push(damper);
        } else {
            powers.push(PowerDamper { damper, exponent });
        }
        options.direct = Some(DirectIntegration {
            damping,
            ..DirectIntegration::default()
        });
        options.nonlinear = nonlinear.then(|| NonlinearHistory {
            dampers: powers,
            ..NonlinearHistory::default()
        });
        s.time_history(&options)
    };
    let inside = run(UnitSystem::Si, false, 1.0, true)?;
    let inside = inside.time_history().ok_or("history")?;
    for units in [UnitSystem::Si, UnitSystem::KipInch] {
        for (exponent, nonlinear) in [(1.0, true), (1.0, false), (0.4, true)] {
            let found = run(units, true, exponent, nonlinear)?;
            let found = found.time_history().ok_or("history")?;
            assert!(found.dampers[0].rotation);
            let speeds = &found.nodes[0].velocities;
            for (i, (force, v)) in found.dampers[0].forces.iter().zip(speeds).enumerate() {
                let moment = units.unit(D::MOMENT).to_si(*force);
                if v[4].abs() > 1e-3 {
                    let expected = 2e5 * math::powf(v[4].abs(), exponent) * v[4].signum();
                    assert!(
                        (moment - expected).abs() < 1e-6 * 2e5,
                        "{moment} {expected}"
                    );
                }
                if exponent == 1.0 {
                    assert!((v[4] - inside.nodes[0].velocities[i][4]).abs() < 1e-9);
                }
            }
            assert!(speeds.iter().any(|v| v[4].abs() > 2e-3));
        }
    }
    Ok(())
}

#[test]
fn the_modes_can_be_those_of_the_structure_with_its_loads() -> Checked {
    // A weight P on a cantilever leaves it `P / (tan κH/κ − H)` of its lateral stiffness, with
    // `κ² = P/EI`; 3EI/H³ without P. Here P is a third of π²EI/4H².
    let (rigidity, weight) = (4e4, 3600.0);
    let k = math::sqrt(weight / rigidity);
    let loaded = weight / (math::tan(k * HEIGHT) / k - HEIGHT);
    let plain = 3.0 * rigidity / (HEIGHT * HEIGHT * HEIGHT);
    let period = |stiffness: f64| std::f64::consts::TAU * math::sqrt(MAST / stiffness);
    let run = |state, second_order: bool, time_step: f64| {
        let mut options = mast_options(vec![]);
        options.static_loads = vec![("G".into(), weight / 500.0)];
        options.forces = vec![TimeForce {
            case: "P".into(),
            points: vec![[0.0, 1.0], [0.1, 0.0]],
            factor: 1.0,
            delay: 0.0,
        }];
        (options.steps, options.time_step) = (601, time_step);
        (options.modes, options.damping) = (2, 0.05);
        if let Some(own) = &mut options.nonlinear {
            (own.second_order, own.damping_state) = (second_order, state);
        }
        mast(1e6, 0.0).time_history(&options)
    };
    // One cycle of the damped motion in 200 steps.
    let step = period(loaded) / math::sqrt(1.0 - 0.0025) / 200.0;
    let found = run(Some(DampingState::AfterStaticLoads), true, step)?;
    let history = found.time_history().ok_or("history")?;
    for (found, ratio) in history.periods.iter().zip(&history.damping_ratios) {
        assert!((found / period(loaded) - 1.0).abs() < 1e-5, "{found}");
        assert_eq!(*ratio, 0.05);
    }
    assert_eq!(history.periods.len(), 2);
    let decay = math::exp(-0.05 * std::f64::consts::TAU / math::sqrt(1.0 - 0.0025));
    let moved = |i: usize| history.nodes[0].displacements[i][0];
    let most = (200..400).fold(0.0_f64, |m, i| m.max(moved(i).abs()));
    for i in 200..400 {
        assert!((moved(i + 200) - decay * moved(i)).abs() < 1e-3 * most);
    }

    let rest = run(Some(DampingState::Rest), true, step)?;
    let history = rest.time_history().ok_or("history")?;
    assert!((history.periods[0] / period(plain) - 1.0).abs() < 1e-5);
    // What it is without asking, which does not give them.
    let silent = run(None, true, step)?;
    let other = silent.time_history().ok_or("history")?;
    assert!(other.periods.is_empty() && other.damping_ratios.is_empty());
    assert_eq!(history.nodes[0].displacements, other.nodes[0].displacements);
    // Nothing changes with the loads in first order.
    let same = run(Some(DampingState::AfterStaticLoads), false, step)?;
    let same = same.time_history().ok_or("history")?;
    assert!((same.periods[0] / period(plain) - 1.0).abs() < 1e-5);
    Ok(())
}
