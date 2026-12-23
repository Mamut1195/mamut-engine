//! SOURCE: own derivation; Duhamel's integral by quadrature and Newton's second law.
//! CITATION: provenance/ENG-ANL-009.md. No published values or oracles.
use engine_analysis::results::MemberRecovery;
use engine_analysis::static_state::{StaticLoads, StaticState};
use engine_analysis::stories::Stories;
use engine_analysis::time_history::{
    GroundMotion, Recovery, TimeHistory, TimeHistoryOptions, TimeHistoryResults,
};
use engine_assembly::{DofMap, ElementContribution, LinearSystem};
use engine_contracts::{CaseRef, Element, ElementParams, MassKind};
use engine_core::math;
use engine_core::{Dim, Dof, MemberId, NodeId};
use engine_elements_spring::{LinearSpring, SpringAxes, SpringConnection};
use engine_linalg::{DMat, ReferenceBackend};
use engine_model::{DofValue, LoadCase, Model, NodalLoad, NodalMass, Node, Support};

const RECORD: [f64; 9] = [0.4, 1.0, -2.0, 0.5, 3.0, -1.0, 0.0, 0.0, 0.7];

fn close(actual: f64, expected: f64, scale: f64) {
    assert!(
        (actual - expected).abs() <= 1e-11 * scale,
        "{actual} != {expected}"
    );
}

/// Springs in series along X with a mass after each one, fixed at node 1. The cases `G` and
/// `H` pull every mass with 10 N per kg.
struct Chain {
    system: LinearSystem<ReferenceBackend>,
    springs: Vec<(LinearSpring, [NodeId; 2])>,
}

fn chain(springs: &[f64], masses: &[f64]) -> Chain {
    let mut model = Model::new();
    let mut loads = vec![];
    for j in 0..=springs.len() {
        let id = NodeId(j as u32 + 1);
        let mut node = Node::new(id, Dim::D2, [0.0, j as f64, 0.0]);
        node.dofs = vec![Dof::Ux, Dof::Uy];
        model.nodes.push(node);
        let mut restrained = vec![Dof::Uy];
        if j == 0 {
            restrained.push(Dof::Ux);
        } else {
            let along = |value| {
                vec![DofValue {
                    dof: Dof::Ux,
                    value,
                }]
            };
            model.masses.push(NodalMass {
                id: format!("m{j}"),
                node: id,
                values: along(masses[j - 1]),
            });
            loads.push(NodalLoad {
                node: id,
                values: along(10.0 * masses[j - 1]),
            });
        }
        model.supports.push(Support {
            id: format!("s{j}"),
            node: id,
            restrained,
        });
    }
    model.cases = ["G", "H"]
        .map(|name| LoadCase {
            name: name.into(),
            loads: loads.clone(),
        })
        .to_vec();
    let map = DofMap::new(&model.nodes).unwrap();
    let springs: Vec<_> = springs
        .iter()
        .enumerate()
        .map(|(j, &k)| {
            let between = SpringConnection::BetweenNodes;
            let spring = LinearSpring::new(Dim::D2, between, k, &[Dof::Ux], SpringAxes::Global);
            (spring.unwrap(), [j, j + 1].map(|j| NodeId(j as u32 + 1)))
        })
        .collect();
    let elements: Vec<_> = springs
        .iter()
        .map(|(spring, nodes)| {
            let k = spring.stiffness();
            ElementContribution {
                location: nodes
                    .map(|id| map.global_index(id, Dof::Ux).unwrap())
                    .to_vec(),
                stiffness: DMat::new(2, 2, vec![k, -k, -k, k]).unwrap(),
                mass_lumped: None,
                mass_consistent: None,
                geometric: None,
                loads: vec![],
            }
        })
        .collect();
    let system = LinearSystem::from_model(ReferenceBackend, &model, &elements, &[]).unwrap();
    Chain { system, springs }
}

impl Chain {
    fn run(&mut self, record: &[f64], options: TimeHistoryOptions) -> TimeHistoryResults {
        let motion = GroundMotion {
            direction: [3.0, 0.0, 0.0],
            accelerations: record,
        };
        TimeHistory::run_with_check(&mut self.system, &[motion], &options, &mut || Ok(())).unwrap()
    }

    fn members<'a>(&'a self, params: &'a ElementParams) -> Vec<MemberRecovery<'a>> {
        members(&self.springs, params)
    }

    fn recover<'a>(&self, results: &'a TimeHistoryResults) -> Recovery<'a> {
        let params = ElementParams::default();
        results
            .recover(
                &self.system,
                &self.members(&params),
                &[],
                &Stories::default(),
                None,
                &mut || Ok(()),
            )
            .unwrap()
    }
}

fn members<'a>(
    springs: &'a [(LinearSpring, [NodeId; 2])],
    params: &'a ElementParams,
) -> Vec<MemberRecovery<'a>> {
    springs
        .iter()
        .enumerate()
        .map(|(j, (spring, nodes))| MemberRecovery {
            id: MemberId(j as u32 + 1),
            nodes,
            element: spring as &dyn Element,
            dim: Dim::D2,
            params,
            committed: &[],
            loads: &[],
            stations: None,
        })
        .collect()
}

