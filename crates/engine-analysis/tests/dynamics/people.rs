use super::support::{case, chain, close, go};
use engine_analysis::dynamics::comfort::{rms, running_rms, vibration_dose};
use engine_analysis::dynamics::damping::ModalDamping;
use engine_analysis::dynamics::excitation::{Excitation, ExcitationHistory, TimeFunction};
use engine_analysis::dynamics::footfall::{Footfall, FootfallOptions, StepHarmonic, Walk};
use engine_analysis::dynamics::history::InitialMotion;
use engine_analysis::dynamics::modal_history::{ModalHistory, ModalHistoryOptions};
use engine_analysis::dynamics::modes::ModeOptions;
use engine_analysis::dynamics::random::FrequencyTable;
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::NodeId;
use std::f64::consts::TAU;

const HARMONICS: [StepHarmonic; 3] = [
    StepHarmonic {
        multiple: 1.0,
        coefficient: 0.4,
        phase: 0.0,
    },
    StepHarmonic {
        multiple: 2.0,
        coefficient: 0.1,
        phase: -1.2,
    },
    StepHarmonic {
        multiple: 3.0,
        coefficient: 0.08,
        phase: 0.5,
    },
];

#[test]
fn walking_agrees_with_the_closed_resonance_and_with_a_history() {
    let (m, weight, z) = (8000.0, 746.0, 0.015);
    let w = TAU * 5.7;
    let mut built = chain(&[m * w * w], &[m], &[weight]);
    let modes = ModeOptions {
        count: 1,
        mass_kind: MassKind::Lumped,
    };
    let walk = Walk {
        duration: 6.0,
        window: 1.0,
    };
    let options = FootfallOptions {
        modes,
        damping: ModalDamping::Uniform(z),
        weight: case("P"),
        scale: 1.8,
        harmonics: HARMONICS.to_vec(),
        walk: Some(walk),
    };
    let floor = Footfall::new(&mut built.system, &options, &mut go).unwrap();
    let node = NodeId(2);
    // The third harmonic of 1.9 Hz is in resonance.
    let found = floor.accelerations(&built.system, node, &[1.9, 2.3], &mut go);
    let found = found.unwrap();
    let resonant = 1.8 * weight * 0.08 / (2.0 * z * m);
    close(found[0].harmonics[2][0].amplitude(), resonant, 1e-12);
    for (response, pace) in found.iter().zip([1.9, 2.3]) {
        let step = 5e-4;
        let force = |t: f64| -> f64 {
            let part =
                |h: &StepHarmonic| h.coefficient * math::cos(TAU * pace * h.multiple * t + h.phase);
            HARMONICS.iter().map(part).sum()
        };
        let points: Vec<_> = (0..=120_000).map(|i| force(step * f64::from(i))).collect();
        let function = TimeFunction::uniform(step, &points).unwrap();
        let load = ExcitationHistory {
            source: Excitation::Case(case("P")),
            function: &function,
            scale: 1.8,
            delay: 0.0,
        };
        let history = ModalHistoryOptions {
            modes,
            damping: ModalDamping::Uniform(z),
            time_step: 2e-3,
            steps: 30_001,
        };
        let rest = InitialMotion::default();
        let system = &mut built.system;
        let history = ModalHistory::run_with_check(system, &[load], &rest, &history, &mut go);
        let a = history.unwrap().accelerations(&built.system, node).unwrap();
        let a: Vec<_> = a.iter().map(|a| a[0]).collect();
        let peak = |a: &[f64]| a.iter().fold(0.0, |p: f64, a| p.max(a.abs()));
        let walk = &a[..=3000];
        let [first, running] = response.from_rest.unwrap();
        close(first[0] / peak(walk), 1.0, 2e-3);
        close(
            running[0] / peak(&running_rms(walk, 2e-3, 1.0).unwrap()),
            1.0,
            3e-3,
        );
        // Ten cycles of the pace at the end, when only the steady part is left.
        let cycles = (10.0 / pace / 2e-3).round() as usize;
        let end = &a[a.len() - 1 - cycles..];
        close(response.peak[0] / peak(end), 1.0, 3e-3);
        close(response.rms[0] / rms(end).unwrap(), 1.0, 2e-3);
    }
    // Resonance from rest: a (1 − e^(−ζωt)).
    assert!(found[0].from_rest.unwrap()[0][0] < found[0].peak[0]);

    // A blow of 2 N·s on a unit case has a velocity of I/m.
    let impulses = FrequencyTable::new(vec![[1.0, 2.0], [10.0, 2.0]]).unwrap();
    let blow = floor.impulse(&built.system, node, &impulses, 0.5).unwrap();
    close(blow.peak[0], 1.8 * weight * 2.0 / m, 1e-12);
    let none = FrequencyTable::new(vec![[8.0, 2.0], [10.0, 2.0]]).unwrap();
    assert_eq!(
        floor.impulse(&built.system, node, &none, 0.5).unwrap().peak,
        [0.0; 6]
    );
}

#[test]
fn measures_of_comfort_by_hand() {
    // A sine of 10 cycles, and a history with a quiet half.
    let sine: Vec<_> = (0..=4000)
        .map(|i| math::sin(TAU * f64::from(i) / 400.0))
        .collect();
    close(rms(&sine).unwrap(), math::sqrt(0.5), 1e-4);
    // ∫ sin⁴ = 3/8.
    let dose = vibration_dose(&sine, 0.01).unwrap();
    close(dose, math::powf(0.375 * 40.0, 0.25), 1e-4);
    let ramp = [0.0, 0.0, 0.0, 3.0, 3.0];
    let running = running_rms(&ramp, 0.5, 1.0).unwrap();
    // Squares of the intervals: 0, 0, 3, 9.
    let expected = [0.0, math::sqrt(1.5), math::sqrt(6.0)];
    for (a, b) in running.iter().zip(expected) {
        close(*a, b, 1e-15);
    }
    assert!(running_rms(&ramp, 0.5, 3.0).is_err());
    assert!(running_rms(&ramp, 0.5, 0.1).is_err());
}
