use super::support::{case, chain, close, go, portal, Built};
use engine_analysis::dynamics::damping::{Dashpot, ModalDamping, Rayleigh, StructuralDamping};
use engine_analysis::dynamics::direct_history::{
    DirectHistory, DirectHistoryOptions, DirectHistoryResults, StepRule,
};
use engine_analysis::dynamics::excitation::{Excitation, ExcitationHistory, TimeFunction};
use engine_analysis::dynamics::history::InitialMotion;
use engine_analysis::dynamics::modal_history::{
    ModalHistory, ModalHistoryOptions, ModalHistoryResults,
};
use engine_analysis::dynamics::modes::ModeOptions;
use engine_analysis::time_history::{GroundMotion, TimeHistory, TimeHistoryOptions};
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::{Dof, MemberId, NodeId};

const TOP: NodeId = NodeId(2);

fn act<'a>(function: &'a TimeFunction, scale: f64, delay: f64) -> ExcitationHistory<'a> {
    ExcitationHistory {
        source: Excitation::Case(case("P")),
        function,
        scale,
        delay,
    }
}

fn modal(count: usize, damping: ModalDamping, time_step: f64, steps: usize) -> ModalHistoryOptions {
    let mass_kind = MassKind::Lumped;
    ModalHistoryOptions {
        modes: ModeOptions { count, mass_kind },
        damping,
        time_step,
        steps,
    }
}

fn direct(damping: StructuralDamping, time_step: f64, steps: usize) -> DirectHistoryOptions {
    DirectHistoryOptions {
        mass_kind: MassKind::Lumped,
        damping,
        rule: StepRule::AVERAGE_ACCELERATION,
        time_step,
        steps,
        substeps: 1,
        observed: vec![TOP],
    }
}