fn options(mode_count: usize, damping: f64, time_step: f64) -> TimeHistoryOptions {
    TimeHistoryOptions {
        mode_count,
        mass_kind: MassKind::Lumped,
        damping,
        time_step,
    }
}

/// Displacement and velocity at each point of the record: `−∫ a(s) h(t−s) ds`.
fn duhamel(omega: f64, damping: f64, step: f64, record: &[f64]) -> Vec<[f64; 2]> {
    let damped = omega * math::sqrt(1.0 - damping * damping);
    let parts = 2000;
    let width = step / parts as f64;
    (0..record.len())
        .map(|end| {
            let mut sum = [0.0; 2];
            for i in 0..end {
                for p in 0..=parts {
                    let weight = match p {
                        0 => 1.0,
                        p if p == parts => 1.0,
                        p if p % 2 == 1 => 4.0,
                        _ => 2.0,
                    };
                    let part = p as f64 / parts as f64;
                    let a = record[i] + part * (record[i + 1] - record[i]);
                    let left = ((end - i) as f64 - part) * step;
                    let (sine, cosine) = math::sin_cos(damped * left);
                    let decay = math::exp(-damping * omega * left);
                    let scale = -weight * width / 3.0 * a * decay;
                    sum[0] += scale * sine / damped;
                    sum[1] += scale * (cosine - damping * omega * sine / damped);
                }
            }
            sum
        })
        .collect()
}

#[test]
fn one_mass_follows_duhamel_even_with_steps_longer_than_its_period() {
    // The period is 0.314 s.
    let (k, m, omega) = (800.0, 2.0, 20.0);
    for damping in [0.0, 0.05, 0.6] {
        for step in [0.01, 0.1, 0.5] {
            let mut chain = chain(&[k], &[m]);
            let results = chain.run(&RECORD, options(1, damping, step));
            let recovery = chain.recover(&results);
            let u = recovery.displacements(NodeId(2)).unwrap();
            let a = results.accelerations(&chain.system, NodeId(2)).unwrap();
            let base = recovery.base_shear().unwrap();
            let forces = recovery.end_forces(MemberId(1)).unwrap();
            let expected = duhamel(omega, damping, step, &RECORD);
            for (i, [d, v]) in expected.into_iter().enumerate() {
                close(u[i][0], d, 3.0 / (omega * omega));
                close(base[i][0], k * d, 3.0 * m);
                close(forces[i][1], k * d, 3.0 * m);
                // The spring and the damper are the only forces on the mass.
                close(a[i][0], -omega * omega * d - 2.0 * damping * omega * v, 3.0);
            }
        }
    }
}

#[test]
fn omitted_modes_keep_the_balance_of_forces() {
    let masses = [2.0, 3.0, 1.0, 0.5];
    for modes in 1..=4 {
        let mut chain = chain(&[900.0, 700.0, 800.0, 300.0], &masses);
        let results = chain.run(&RECORD, options(modes, 0.0, 0.05));
        let fraction = results.modal_mass_fractions[0].unwrap();
        assert_eq!(modes == 4, (fraction - 1.0).abs() < 1e-9, "{fraction}");
        let base = chain.recover(&results).base_shear().unwrap();
        let mut inertia = [0.0; RECORD.len()];
        for (j, m) in masses.iter().enumerate() {
            let node = NodeId(j as u32 + 2);
            let a = results.accelerations(&chain.system, node).unwrap();
            for (sum, a) in inertia.iter_mut().zip(a) {
                *sum -= m * a[0];
            }
        }
        // Without damping the ground carries the inertia of all the mass.
        for (base, inertia) in base.iter().zip(inertia) {
            close(base[0], inertia, 20.0);
        }
    }
}

#[test]
fn a_slow_record_gives_the_static_response_with_one_mode() {
    let springs = [900.0, 700.0, 800.0, 300.0];
    let masses = [2.0, 3.0, 1.0, 0.5];
    let mut chain = chain(&springs, &masses);
    let ramp: Vec<_> = (0..=2000).map(|i| i as f64 / 2000.0).collect();
    // A ramp of 2000 s; the lag of the damping is a 1e-4 of the response.
    let results = chain.run(&ramp, options(1, 0.05, 1.0));
    let recovery = chain.recover(&results);
    let mut expected = 0.0;
    for (j, k) in springs.iter().enumerate() {
        expected -= masses[j..].iter().sum::<f64>() / k;
        let u = recovery.displacements(NodeId(j as u32 + 2)).unwrap();
        let last = u.last().unwrap()[0];
        assert!((last / expected - 1.0).abs() < 1e-3, "{last} {expected}");
    }
}

