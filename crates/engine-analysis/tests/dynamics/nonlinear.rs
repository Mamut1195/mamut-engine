use super::support::{case, chain, close, go, System};
use engine_analysis::dynamics::damping::{DampingBlock, Dashpot, Rayleigh, StructuralDamping};
use engine_analysis::dynamics::direct_history::{DirectHistory, DirectHistoryOptions, StepRule};
use engine_analysis::dynamics::energy_groups::EnergyGroup;
use engine_analysis::dynamics::excitation::{Excitation, ExcitationHistory, TimeFunction};
use engine_analysis::dynamics::history::InitialMotion;
use engine_analysis::dynamics::nonlinear_history::{
    DampedMode, NonlinearHistory, NonlinearHistoryOptions, NonlinearHistoryResults, PowerDashpot,
};
use engine_analysis::newton::{NewtonElement, NewtonSystem};
use engine_contracts::{ElementCtx, ElementParams, MassKind};
use engine_core::math;
use engine_core::{Dim, Dof, EngineError, NodeId};
use engine_elements_spring::{NonlinearSpring, SpringAxes, SpringConnection};
use engine_laws::uniaxial::SteelBilinearKinematic;
use engine_linalg::{DMat, ReferenceBackend};
use std::sync::Arc;

/// Adds springs `[first node, stiffness, yield force, hardening]` along X to the next node.
fn with_springs(system: System, springs: &[(u32, [f64; 3])]) -> NewtonSystem<ReferenceBackend> {
    let params = ElementParams::default();
    let map = system.dof_map();
    let elements = springs.iter().map(|(first, [k, fy, b])| {
        let law = SteelBilinearKinematic::new(*k, *fy, *b).unwrap();
        let between = SpringConnection::BetweenNodes;
        let spring = NonlinearSpring::new(
            Dim::D2,
            between,
            Arc::new(law),
            &[Dof::Ux],
            SpringAxes::Global,
        );
        let nodes = [NodeId(*first), NodeId(first + 1)];
        let coords = nodes.map(|n| map.coordinates(n).unwrap());
        let ctx = ElementCtx {
            dim: Dim::D2,
            coords: &coords,
            params: &params,
        };
        let location = nodes.map(|n| map.global_index(n, Dof::Ux).unwrap());
        NewtonElement::new(Box::new(spring.unwrap()), location.to_vec(), &ctx).unwrap()
    });
    let elements = elements.collect();
    NewtonSystem::new(system, elements).unwrap()
}

fn options(damping: StructuralDamping, time_step: f64, steps: usize) -> NonlinearHistoryOptions {
    NonlinearHistoryOptions {
        mass_kind: MassKind::Lumped,
        gravity: vec![],
        damping,
        modes: vec![],
        dashpots: vec![],
        rule: StepRule::AVERAGE_ACCELERATION,
        time_step,
        steps,
        substeps: 1,
        tolerance: 1e-11,
        max_iterations: 30,
        ritz_vectors: None,
        ritz_tolerance: None,
        energy_groups: None,
        observed: vec![NodeId(2)],
    }
}

fn ground(function: &TimeFunction, scale: f64) -> [ExcitationHistory<'_>; 1] {
    [ExcitationHistory {
        source: Excitation::Ground([1.0, 0.0, 0.0]),
        function,
        scale,
        delay: 0.0,
    }]
}

