//! SOURCE: own derivation; Duhamel's integral by quadrature and Newton's second law.
//! CITATION: provenance/ENG-ANL-009.md. No published values or oracles.
use engine_analysis::time_history::{GroundMotion, TimeHistory, TimeHistoryOptions};
use engine_assembly::{DofMap, ElementContribution, LinearSystem};
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::{Dim, Dof, NodeId};
use engine_linalg::{DMat, ReferenceBackend};
use engine_model::{DofValue, Model, NodalMass, Node, Support};

const RECORD: [f64; 9] = [0.4, 1.0, -2.0, 0.5, 3.0, -1.0, 0.0, 0.0, 0.7];

fn close(actual: f64, expected: f64, scale: f64) {
    assert!(
        (actual - expected).abs() <= 1e-11 * scale,
        "{actual} != {expected}"
    );
}

/// Chain of springs with these stiffnesses and masses, fixed at node 1.
fn chain(springs: &[f64], masses: &[f64]) -> LinearSystem<ReferenceBackend> {
    let mut model = Model::new();
    for j in 0..=springs.len() {
        let id = NodeId(j as u32 + 1);
        let mut node = Node::new(id, Dim::D2, [0.0, j as f64, 0.0]);
        node.dofs = vec![Dof::Ux, Dof::Uy];
        model.nodes.push(node);
        let mut restrained = vec![Dof::Uy];
        if j == 0 {
            restrained.push(Dof::Ux);
        } else {
            model.masses.push(NodalMass {
                id: format!("m{j}"),
                node: id,
                values: vec![DofValue {
                    dof: Dof::Ux,
                    value: masses[j - 1],
                }],
            });
        }
        model.supports.push(Support {
            id: format!("s{j}"),
            node: id,
            restrained,
        });
    }
    let map = DofMap::new(&model.nodes).unwrap();
    let elements: Vec<_> = springs
        .iter()
        .enumerate()
        .map(|(j, &k)| ElementContribution {
            location: [j, j + 1]
                .map(|j| map.global_index(NodeId(j as u32 + 1), Dof::Ux).unwrap())
                .to_vec(),
            stiffness: DMat::new(2, 2, vec![k, -k, -k, k]).unwrap(),
            mass_lumped: None,
            mass_consistent: None,
            geometric: None,
            loads: vec![],
        })
        .collect();
    LinearSystem::from_model(ReferenceBackend, &model, &elements, &[]).unwrap()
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
            let mut system = chain(&[k], &[m]);
            let motion = GroundMotion {
                direction: [3.0, 0.0, 0.0],
                accelerations: &RECORD,
            };
            let results = TimeHistory::run_with_check(
                &mut system,
                &[motion],
                &options(1, damping, step),
                &mut || Ok(()),
            )
            .unwrap();
            let [u, a] = results.node(&system, NodeId(2)).unwrap();
            let base = results.base_shear(&system).unwrap();
            let expected = duhamel(omega, damping, step, &RECORD);
            for (i, [d, v]) in expected.into_iter().enumerate() {
                close(u[i][0], d, 3.0 / (omega * omega));
                close(base[i][0], k * d, 3.0 * m);
                // The spring and the damper are the only forces on the mass.
                close(a[i][0], -omega * omega * d - 2.0 * damping * omega * v, 3.0);
            }
        }
    }
}

#[test]
fn omitted_modes_keep_the_balance_of_forces() {
    let masses = [2.0, 3.0, 1.0, 0.5];
    let motion = GroundMotion {
        direction: [1.0, 0.0, 0.0],
        accelerations: &RECORD,
    };
    for modes in 1..=4 {
        let mut system = chain(&[900.0, 700.0, 800.0, 300.0], &masses);
        let results = TimeHistory::run_with_check(
            &mut system,
            &[motion],
            &options(modes, 0.0, 0.05),
            &mut || Ok(()),
        )
        .unwrap();
        let fraction = results.modal_mass_fractions[0].unwrap();
        assert_eq!(modes == 4, (fraction - 1.0).abs() < 1e-9, "{fraction}");
        let base = results.base_shear(&system).unwrap();
        let mut inertia = [0.0; RECORD.len()];
        for (j, m) in masses.iter().enumerate() {
            let [_, a] = results.node(&system, NodeId(j as u32 + 2)).unwrap();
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
    let mut system = chain(&springs, &masses);
    let ramp: Vec<_> = (0..=2000).map(|i| i as f64 / 2000.0).collect();
    let motion = GroundMotion {
        direction: [1.0, 0.0, 0.0],
        accelerations: &ramp,
    };
    // A ramp of 2000 s; the lag of the damping is a 1e-4 of the response.
    let results =
        TimeHistory::run_with_check(&mut system, &[motion], &options(1, 0.05, 1.0), &mut || {
            Ok(())
        })
        .unwrap();
    let mut expected = 0.0;
    for (j, k) in springs.iter().enumerate() {
        expected -= masses[j..].iter().sum::<f64>() / k;
        let [u, _] = results.node(&system, NodeId(j as u32 + 2)).unwrap();
        let last = u.last().unwrap()[0];
        assert!((last / expected - 1.0).abs() < 1e-3, "{last} {expected}");
    }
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
        TimeHistory::run_with_check(&mut chain(&[1.0], &[1.0]), &motions, &options, &mut || {
            Ok(())
        })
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