fn by_modes(
    built: &mut Built,
    loads: &[ExcitationHistory<'_>],
    initial: &InitialMotion,
    options: &ModalHistoryOptions,
) -> ModalHistoryResults {
    ModalHistory::run_with_check(&mut built.system, loads, initial, options, &mut go).unwrap()
}

fn by_steps(
    built: &mut Built,
    loads: &[ExcitationHistory<'_>],
    initial: &InitialMotion,
    options: &DirectHistoryOptions,
) -> DirectHistoryResults {
    DirectHistory::run_with_check(&mut built.system, loads, initial, options, &mut go).unwrap()
}

/// Displacement of a mass with a unit impulse, for any damping ratio.
fn impulse(m: f64, w: f64, z: f64, t: f64) -> f64 {
    let shape = if z < 1.0 {
        let d = w * math::sqrt(1.0 - z * z);
        math::sin(d * t) / d
    } else if z == 1.0 {
        t
    } else {
        let d = w * math::sqrt(z * z - 1.0);
        math::sinh(d * t) / d
    };
    math::exp(-z * w * t) * shape / m
}

#[test]
fn forces_follow_duhamel_with_points_out_of_the_steps() {
    // A jump at the start, another one inside, and an end before the analysis does.
    let points = vec![
        [0.0, 2.0],
        [0.13, -1.0],
        [0.13, 3.0],
        [0.4, 0.5],
        [0.71, 1.0],
    ];
    let function = TimeFunction::new(points.clone()).unwrap();
    let (m, k, scale, delay) = (2.0, 800.0, 7.0, 0.037);
    let w = math::sqrt(k / m);
    for z in [0.0, 0.05, 1.0, 1.7] {
        let mut built = chain(&[k], &[m], &[1.0]);
        let options = modal(1, ModalDamping::Uniform(z), 0.05, 25);
        // Two terms of one source add.
        let loads = [
            act(&function, 0.25 * scale, delay),
            act(&function, 0.75 * scale, delay),
        ];
        let results = by_modes(&mut built, &loads, &InitialMotion::default(), &options);
        let states = built.states(&results.cases());
        let u = built.view(|system, model| {
            let recovery = results.recover(system, model, &states, None, &mut go);
            recovery.unwrap().displacements(TOP).unwrap()
        });
        for (i, u) in u.iter().enumerate() {
            let t = i as f64 * 0.05;
            // Simpson in each straight segment.
            let mut expected = 0.0;
            for pair in points.windows(2) {
                let [a, b] = [pair[0][0] + delay, pair[1][0] + delay];
                let end = b.min(t);
                if end <= a {
                    continue;
                }
                let parts = 1000;
                let h = (end - a) / parts as f64;
                for p in 0..=parts {
                    let s = a + h * p as f64;
                    let force = pair[0][1] + (pair[1][1] - pair[0][1]) * (s - a) / (b - a);
                    let weight = match p {
                        0 => 1.0,
                        p if p == parts => 1.0,
                        p if p % 2 == 1 => 4.0,
                        _ => 2.0,
                    };
                    expected += weight * h / 3.0 * scale * force * impulse(m, w, z, t - s);
                }
            }
            close(u[0], expected, 1e-10 * scale / k);
        }
    }
}

#[test]
fn a_released_mass_loses_the_logarithmic_decrement() {
    let (m, k, z) = (3.0, 1200.0, 0.03);
    let w = math::sqrt(k / m);
    let damped = w * math::sqrt(1.0 - z * z);
    let cycle = std::f64::consts::TAU / damped;
    let mut built = chain(&[k], &[m], &[60.0]);
    let initial = InitialMotion {
        released: vec![(case("P"), 1.0)],
        ..Default::default()
    };
    let options = modal(1, ModalDamping::Uniform(z), cycle, 12);
    let results = by_modes(&mut built, &[], &initial, &options);
    close(results.initial_energy[0].unwrap(), 1.0, 1e-12);
    assert_eq!(results.initial_energy[1], None);
    let u = built.view(|system, model| {
        let recovery = results.recover(system, model, &[], None, &mut go).unwrap();
        recovery.displacements(TOP).unwrap()
    });
    let decrement = std::f64::consts::TAU * z / math::sqrt(1.0 - z * z);
    close(u[0][0], 0.05, 1e-15);
    for pair in u.windows(2) {
        close(math::ln(pair[0][0] / pair[1][0]), decrement, 1e-10);
    }
}

#[test]
fn a_ground_motion_is_the_one_of_the_seismic_analysis() {
    let record = [0.4, 1.0, -2.0, 0.5, 3.0, -1.0, 0.0, 0.0, 0.7];
    let ground = TimeFunction::uniform(0.05, &record).unwrap();
    let mut built = chain(&[900.0, 700.0, 800.0], &[2.0, 3.0, 1.0], &[0.0; 3]);
    let options = modal(2, ModalDamping::Uniform(0.04), 0.05, record.len());
    let load = ExcitationHistory {
        source: Excitation::Ground([2.0, 0.0, 0.0]),
        function: &ground,
        scale: 1.0,
        delay: 0.0,
    };
    let results = by_modes(&mut built, &[load], &InitialMotion::default(), &options);
    let motion = GroundMotion {
        direction: [1.0, 0.0, 0.0],
        accelerations: &record,
    };
    let known = TimeHistoryOptions {
        mode_count: 2,
        mass_kind: MassKind::Lumped,
        damping: 0.04,
        time_step: 0.05,
    };
    let known = TimeHistory::run_with_check(&mut built.system, &[motion], &known, &mut go).unwrap();
    let node = NodeId(4);
    let a = results.accelerations(&built.system, node).unwrap();
    let b = known.accelerations(&built.system, node).unwrap();
    built.view(|system, model| {
        let one = results.recover(system, model, &[], None, &mut go).unwrap();
        let (members, cuts) = (model.members, model.cuts);
        let two = known
            .recover(system, members, &[], cuts, None, &mut go)
            .unwrap();
        let (u, v) = (
            one.displacements(node).unwrap(),
            two.displacements(node).unwrap(),
        );
        for i in 0..record.len() {
            close(a[i][0], b[i][0], 1e-12);
            close(u[i][0], v[i][0], 1e-14);
        }
        let (one, two) = (
            one.extremes(&mut go).unwrap(),
            two.extremes(&mut go).unwrap(),
        );
        for (one, two) in one.iter().zip(&two) {
            let force =
                |c: &engine_analysis::results::CaseResults| c.members[0].end_forces_local[0];
            close(force(one), force(two), 1e-10);
        }
    });
}

#[test]
fn a_slow_load_on_a_member_is_static_with_one_mode() {
    let mut built = portal();
    let ramp = TimeFunction::new(vec![[0.0, 0.0], [500.0, 1.0]]).unwrap();
    let load = ExcitationHistory {
        source: Excitation::Case(case("Q")),
        ..act(&ramp, 1.0, 0.0)
    };
    let options = modal(1, ModalDamping::Uniform(0.02), 100.0, 6);
    let results = by_modes(&mut built, &[load], &InitialMotion::default(), &options);
    let states = built.states(&results.cases());
    built.view(|system, model| {
        let recovery = results
            .recover(system, model, &states, None, &mut go)
            .unwrap();
        // Fixed-end forces and the jump at the point load included.
        let last = recovery.at("last", 5).unwrap();
        let first = recovery.at("first", 1).unwrap();
        for (whole, part) in last.members.iter().zip(&first.members) {
            assert_eq!(whole.stations.len(), part.stations.len());
            for (whole, part) in whole.stations.iter().zip(&part.stations) {
                for (whole, part) in whole.forces_local.iter().zip(&part.forces_local) {
                    close(0.2 * whole, *part, 0.5);
                }
            }
        }
        let shear = |x: f64| recovery.section_forces(MemberId(4), x).unwrap()[5][1];
        close((shear(0.3) - shear(0.3 + 1e-3)).abs(), 4000.0, 1e-6);
        close(
            recovery.base_shear().unwrap()[5][1],
            -9000.0 * math::hypot(2.5, 0.4),
            1e-2,
        );
    });
}

#[test]
fn both_methods_agree_and_the_steps_converge_with_the_second_order() {
    let pulse = TimeFunction::new(vec![[0.0, 0.0], [0.05, 1.0], [0.15, -0.6], [0.2, 0.0]]);
    let pulse = pulse.unwrap();
    let rayleigh = Rayleigh::through([4.0, 30.0], [0.03, 0.05]).unwrap();
    close(rayleigh.ratio(std::f64::consts::TAU * 4.0), 0.03, 1e-15);
    let damping = StructuralDamping {
        rayleigh,
        ..Default::default()
    };
    let loads = |function| {
        [
            ExcitationHistory {
                source: Excitation::Case(case("Q")),
                ..act(function, 1.0, 0.0)
            },
            ExcitationHistory {
                source: Excitation::Case(case("H")),
                ..act(function, 2e4, 0.05)
            },
        ]
    };
    let mut built = portal();
    let free = built.system.constraints().free_dofs().len();
    // Consistent: with components without mass, C = βK delays also their static part.
    let mass_kind = MassKind::Consistent;
    let mut options = modal(free, ModalDamping::Rayleigh(rayleigh), 0.05, 9);
    options.modes.mass_kind = mass_kind;
    let rest = InitialMotion::default();
    let exact = by_modes(&mut built, &loads(&pulse), &rest, &options);
    let states = built.states(&exact.cases());
    let mut errors = Vec::new();
    for rule in [
        StepRule::AVERAGE_ACCELERATION,
        StepRule::HhtAlpha { alpha: -0.1 },
    ] {
        for substeps in [100, 200, 400] {
            let options = DirectHistoryOptions {
                mass_kind,
                rule,
                substeps,
                ..direct(damping.clone(), 0.05, 9)
            };
            let steps = by_steps(&mut built, &loads(&pulse), &rest, &options);
            assert_eq!(steps.cases(), exact.cases());
            let error = built.view(|system, model| {
                let a = exact
                    .recover(system, model, &states, None, &mut go)
                    .unwrap();
                let b = steps
                    .recover(system, model, &states, None, &mut go)
                    .unwrap();
                let mut error: f64 = 0.0;
                for bar in 1..=4 {
                    for x in [0.0, 0.3, 1.0] {
                        let a = a.section_forces(MemberId(bar), x).unwrap();
                        let b = b.section_forces(MemberId(bar), x).unwrap();
                        for (a, b) in a.iter().zip(&b) {
                            error = error.max((a[5] - b[5]).abs());
                        }
                    }
                }
                error
            });
            errors.push(error);
        }
    }
    for set in errors.chunks(3) {
        assert!(set[2] < 30.0, "{errors:?}");
        for pair in set.windows(2) {
            let order = math::log2(pair[0] / pair[1]);
            assert!((1.9..2.1).contains(&order), "{errors:?}");
        }
    }
}

#[test]
fn the_average_acceleration_keeps_the_energy() {
    let force = TimeFunction::new(vec![[0.0, 1.0], [0.3, -2.0], [0.7, 0.0]]).unwrap();
    let mut built = portal();
    let damping = StructuralDamping {
        dashpots: vec![Dashpot {
            node: NodeId(1),
            other: Some(NodeId(4)),
            direction: [5.0, 3.0, 0.0],
            coefficient: 8e4,
            rotation: false,
        }],
        ..Default::default()
    };
    let load = ExcitationHistory {
        source: Excitation::Case(case("H")),
        ..act(&force, 5e4, 0.0)
    };
    let initial = InitialMotion {
        velocities: vec![(NodeId(3), Dof::Uy, 0.4)],
        ..Default::default()
    };
    let mut options = direct(damping, 0.013, 90);
    let results = by_steps(&mut built, std::slice::from_ref(&load), &initial, &options);
    let start = results.energy[0];
    // Half of the mass times 0.4²: the lumped mass at node 3 is 3000 and both half beams.
    let mass = 3000.0 + 6000.0 * 0.12 * math::hypot(2.5, 0.4);
    close(start.kinetic, 0.08 * mass, 1e-9 * mass);
    let mut greatest: f64 = 0.0;
    for e in &results.energy {
        let balance = e.kinetic + e.strain + e.damped - e.input;
        close(balance, start.kinetic + start.strain, 1e-9 * start.kinetic);
        greatest = greatest.max(e.kinetic + e.strain);
    }
    let end = results.energy[89];
    assert!(end.damped > 0.1 * greatest, "{end:?}");
    // HHT only removes energy.
    options.rule = StepRule::HhtAlpha { alpha: -0.2 };
    let results = by_steps(&mut built, &[load], &initial, &options);
    let lost = results
        .energy
        .iter()
        .map(|e| start.kinetic + start.strain + e.input - e.damped - e.kinetic - e.strain);
    let lost: Vec<_> = lost.collect();
    assert!(lost[89] > 1e-3 * greatest && lost.iter().all(|l| *l > -1e-3 * greatest));
}

#[test]
fn a_damper_to_the_ground_is_a_damping_ratio() {
    let (m, k, z, v0) = (2.0, 800.0, 0.2, 0.3);
    let w = math::sqrt(k / m);
    let c = 2.0 * z * m * w;
    let mut built = chain(&[k], &[m], &[1.0]);
    let damping = StructuralDamping {
        dashpots: vec![Dashpot {
            node: TOP,
            other: None,
            direction: [-2.0, 0.0, 0.0],
            coefficient: c,
            rotation: false,
        }],
        ..Default::default()
    };
    let initial = InitialMotion {
        velocities: vec![(TOP, Dof::Ux, v0)],
        ..Default::default()
    };
    let options = DirectHistoryOptions {
        substeps: 200,
        ..direct(damping, 0.05, 11)
    };
    let results = by_steps(&mut built, &[], &initial, &options);
    let velocity = results.velocities(&built.system, TOP).unwrap();
    let acceleration = results.accelerations(&built.system, TOP).unwrap();
    assert!(results.velocities(&built.system, NodeId(1)).is_err());
    let u = built.view(|system, model| {
        let recovery = results.recover(system, model, &[], None, &mut go).unwrap();
        recovery.displacements(TOP).unwrap()
    });
    for (i, u) in u.iter().enumerate() {
        let t = i as f64 * 0.05;
        close(u[0], v0 * m * impulse(m, w, z, t), 1e-6);
        // The damper goes towards −X: it is in tension when the mass moves to +X.
        close(results.damper_forces[0][i], c * velocity[i][0], 1e-12);
        let forces = k * u[0] + results.damper_forces[0][i];
        close(m * acceleration[i][0], -forces, 1e-9);
    }
}

#[test]
fn masses_without_inertia_follow_the_others() {
    // The middle mass is zero: two springs in series.
    let mut built = chain(&[900.0, 450.0], &[0.0, 3.0], &[5.0, 2.0]);
    let force = TimeFunction::new(vec![[0.0, 1.0], [10.0, 1.0]]).unwrap();
    let options = DirectHistoryOptions {
        observed: vec![NodeId(3)],
        ..direct(StructuralDamping::default(), 0.01, 60)
    };
    let rest = InitialMotion::default();
    let results = by_steps(&mut built, &[act(&force, 1.0, 0.0)], &rest, &options);
    let states = built.states(&results.cases());
    let (u1, u2) = built.view(|system, model| {
        let recovery = results
            .recover(system, model, &states, None, &mut go)
            .unwrap();
        let read = |n| recovery.displacements(NodeId(n)).unwrap();
        (read(2), read(3))
    });
    for (a, b) in u1.iter().zip(&u2) {
        close(900.0 * a[0] + 450.0 * (a[0] - b[0]), 5.0, 1e-11);
    }
    for e in &results.energy {
        let start = results.energy[0].strain;
        close(e.kinetic + e.strain - e.input, start, 1e-13);
    }
}

#[test]
fn invalid_histories_are_rejected() {
    let bad = |points: Vec<[f64; 2]>| TimeFunction::new(points).unwrap_err().code;
    assert_eq!(bad(vec![[0.0, 1.0]]), "ENG-E-0010");
    assert_eq!(bad(vec![[0.0, 1.0], [0.0, 2.0]]), "ENG-E-0010");
    assert_eq!(bad(vec![[0.0, 1.0], [1.0, 2.0], [0.5, 2.0]]), "ENG-E-0010");
    assert_eq!(bad(vec![[0.0, 1.0], [1.0, f64::NAN]]), "ENG-E-0008");
    let mut built = chain(&[800.0], &[2.0], &[1.0]);
    let force = TimeFunction::new(vec![[0.0, 1.0], [1.0, 1.0]]).unwrap();
    let rest = InitialMotion::default();
    let mut fails = |options: &ModalHistoryOptions, initial: &InitialMotion| {
        let loads = [act(&force, 1.0, 0.0)];
        let result =
            ModalHistory::run_with_check(&mut built.system, &loads, initial, options, &mut go);
        assert_eq!(result.unwrap_err().code, "ENG-E-0010");
    };
    fails(&modal(1, ModalDamping::Uniform(-0.1), 0.1, 5), &rest);
    fails(
        &modal(1, ModalDamping::PerMode(vec![0.1; 2]), 0.1, 5),
        &rest,
    );
    fails(&modal(1, ModalDamping::Uniform(0.1), 0.1, 1), &rest);
    fails(&modal(0, ModalDamping::Uniform(0.1), 0.1, 5), &rest);
    let support = InitialMotion {
        displacements: vec![(NodeId(1), Dof::Ux, 0.1)],
        ..Default::default()
    };
    fails(&modal(1, ModalDamping::Uniform(0.1), 0.1, 5), &support);
    assert!(Rayleigh::through([1.0, 10.0], [0.01, 0.5]).is_err());
    for rule in [
        StepRule::Newmark {
            beta: 1.0 / 6.0,
            gamma: 0.5,
        },
        StepRule::HhtAlpha { alpha: 0.1 },
        StepRule::HhtAlpha { alpha: -0.4 },
    ] {
        let options = DirectHistoryOptions {
            rule,
            ..direct(StructuralDamping::default(), 0.1, 5)
        };
        let loads = [act(&force, 1.0, 0.0)];
        let result =
            DirectHistory::run_with_check(&mut built.system, &loads, &rest, &options, &mut go);
        assert_eq!(result.unwrap_err().code, "ENG-E-0010");
    }
}
