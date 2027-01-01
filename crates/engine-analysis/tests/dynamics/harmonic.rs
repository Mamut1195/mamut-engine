use super::support::{case, chain, close, go, portal, Built};
use engine_analysis::dynamics::complex::Complex;
use engine_analysis::dynamics::damping::{
    DampingBlock, Dashpot, ModalDamping, Rayleigh, StructuralDamping,
};
use engine_analysis::dynamics::excitation::{Excitation, ExcitationHistory, TimeFunction};
use engine_analysis::dynamics::harmonic::{
    unbalance, HarmonicDirect, HarmonicDirectOptions, HarmonicLoad, HarmonicModal,
    HarmonicModalOptions, HarmonicSweep,
};
use engine_analysis::dynamics::history::InitialMotion;
use engine_analysis::dynamics::modal_history::{ModalHistory, ModalHistoryOptions};
use engine_analysis::dynamics::modes::ModeOptions;
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::{Dof, MemberId, NodeId};
use engine_linalg::{DMat, LinAlgBackend, ReferenceBackend};
use std::f64::consts::{FRAC_PI_2, TAU};

const TOP: NodeId = NodeId(2);

fn load(name: &str, amplitudes: Vec<f64>, phase: f64) -> HarmonicLoad {
    HarmonicLoad {
        source: Excitation::Case(case(name)),
        amplitudes,
        phase,
    }
}

fn modal(
    built: &mut Built,
    loads: &[HarmonicLoad],
    frequencies: &[f64],
    options: (usize, MassKind, ModalDamping, f64),
) -> HarmonicSweep {
    let (count, mass_kind, damping, loss_factor) = options;
    let options = HarmonicModalOptions {
        modes: ModeOptions { count, mass_kind },
        damping,
        loss_factor,
    };
    HarmonicModal::run_with_check(&mut built.system, loads, frequencies, &options, &mut go).unwrap()
}

fn direct(
    built: &mut Built,
    loads: &[HarmonicLoad],
    frequencies: &[f64],
    options: &HarmonicDirectOptions,
) -> HarmonicSweep {
    HarmonicDirect::run_with_check(&mut built.system, loads, frequencies, options, &mut go).unwrap()
}

#[track_caller]
fn near(actual: Complex, expected: Complex, tolerance: f64) {
    close(actual.re, expected.re, tolerance);
    close(actual.im, expected.im, tolerance);
}

#[test]
fn a_rotor_on_a_damped_mount_has_its_closed_response() {
    let (m, k, z, eta, me) = (400.0, 4e6, 0.05, 0.08, 0.02);
    let w = math::sqrt(k / m);
    let c = 2.0 * z * m * w;
    let frequencies = [0.0, 5.0, w / TAU, 40.0];
    let mut built = chain(&[k], &[m], &[1.0]);
    let loads = [load("P", unbalance(me, &frequencies).unwrap(), 0.7)];
    let options = HarmonicDirectOptions {
        mass_kind: MassKind::Lumped,
        damping: StructuralDamping {
            dashpots: vec![Dashpot {
                node: NodeId(1),
                other: Some(TOP),
                direction: [1.0, 0.0, 0.0],
                coefficient: c,
                rotation: false,
            }],
            ..Default::default()
        },
        loss_factor: eta,
        hysteretic: vec![],
    };
    let whole = direct(&mut built, &loads, &frequencies, &options);
    let damping = ModalDamping::Uniform(z);
    let modes = modal(
        &mut built,
        &loads,
        &frequencies,
        (1, MassKind::Lumped, damping, eta),
    );
    let states = built.states(&modes.cases());
    let accelerations = whole.accelerations(&built.system, TOP).unwrap();
    for sweep in [&whole, &modes] {
        built.view(|system, model| {
            let response = sweep
                .recover(system, model, &states, None, &mut go)
                .unwrap();
            let u = response.displacements(TOP).unwrap();
            let base = response.base_force().unwrap();
            let forces = response.at(2).unwrap();
            for (i, f) in frequencies.iter().enumerate() {
                let p = TAU * f;
                let (re, im) = (k - m * p * p, eta * k + c * p);
                let square = re * re + im * im;
                let size = me * p * p / math::sqrt(square);
                let expected = Complex::polar(size, 0.7 - math::atan2(im, re));
                near(u[i][0], expected, 1e-13);
                near(base[i][0], expected.scaled(k), 1e-6);
                near(accelerations[i][0], expected.scaled(-p * p), 1e-9);
                // The rest reaches the ground through the damper.
                let damper = Complex::new(0.0, c * p) * expected;
                near(whole.damper_forces[0][i], damper, 1e-6);
            }
            let top = forces[0].nodes.iter().find(|n| n.id == TOP).unwrap();
            close(top.displacements[0], u[2][0].amplitude(), 1e-15);
            let top = forces[1].nodes.iter().find(|n| n.id == TOP).unwrap();
            close(top.displacements[0], u[2][0].phase(), 1e-12);
            let [greatest, frequency] = response.envelope(&mut go).unwrap();
            close(
                greatest.nodes[1].displacements[0],
                u[2][0].amplitude(),
                1e-15,
            );
            close(frequency.nodes[1].displacements[0], w / TAU, 1e-12);
        });
    }
}