fn run(
    system: &mut NewtonSystem<ReferenceBackend>,
    loads: &[ExcitationHistory<'_>],
    options: &NonlinearHistoryOptions,
) -> NonlinearHistoryResults {
    let mut seen = 0;
    let found = NonlinearHistory::run_with_check(
        system,
        loads,
        options,
        &mut |_, _| {
            seen += 1;
            Ok(None)
        },
        &mut go,
    );
    let found = found.unwrap();
    assert_eq!(seen, found.energy.len());
    found
}

fn along(found: &NonlinearHistoryResults, what: usize) -> Vec<f64> {
    found.motion[0].1[what].iter().map(|m| m[0]).collect()
}

fn damper(coefficient: f64) -> Dashpot {
    Dashpot {
        node: NodeId(2),
        other: Some(NodeId(3)),
        direction: [2.0, 0.0, 0.0],
        coefficient,
        rotation: false,
    }
}

fn base_motion() -> TimeFunction {
    let value = |i: i32| {
        let t = f64::from(i) * 0.02;
        1.3 * math::sin(11.0 * t) + 0.7 * math::sin(4.0 * t + 0.5)
    };
    TimeFunction::uniform(0.02, &(0..200).map(value).collect::<Vec<_>>()).unwrap()
}

#[test]
fn an_elastic_structure_moves_as_in_the_linear_integration() {
    let masses = [900.0, 1400.0, 600.0];
    let force = [300.0, 0.0, -500.0];
    let damping = StructuralDamping {
        rayleigh: Rayleigh {
            mass: 0.3,
            stiffness: 2e-3,
        },
        dashpots: vec![damper(4000.0)],
        blocks: vec![],
    };
    let motion = base_motion();
    for rule in [
        StepRule::HhtAlpha { alpha: -0.1 },
        StepRule::Newmark {
            beta: 0.3025,
            gamma: 0.6,
        },
    ] {
        let mut linear = chain(&[9e5, 7e5, 4e5], &masses, &force);
        let direct = DirectHistoryOptions {
            mass_kind: MassKind::Lumped,
            damping: damping.clone(),
            rule,
            time_step: 0.02,
            steps: 200,
            substeps: 2,
            observed: vec![NodeId(2)],
        };
        let loads = ground(&motion, 1.0);
        let start = InitialMotion::default();
        let expected =
            DirectHistory::run_with_check(&mut linear.system, &loads, &start, &direct, &mut go);
        let expected = expected.unwrap();

        // Half of the second spring and most of the third one are variable, without yielding.
        let part = chain(&[9e5, 3.5e5, 1e5], &masses, &force).system;
        let mut system = with_springs(part, &[(2, [3.5e5, 1e9, 0.1]), (3, [3e5, 1e9, 0.0])]);
        let mut own = options(damping.clone(), 0.02, 200);
        own.rule = rule;
        own.substeps = 2;
        // What was there before does not change the vibration.
        own.gravity = vec![(case("P"), 0.8)];
        let found = run(&mut system, &loads, &own);
        assert_eq!((found.factorizations, found.halved), (1, 0));
        let scale = |values: &[f64]| values.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
        let accelerations = expected.accelerations(&linear.system, NodeId(2)).unwrap();
        let expected_a: Vec<_> = accelerations.iter().map(|a| a[0]).collect();
        let expected_f = &expected.damper_forces[0];
        for (a, b) in [
            (&along(&found, 2), &expected_a),
            (&found.damper_forces[0], expected_f),
        ] {
            let size = scale(b);
            for (a, b) in a.iter().zip(b) {
                close(*a, *b, 1e-8 * size);
            }
        }
        for (a, b) in found.energy.iter().zip(&expected.energy) {
            close(a.kinetic, b.kinetic, 1e-7);
            close(a.damped, b.damped, 1e-7);
        }
    }
}

/// Bilinear oscillator by fourth-order Runge-Kutta, with a step that ends where it yields or
/// goes back.
fn bilinear(m: f64, c: f64, k: f64, fy: f64, b: f64, load: f64, end: f64) -> [f64; 2] {
    let (mut t, mut u, mut v, mut center) = (0.0, 0.0_f64, 0.0_f64, 0.0_f64);
    // Within `center ± fy/k` it is elastic; beyond, the center follows.
    let force = |u: f64, center: f64| b * k * u + (1.0 - b) * k * (u - center);
    let limit = fy / k;
    let h = 1e-5;
    while t < end - h / 2.0 {
        let plastic = (u - center).abs() >= limit - 1e-15 && (u - center) * v > 0.0;
        let pull = |u: f64| {
            if plastic {
                b * k * u + (1.0 - b) * k * limit * v.signum()
            } else {
                force(u, center)
            }
        };
        let rate = |u: f64, v: f64| [v, (load - c * v - pull(u)) / m];
        let k1 = rate(u, v);
        let k2 = rate(u + h / 2.0 * k1[0], v + h / 2.0 * k1[1]);
        let k3 = rate(u + h / 2.0 * k2[0], v + h / 2.0 * k2[1]);
        let k4 = rate(u + h * k3[0], v + h * k3[1]);
        u += h / 6.0 * (k1[0] + 2.0 * k2[0] + 2.0 * k3[0] + k4[0]);
        v += h / 6.0 * (k1[1] + 2.0 * k2[1] + 2.0 * k3[1] + k4[1]);
        t += h;
        center = center.clamp(u - limit, u + limit);
    }
    [u, v]
}

#[test]
fn a_bilinear_oscillator_converges_with_the_square_of_the_step() {
    let (m, c, k, fy, b) = (2000.0, 1500.0, 8e5, 9000.0, 0.07);
    for load in [7500.0, -7500.0] {
        let expected = bilinear(m, c, k, fy, b, load, 1.2);
        let error = |step: f64| {
            let count = (1.2 / step).round() as usize + 1;
            let system = chain(&[1e-3], &[m], &[load]).system;
            let mut system = with_springs(system, &[(1, [k, fy, b])]);
            let sudden = TimeFunction::new(vec![[0.0, 1.0], [9.0, 1.0]]).unwrap();
            let loads = [ExcitationHistory {
                source: Excitation::Case(case("P")),
                function: &sudden,
                scale: 1.0,
                delay: 0.0,
            }];
            let damping = StructuralDamping {
                rayleigh: Rayleigh {
                    mass: c / m,
                    stiffness: 0.0,
                },
                ..StructuralDamping::default()
            };
            let found = run(&mut system, &loads, &options(damping, step, count));
            // The average acceleration keeps the energy, also with the work of yielding.
            for e in &found.energy {
                close(
                    e.kinetic + e.strain + e.damped,
                    e.input,
                    1e-7 * e.input.abs(),
                );
            }
            let [u, v] = [0, 1].map(|what| *along(&found, what).last().unwrap());
            assert!(u.abs() > 1.5 * fy / k, "{u}");
            (u - expected[0]).abs() + (v - expected[1]).abs() / math::sqrt(k / m)
        };
        let [coarse, fine] = [error(4e-3), error(1e-3)];
        // Of 32 mm.
        assert!(fine < 3e-6, "{fine}");
        assert!(coarse / fine > 11.0, "{coarse} {fine}");
    }
}

#[test]
fn modal_damping_and_power_dampers_take_the_energy_that_they_should() {
    // One mode with its ratio is the oscillator with mass damping.
    let (m, k, z) = (500.0, 6e5, 0.04);
    let w = math::sqrt(k / m);
    let motion = base_motion();
    let answer = |by_mode: bool| {
        let system = chain(&[1e-3], &[m], &[1.0]).system;
        let mut system = with_springs(system, &[(1, [k, 900.0, 0.02])]);
        let mut damping = StructuralDamping::default();
        if !by_mode {
            damping.rayleigh.mass = 2.0 * z * w;
        }
        let mut own = options(damping, 0.02, 200);
        if by_mode {
            own.modes.push(DampedMode {
                shape: vec![1.0 / math::sqrt(m)],
                angular_frequency: w,
                ratio: z,
            });
        }
        let found = run(&mut system, &ground(&motion, 5.0), &own);
        assert!(found.factorizations > 1);
        along(&found, 0)
    };
    for (a, b) in answer(true).into_iter().zip(answer(false)) {
        close(a, b, 1e-10);
    }

    // A long constant push against a damper alone ends at the speed (F/C)^(1/exponent).
    for (exponent, sense) in [(0.35, 1.0), (1.0, -1.0), (1.8, -1.0)] {
        let mut system = with_springs(chain(&[1e-6], &[40.0], &[sense * 900.0]).system, &[]);
        let sudden = TimeFunction::new(vec![[0.0, 1.0], [9.0, 1.0]]).unwrap();
        let loads = [ExcitationHistory {
            source: Excitation::Case(case("P")),
            function: &sudden,
            scale: 1.0,
            delay: 0.0,
        }];
        let mut own = options(StructuralDamping::default(), 0.01, 400);
        own.rule = StepRule::HhtAlpha { alpha: -0.1 };
        own.dashpots.push(PowerDashpot {
            dashpot: Dashpot {
                node: NodeId(2),
                other: None,
                direction: [1.0, 0.0, 0.0],
                coefficient: 1500.0,
                rotation: false,
            },
            exponent,
        });
        let found = run(&mut system, &loads, &own);
        let speed = math::powf(900.0 / 1500.0, 1.0 / exponent);
        let end = *along(&found, 1).last().unwrap();
        close(end, sense * speed, 1e-6);
        // The first end pulls back: it is in compression when it moves along its direction.
        close(
            *found.damper_forces[0].last().unwrap(),
            -sense * 900.0,
            1e-3,
        );
    }
}

/// Seven nodes, one of them without mass, on a spring that yields, with a power damper,
/// Rayleigh damping, and that of a shape. The ground and a sudden load move it.
fn tall(ritz_vectors: Option<usize>) -> Result<NonlinearHistoryResults, EngineError> {
    let masses = [900.0, 1400.0, 0.0, 600.0, 800.0, 700.0];
    let force = [300.0, 0.0, -500.0, 0.0, 200.0, 100.0];
    let springs = [1e4, 9e5, 7e5, 8e5, 6e5, 5e5];
    let mut system = with_springs(
        chain(&springs, &masses, &force).system,
        &[(1, [6e5, 2500.0, 0.03])],
    );
    let damping = StructuralDamping {
        rayleigh: Rayleigh {
            mass: 0.2,
            stiffness: 1e-3,
        },
        dashpots: vec![damper(2000.0)],
        blocks: vec![],
    };
    let mut own = options(damping, 0.02, 200);
    own.rule = StepRule::HhtAlpha { alpha: -0.05 };
    own.gravity = vec![(case("P"), 0.8)];
    own.ritz_vectors = ritz_vectors;
    own.dashpots.push(PowerDashpot {
        dashpot: damper(900.0),
        exponent: 0.5,
    });
    own.modes.push(DampedMode {
        shape: vec![0.01; 6],
        angular_frequency: 9.0,
        ratio: 0.02,
    });
    let motion = base_motion();
    let sudden = TimeFunction::new(vec![[0.0, 1.0], [0.5, 0.0]]).unwrap();
    let mut loads = ground(&motion, 1.5).to_vec();
    loads.push(ExcitationHistory {
        source: Excitation::Case(case("P")),
        function: &sudden,
        scale: 0.6,
        delay: 0.0,
    });
    NonlinearHistory::run_with_check(&mut system, &loads, &own, &mut |_, _| Ok(None), &mut go)
}

#[test]
fn with_every_ritz_vector_it_is_the_direct_integration() {
    let expected = tall(None).unwrap();
    assert!(expected.factorizations > 10);
    let size = |values: &[f64]| values.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
    let differs = |found: &NonlinearHistoryResults| {
        let error = |a: &[f64], b: &[f64]| {
            let left: Vec<_> = a.iter().zip(b).map(|(a, b)| a - b).collect();
            size(&left) / size(b)
        };
        let base = |r: &NonlinearHistoryResults| r.base_force.iter().map(|f| f[0]).collect();
        let [a, b]: [Vec<f64>; 2] = [base(found), base(&expected)];
        let mut worst = error(&a, &b);
        for what in 0..3 {
            worst = worst.max(error(&along(found, what), &along(&expected, what)));
        }
        for (a, b) in found.damper_forces.iter().zip(&expected.damper_forces) {
            worst = worst.max(error(a, b));
        }
        worst
    };
    // More than there are.
    let all = tall(Some(100)).unwrap();
    assert!(differs(&all) < 1e-7, "{}", differs(&all));
    for (a, b) in all.energy.iter().zip(&expected.energy) {
        close(a.strain, b.strain, 1e-6);
    }
    // With one less, the stiffest shape is missing: the forces see it more than the motion.
    let most = along(&tall(Some(5)).unwrap(), 0);
    let exact = along(&expected, 0);
    for (a, b) in most.iter().zip(&exact) {
        close(*a, *b, 0.01 * size(&exact));
    }
    // Two loads, two dampers between the same nodes, and a spring.
    let few = tall(Some(3)).unwrap_err();
    assert_eq!(few.code, "ENG-E-0010");
    assert!(few.message.contains("need 4"), "{}", few.message);
}

#[test]
fn it_says_where_it_stops() {
    let motion = base_motion();
    let system = chain(&[1e-3], &[500.0], &[1.0]).system;
    let mut system = with_springs(system, &[(1, [6e5, 900.0, 0.02])]);
    let mut own = options(StructuralDamping::default(), 0.02, 200);
    // The curve of this damper needs a second correction, however short the step.
    own.max_iterations = 1;
    own.dashpots.push(PowerDashpot {
        dashpot: Dashpot {
            other: None,
            ..damper(800.0)
        },
        exponent: 0.5,
    });
    let found = run(&mut system, &ground(&motion, 5.0), &own);
    assert_eq!(found.stopped.unwrap().code, "ENG-E-0007");
    assert!(found.energy.len() < 200);
    own.max_iterations = 0;
    let wrong = NonlinearHistory::run_with_check(
        &mut system,
        &ground(&motion, 5.0),
        &own,
        &mut |_, _| Ok(None),
        &mut go,
    );
    assert_eq!(wrong.unwrap_err().code, "ENG-E-0010");
}

/// Matrix `k` of a spring along X from `first` to the next node.
fn block(system: &NewtonSystem<ReferenceBackend>, first: u32, k: f64) -> DampingBlock {
    let map = system.linear_system().dof_map();
    let at = |n: u32| map.global_index(NodeId(n), Dof::Ux).unwrap();
    DampingBlock {
        location: vec![at(first), at(first + 1)],
        matrix: DMat::new(2, 2, vec![k, -k, -k, k]).unwrap(),
    }
}

/// Every difference between the instants, by the mean of a force.
fn trapezoids(moved: &[f64], force: &[f64]) -> Vec<f64> {
    let mut sum = 0.0;
    let steps = moved.windows(2).zip(force.windows(2));
    let steps = steps.map(|(u, f)| {
        sum += (u[1] - u[0]) * (f[0] + f[1]) / 2.0;
        sum
    });
    std::iter::once(0.0).chain(steps).collect()
}

#[test]
fn a_spring_that_yields_spends_what_its_two_branches_say() {
    // It is pushed from 0 to 20 mm and never comes back: 50 kN (20 − 5/2) mm = 875 J.
    let (k, fy) = (1e7, 5e4);
    let run = |step: f64| {
        let mut system = with_springs(
            chain(&[1e-3], &[1000.0], &[6e4]).system,
            &[(1, [k, fy, 0.0])],
        );
        let mut own = options(
            StructuralDamping::default(),
            step,
            (0.04 / step).round() as usize,
        );
        own.energy_groups = Some(vec![EnergyGroup {
            elements: vec![0],
            ..EnergyGroup::default()
        }]);
        let sudden = TimeFunction::new(vec![[0.0, 1.0], [9.0, 1.0]]).unwrap();
        let loads = [ExcitationHistory {
            source: Excitation::Case(case("P")),
            function: &sudden,
            scale: 1.0,
            delay: 0.0,
        }];
        let found = run(&mut system, &loads, &own);
        let u = along(&found, 0);
        let force: Vec<_> = u.iter().map(|u| (k * u).min(fy)).collect();
        let work = &found.energy_groups[0].work;
        for (a, b) in work.iter().zip(trapezoids(&u, &force)) {
            close(*a, b, 1e-6);
        }
        let end = u.iter().position(|u| *u >= 0.02).unwrap();
        (work[end] - fy * (u[end] - 0.0025)).abs()
    };
    let [coarse, fine] = [run(2e-3), run(1e-4)];
    assert!(fine < 0.05 && coarse > 10.0 * fine, "{coarse} {fine}");
}

#[test]
fn groups_share_the_work_and_the_damping() {
    let (masses, force) = ([900.0, 1400.0, 600.0], [300.0, 0.0, -500.0]);
    let motion = base_motion();
    for (ritz, substeps, most) in [
        (None, 1, 30),
        (None, 3, 30),
        (Some(3), 2, 30),
        // Too few for the steps that yield, which are halved.
        (None, 1, 3),
    ] {
        let springs = [1e4, 7e5, 4e5];
        let mut system = with_springs(
            chain(&springs, &masses, &force).system,
            &[(1, [9e5, 1500.0, 0.03])],
        );
        let linear = [(1, 1e4), (2, 7e5), (3, 4e5)].map(|(n, k)| block(&system, n, k));
        let [first, second, third] = linear;
        let viscous = [(2, 900.0), (3, 400.0)].map(|(n, c)| block(&system, n, c));
        let damping = StructuralDamping {
            dashpots: vec![damper(2000.0)],
            blocks: viscous.to_vec(),
            ..StructuralDamping::default()
        };
        let mut own = options(damping, 0.02, 200);
        (own.ritz_vectors, own.substeps, own.max_iterations) = (ritz, substeps, most);
        own.gravity = vec![(case("P"), 0.8)];
        own.dashpots.push(PowerDashpot {
            dashpot: damper(900.0),
            exponent: 0.5,
        });
        let [lower, upper] = viscous;
        own.energy_groups = Some(vec![
            EnergyGroup {
                elements: vec![0],
                stiffness: vec![first],
                damping: vec![],
                dampers: vec![1],
            },
            EnergyGroup {
                elements: vec![],
                stiffness: vec![second.clone(), third],
                damping: vec![lower],
                dampers: vec![0],
            },
            EnergyGroup {
                damping: vec![upper],
                ..EnergyGroup::default()
            },
            // Again one of them, alone.
            EnergyGroup {
                stiffness: vec![second],
                ..EnergyGroup::default()
            },
        ]);
        let found = run(&mut system, &ground(&motion, 5.0), &own);
        assert!(found.stopped.is_none(), "{:?}", found.stopped);
        assert_eq!(found.halved > 0, most == 3);
        let groups = &found.energy_groups;
        let strain = found.energy.iter().fold(0.0_f64, |m, e| m.max(e.strain));
        let spent = found.energy.last().unwrap().damped;
        assert!(strain > 10.0 && spent > 10.0, "{strain} {spent}");
        for (i, total) in found.energy.iter().enumerate() {
            let work: f64 = groups[..3].iter().map(|g| g.work[i]).sum();
            let damped: f64 = groups[..3].iter().map(|g| g.damped[i]).sum();
            close(work, total.strain, 1e-9 * strain);
            close(damped, total.damped, 1e-9 * spent);
        }
        assert!(groups[..3].iter().all(|g| *g.damped.last().unwrap() > 1.0));
        assert!(groups[2].work.iter().all(|w| *w == 0.0));
        assert!(found.hinge_energy.iter().all(|w| *w == 0.0));
        assert_eq!(groups[0].work[0], 0.0);
    }
}

#[test]
fn whoever_reads_the_instants_can_end_the_response() {
    let motion = base_motion();
    let run = |last: usize| {
        let system = chain(&[1e-3], &[500.0], &[1.0]).system;
        let mut system = with_springs(system, &[(1, [6e5, 900.0, 0.02])]);
        let mut own = options(StructuralDamping::default(), 0.02, 200);
        own.energy_groups = Some(vec![EnergyGroup {
            elements: vec![0],
            ..EnergyGroup::default()
        }]);
        let mut record =
            |_: &_, now: &engine_analysis::dynamics::nonlinear_history::Instant<'_>| {
                Ok((now.index > last).then(|| EngineError::new("ENG-E-0010", "enough")))
            };
        NonlinearHistory::run_with_check(
            &mut system,
            &ground(&motion, 5.0),
            &own,
            &mut record,
            &mut go,
        )
        .unwrap()
    };
    let (whole, part) = (run(500), run(6));
    assert_eq!((whole.stopped.is_none(), whole.energy.len()), (true, 200));
    assert_eq!(part.stopped.unwrap().message, "enough");
    assert_eq!(part.energy, whole.energy[..7]);
    assert_eq!(part.base_force, whole.base_force[..7]);
    assert_eq!(part.motion[0].1[0], whole.motion[0].1[0][..7]);
    let work = &whole.energy_groups[0].work;
    assert_eq!(part.energy_groups[0].work, work[..7]);
}