#[test]
fn peaks_are_found_between_the_points_of_the_record() {
    // Undamped under a constant acceleration: u = −a/ω² (1 − cos ωt), and −2 a/ω² at most.
    // The points are at ωt = 0, 2, 4, and 6: far from the peaks, at odd multiples of π.
    let mut chain = chain(&[800.0], &[2.0]);
    let results = chain.run(&[3.0; 4], options(1, 0.0, 0.1));
    let recovery = chain.recover(&results);
    let exact = -2.0 * 3.0 / 400.0;
    let read = recovery.displacements(NodeId(2)).unwrap();
    let read = read.iter().fold(0.0_f64, |least, u| least.min(u[0]));
    assert!(read / exact < 0.83, "{read}");
    let [_, minimum] = recovery.extremes(&mut || Ok(())).unwrap();
    let found = minimum.nodes[1].displacements[0] / exact;
    assert!((0.997..=1.0 + 1e-12).contains(&found), "{found}");
}

#[test]
fn static_loads_add_to_every_instant_and_values_of_an_instant_act_together() {
    let (springs, masses) = ([900.0, 700.0, 800.0], [2.0, 3.0, 1.0]);
    let mut chain = chain(&springs, &masses);
    let results = chain.run(&RECORD, options(2, 0.05, 0.05));
    let params = ElementParams::default();
    let views = members(&chain.springs, &params);
    let system = &mut chain.system;
    let mut check = || Ok(());
    let loads = StaticLoads {
        terms: vec![(CaseRef("G".into()), 0.5), (CaseRef("H".into()), 1.0)],
        members: members(&chain.springs, &params),
        surfaces: vec![],
    };
    let states = StaticState::solve_with_check(system, &[loads], &Stories::default(), &mut check);
    let state = states.unwrap().remove(0);
    let alone = results.recover(system, &views, &[], &Stories::default(), None, &mut check);
    let alone = alone.unwrap();
    let both = results.recover(
        system,
        &views,
        &[],
        &Stories::default(),
        Some(&state),
        &mut check,
    );
    let both = both.unwrap();

    // 15 N per kg pull from every mass, and each spring carries those after it.
    let carried = |j: usize| 15.0 * masses[j..].iter().sum::<f64>();
    let [low, high] = [&alone, &both].map(|r| r.extremes(&mut || Ok(())).unwrap());
    let shears = [&alone, &both].map(|r| r.base_shear().unwrap());
    for (a, b) in shears[0].iter().zip(&shears[1]) {
        close(b[0] - a[0], carried(0), 100.0);
    }
    let mut displacement = 0.0;
    for (j, k) in springs.iter().enumerate() {
        displacement += carried(j) / k;
        for (a, b) in low.iter().zip(&high) {
            let u = [a, b].map(|c| c.nodes[j + 1].displacements[0]);
            close(u[1] - u[0], displacement, 1.0);
            let n = [a, b].map(|c| c.members[j].end_forces_local[1]);
            close(n[1] - n[0], carried(j), 100.0);
        }
    }

    // The greatest shear without the static loads, even when they hide it.
    let [peak] = both.peak_steps().unwrap()[..] else {
        panic!("one motion")
    };
    assert_eq!(alone.peak_steps().unwrap(), [peak]);
    let greatest = shears[0].iter().fold(0.0_f64, |m, v| m.max(v[0].abs()));
    assert_eq!(shears[0][peak][0].abs(), greatest);
    let instant = both.at("peak", peak).unwrap();
    assert_eq!(instant.case.0, "peak");
    for j in 0..3 {
        let id = MemberId(j as u32 + 1);
        let forces = &instant.members[j].end_forces_local;
        assert_eq!(forces, &both.end_forces(id).unwrap()[peak]);
        let u = both.displacements(instant.nodes[j + 1].id).unwrap();
        assert_eq!(instant.nodes[j + 1].displacements, u[peak]);
    }
    close(-instant.nodes[0].reactions[0], shears[1][peak][0], 100.0);
    assert!(both.at("late", RECORD.len()).is_err());
    assert!(both.end_forces(MemberId(9)).is_err());
    assert!(both.displacements(NodeId(9)).is_err());
}

#[test]
fn invalid_records_and_options_are_rejected() {
    let run = |records: &[&[f64]], options: TimeHistoryOptions| {
        let motions: Vec<_> = records
            .iter()
            .map(|accelerations| GroundMotion {
                direction: [1.0, 0.0, 0.0],
                accelerations,
            })
            .collect();
        let mut system = chain(&[1.0], &[1.0]).system;
        TimeHistory::run_with_check(&mut system, &motions, &options, &mut || Ok(()))
            .map(|_| ())
            .map_err(|e| e.code)
    };
    let good = options(1, 0.05, 0.01);
    assert_eq!(run(&[&RECORD], good), Ok(()));
    assert_eq!(run(&[], good), Err("ENG-E-0010"));
    assert_eq!(run(&[&[]], good), Err("ENG-E-0010"));
    assert_eq!(run(&[&[1.0, 2.0], &[1.0]], good), Err("ENG-E-0010"));
    assert_eq!(run(&[&[1.0, f64::NAN]], good), Err("ENG-E-0008"));
    for bad in [
        options(0, 0.05, 0.01),
        options(1, 1.0, 0.01),
        options(1, -0.1, 0.01),
        options(1, 0.05, 0.0),
    ] {
        assert_eq!(run(&[&RECORD], bad), Err("ENG-E-0010"));
    }
}