#[test]
fn localized_damping_agrees_with_a_dense_solution() {
    let (springs, masses) = ([9e4, 5e4, 7e4], [20.0, 35.0, 10.0]);
    let forces = [3.0, -1.0, 2.0];
    let mut built = chain(&springs, &masses, &forces);
    let (rayleigh, c, loss, own) = (
        Rayleigh {
            mass: 0.4,
            stiffness: 2e-4,
        },
        300.0,
        0.03,
        0.2,
    );
    let at = |node: u32| {
        let map = built.system.dof_map();
        map.global_index(NodeId(node), Dof::Ux).unwrap()
    };
    // The second spring is of a material with more loss.
    let h = own * springs[1];
    let options = HarmonicDirectOptions {
        mass_kind: MassKind::Lumped,
        damping: StructuralDamping {
            rayleigh,
            dashpots: vec![Dashpot {
                node: TOP,
                other: Some(NodeId(4)),
                direction: [1.0, 0.0, 0.0],
                coefficient: c,
                rotation: false,
            }],
            blocks: vec![],
        },
        loss_factor: loss,
        hysteretic: vec![DampingBlock {
            location: vec![at(2), at(3)],
            matrix: DMat::new(2, 2, vec![h, -h, -h, h]).unwrap(),
        }],
    };
    let frequencies: Vec<_> = (0..60).map(|i| 0.4 * f64::from(i)).collect();
    let ground = HarmonicLoad {
        source: Excitation::Ground([1.0, 0.0, 0.0]),
        amplitudes: vec![0.5; 60],
        phase: FRAC_PI_2,
    };
    let loads = [load("P", vec![10.0; 60], 0.0), ground];
    let sweep = direct(&mut built, &loads, &frequencies, &options);
    let states = built.states(&sweep.cases());
    let [k1, k2, k3] = springs;
    let k = [[k1 + k2, -k2, 0.0], [-k2, k2 + k3, -k3], [0.0, -k3, k3]];
    let hard = [[h, -h, 0.0], [-h, h, 0.0], [0.0; 3]];
    let dashpot = [[c, 0.0, -c], [0.0; 3], [-c, 0.0, c]];
    built.view(|system, model| {
        let response = sweep
            .recover(system, model, &states, None, &mut go)
            .unwrap();
        let u: Vec<_> = (2..5)
            .map(|n| response.displacements(NodeId(n)).unwrap())
            .collect();
        for (at, f) in frequencies.iter().enumerate() {
            let p = TAU * f;
            let mut matrix = vec![0.0; 36];
            let mut rhs = vec![0.0; 6];
            for i in 0..3 {
                for j in 0..3 {
                    let m = if i == j { masses[i] } else { 0.0 };
                    let real = k[i][j] - p * p * m;
                    let viscous = rayleigh.mass * m + rayleigh.stiffness * k[i][j] + dashpot[i][j];
                    let imaginary = loss * k[i][j] + hard[i][j] + p * viscous;
                    matrix[i * 6 + j] = real;
                    matrix[(i + 3) * 6 + j + 3] = real;
                    matrix[i * 6 + j + 3] = -imaginary;
                    matrix[(i + 3) * 6 + j] = imaginary;
                }
                rhs[i] = 10.0 * forces[i];
                rhs[i + 3] = -0.5 * masses[i];
            }
            let matrix = DMat::new(6, 6, matrix).unwrap();
            let rhs = DMat::new(6, 1, rhs).unwrap();
            let x = ReferenceBackend.solve_dense(&matrix, &rhs).unwrap();
            for (i, u) in u.iter().enumerate() {
                let expected = Complex::new(x.values()[i], x.values()[i + 3]);
                near(u[at][0], expected, 1e-10 * expected.amplitude().max(1e-6));
            }
        }
    });
}

#[test]
fn modes_whole_matrices_and_a_long_history_agree() {
    let mut built = portal();
    let free = built.system.constraints().free_dofs().len();
    let rayleigh = Rayleigh::through([4.0, 60.0], [0.1, 0.12]).unwrap();
    let frequencies = [3.0, 7.7, 21.0];
    let loads = [load("Q", vec![1.0; 3], 0.3), load("H", vec![3e4; 3], -1.1)];
    let mass_kind = MassKind::Consistent;
    let options = (free, mass_kind, ModalDamping::Rayleigh(rayleigh), 0.0);
    let by_modes = modal(&mut built, &loads, &frequencies, options);
    let options = HarmonicDirectOptions {
        mass_kind,
        damping: StructuralDamping {
            rayleigh,
            ..Default::default()
        },
        loss_factor: 0.0,
        hysteretic: vec![],
    };
    let whole = direct(&mut built, &loads, &frequencies, &options);
    let states = built.states(&whole.cases());
    let bars = [(1, 0.0), (2, 0.5), (3, 1.0), (4, 0.3)];
    let expected = built.view(|system, model| {
        let a = by_modes
            .recover(system, model, &states, None, &mut go)
            .unwrap();
        let b = whole
            .recover(system, model, &states, None, &mut go)
            .unwrap();
        bars.map(|(bar, x)| {
            let a = a.section_forces(MemberId(bar), x).unwrap();
            let b = b.section_forces(MemberId(bar), x).unwrap();
            for (a, b) in a.iter().flatten().zip(b.iter().flatten()) {
                near(*a, *b, 1e-4);
            }
            a[1]
        })
    });
    // The same loads from rest, after the free vibration has gone.
    let omega = TAU * frequencies[1];
    let step = 1e-4;
    let wave = |phase: f64| {
        let points = (0..=60_000).map(|i| math::cos(omega * step * f64::from(i) + phase));
        TimeFunction::uniform(step, &points.collect::<Vec<_>>()).unwrap()
    };
    let waves = [wave(0.3), wave(-1.1)];
    let histories = [("Q", 1.0), ("H", 3e4)].iter().zip(&waves);
    let histories: Vec<_> = histories
        .map(|((name, scale), function)| ExcitationHistory {
            source: Excitation::Case(case(name)),
            function,
            scale: *scale,
            delay: 0.0,
        })
        .collect();
    let options = ModalHistoryOptions {
        modes: ModeOptions {
            count: free,
            mass_kind,
        },
        damping: ModalDamping::Rayleigh(rayleigh),
        time_step: 0.01,
        steps: 601,
    };
    let rest = InitialMotion::default();
    let system = &mut built.system;
    let history =
        ModalHistory::run_with_check(system, &histories, &rest, &options, &mut go).unwrap();
    built.view(|system, model| {
        let recovery = history
            .recover(system, model, &states, None, &mut go)
            .unwrap();
        for ((bar, x), expected) in bars.into_iter().zip(expected) {
            let forces = recovery.section_forces(MemberId(bar), x).unwrap();
            for (i, now) in forces.iter().enumerate().skip(585) {
                let turn = Complex::polar(1.0, omega * 0.01 * i as f64);
                for (now, expected) in now.iter().zip(expected) {
                    // The history has straight segments of 1e-4 s.
                    close(*now, (expected * turn).re, 1e-4 * 4e4);
                }
            }
        }
    });
}

#[test]
fn a_resonance_without_damping_is_an_error() {
    let mut built = chain(&[TAU * TAU], &[1.0], &[1.0]);
    let loads = [load("P", vec![1.0; 1], 0.0)];
    let run = |built: &mut Built, f: f64| {
        let options = HarmonicModalOptions {
            modes: ModeOptions {
                count: 1,
                mass_kind: MassKind::Lumped,
            },
            damping: ModalDamping::Uniform(0.0),
            loss_factor: 0.0,
        };
        HarmonicModal::run_with_check(&mut built.system, &loads, &[f], &options, &mut go)
    };
    assert!(run(&mut built, 1.5).is_ok());
    assert_eq!(run(&mut built, -1.0).unwrap_err().code, "ENG-E-0010");
    let error = run(&mut built, 1.0).unwrap_err();
    assert_eq!(error.code, "ENG-E-0010");
    assert!(
        error.message.contains("without damping"),
        "{}",
        error.message
    );
}
