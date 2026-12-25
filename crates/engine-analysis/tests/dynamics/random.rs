use super::support::{case, chain, close, go, Built};
use engine_analysis::dynamics::complex::Complex;
use engine_analysis::dynamics::damping::ModalDamping;
use engine_analysis::dynamics::excitation::Excitation;
use engine_analysis::dynamics::harmonic::{HarmonicLoad, HarmonicModal, HarmonicModalOptions};
use engine_analysis::dynamics::modes::ModeOptions;
use engine_analysis::dynamics::random::{
    peak_factor, FrequencyTable, Random, RandomOptions, RandomResults, SpectralDensity,
    SpectralMatrix,
};
use engine_analysis::dynamics::wind::{exponential_coherence, GustPoint, GustSpectrum};
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::NodeId;
use std::f64::consts::TAU;

fn run(
    built: &mut Built,
    sources: &[Excitation],
    density: &dyn SpectralDensity,
    count: usize,
    damping: ModalDamping,
) -> RandomResults {
    let mass_kind = MassKind::Lumped;
    let options = RandomOptions {
        modes: ModeOptions { count, mass_kind },
        damping,
        acceleration_weight: None,
    };
    Random::run_with_check(&mut built.system, sources, density, &options, &mut go).unwrap()
}

#[test]
fn white_noise_has_its_closed_variances() {
    // With a one-sided density S per Hz: σ² = S/(8 ζ ω³ m²), and of the velocity S/(8 ζ ω m²).
    let (m, w, s) = (3.0, 12.0, 50.0);
    for z in [0.002, 0.05, 0.9] {
        let mut built = chain(&[m * w * w], &[m], &[1.0]);
        let table = FrequencyTable::new(vec![[0.0, s], [20_000.0, s]]).unwrap();
        let density = SpectralMatrix::independent(&[table]).unwrap();
        let sources = [Excitation::Case(case("P"))];
        let results = run(&mut built, &sources, &density, 1, ModalDamping::Uniform(z));
        let states = built.states(&results.cases());
        let response = built.view(|system, model| {
            results
                .recover(system, model, &states, None, &mut go)
                .unwrap()
        });
        let expected = math::sqrt(s / (8.0 * z * w * w * w)) / m;
        let u = response.rms().unwrap().nodes[1].displacements[0];
        close(u / expected, 1.0, 1e-7);
        // Without the frequencies above 20 kHz the velocity lacks 1e-5 of its variance.
        let cycles = response.base[0].frequency;
        close(cycles * TAU / w, 1.0, 2e-4);
        let g = peak_factor(cycles, 600.0).unwrap();
        let [most, least] = response.extremes(600.0).unwrap();
        close(most.nodes[1].displacements[0], g * u, 1e-12 * g * u);
        close(least.nodes[1].displacements[0], -g * u, 1e-12 * g * u);
    }
    // g = √(2 ln 600) + 0.5772/√(2 ln 600).
    close(peak_factor(1.0, 600.0).unwrap(), 3.738_2, 1e-4);
    assert!(peak_factor(-1.0, 600.0).is_err());
}

#[test]
fn correlated_sources_agree_with_the_sum_over_frequencies() {
    // Two near modes, a force on each mass, and the ground, with any correlation.
    let springs = [400.0, 25.0, 0.4];
    let masses = [2.0, 0.12, 0.002];
    let mut built = chain(&springs, &masses, &[1.0, -0.2, 0.0]);
    let sources = [
        Excitation::Case(case("P")),
        Excitation::Ground([1.0, 0.0, 0.0]),
    ];
    let matrix = |a: f64, b: f64, c: f64| vec![a, c, c, b];
    let density = SpectralMatrix::new(
        2,
        vec![0.5, 2.0, 6.0],
        vec![
            matrix(4.0, 0.5, 1.0),
            matrix(9.0, 2.0, -3.0),
            matrix(1.0, 0.1, 0.2),
        ],
    )
    .unwrap();
    let ratios = ModalDamping::PerMode(vec![0.03, 0.06]);
    let results = run(&mut built, &sources, &density, 2, ratios.clone());
    let states = built.states(&results.cases());
    let response = built.view(|system, model| {
        results
            .recover(system, model, &states, None, &mut go)
            .unwrap()
    });
    let rms = response.rms().unwrap();

    // The transfer of each source, by the harmonic analysis, and the rule of trapezoids.
    let count = 22_001;
    let step = 5.5 / f64::from(count - 1);
    let frequencies: Vec<_> = (0..count).map(|i| 0.5 + step * f64::from(i)).collect();
    let options = HarmonicModalOptions {
        modes: ModeOptions {
            count: 2,
            mass_kind: MassKind::Lumped,
        },
        damping: ratios,
        loss_factor: 0.0,
    };
    let mut transfer = Vec::new();
    for source in sources {
        let load = HarmonicLoad {
            source,
            amplitudes: vec![1.0; frequencies.len()],
            phase: 0.0,
        };
        let system = &mut built.system;
        let sweep = HarmonicModal::run_with_check(system, &[load], &frequencies, &options, &mut go);
        let sweep = sweep.unwrap();
        let states = &states[..sweep.cases().len()];
        let read = built.view(|system, model| {
            let response = sweep.recover(system, model, states, None, &mut go).unwrap();
            [2, 3].map(|n| response.displacements(NodeId(n)).unwrap())
        });
        let node = sweep.accelerations(&built.system, NodeId(3)).unwrap();
        transfer.push([read[0].clone(), read[1].clone(), node]);
    }
    let accelerations = results.accelerations(&built.system, NodeId(3)).unwrap();
    let mut s = vec![0.0; 4];
    for (which, found) in [
        rms.nodes[1].displacements[0],
        rms.nodes[2].displacements[0],
        accelerations[0].rms,
    ]
    .into_iter()
    .enumerate()
    {
        let mut sum = 0.0;
        for (i, f) in frequencies.iter().enumerate() {
            density.fill(*f, &mut s).unwrap();
            let h: Vec<Complex> = transfer.iter().map(|t| t[which][i][0]).collect();
            let mut value = 0.0;
            for k in 0..2 {
                for l in 0..2 {
                    value += s[2 * k + l] * (h[k] * h[l].conjugate()).re;
                }
            }
            let end = i == 0 || i == frequencies.len() - 1;
            sum += if end { 0.5 * value } else { value } * step;
        }
        close(found / math::sqrt(sum), 1.0, 1e-6);
    }
}

#[test]
fn gusts_on_a_stiff_mast_are_static() {
    let forces = [900.0, 1400.0];
    // Two levels with their own load case, by a chain with one case for each.
    let mut built = super::support::two_cases(&[1e9, 1e9], &[1.0, 1.0], forces);
    let point = |z: f64, mean_speed: f64, s: f64| GustPoint {
        position: [0.0, 0.0, z],
        mean_speed,
        turbulence: FrequencyTable::new(vec![[0.0, s], [0.1, s], [0.5, 0.0]]).unwrap(),
    };
    let points = [point(10.0, 20.0, 60.0), point(35.0, 30.0, 90.0)];
    let sources = ["A", "B"].map(|name| Excitation::Case(case(name)));
    let decay = [16.0, 16.0, 10.0];
    let coherence = exponential_coherence(&points, decay).unwrap();
    close(coherence(0.2, 0, 1), math::exp(-0.2 * 250.0 / 25.0), 1e-15);
    let full = |_: f64, _: usize, _: usize| 1.0;
    for (function, whole) in [
        (&coherence as &dyn Fn(f64, usize, usize) -> f64, false),
        (&full, true),
    ] {
        let density = GustSpectrum::new(&points, function).unwrap();
        let results = run(
            &mut built,
            &sources,
            &density,
            2,
            ModalDamping::Uniform(0.01),
        );
        let states = built.states(&results.cases());
        let base = built.view(|system, model| {
            let response = results.recover(system, model, &states, None, &mut go);
            response.unwrap().base[0].rms
        });
        // ∫ S df = S (0.1 + 0.2), and the force of each level is 2 F u/U.
        let own = [0, 1].map(|i| {
            let variance = [60.0, 90.0][i] * 0.3;
            2.0 * forces[i] * math::sqrt(variance) / points[i].mean_speed
        });
        let expected = if whole {
            own[0] + own[1]
        } else {
            // ∫ e^(−a f) df to 0.1 and ∫ e^(−a f) (0.5 − f)/0.4 df from there, a = 10 s.
            let a: f64 = 10.0;
            let (e1, e2) = (math::exp(-0.1 * a), math::exp(-0.5 * a));
            let shared = (1.0 - e1) / a + e1 / a - (e1 - e2) / (a * a * 0.4);
            let share = shared / 0.3;
            math::sqrt(own[0] * own[0] + own[1] * own[1] + 2.0 * share * own[0] * own[1])
        };
        close(base / expected, 1.0, 1e-6);
    }
    let impossible = |_: f64, _: usize, _: usize| -1.0;
    let three = [points[0].clone(), points[1].clone(), points[0].clone()];
    let density = GustSpectrum::new(&three, &impossible).unwrap();
    let options = RandomOptions {
        modes: ModeOptions {
            count: 1,
            mass_kind: MassKind::Lumped,
        },
        damping: ModalDamping::Uniform(0.01),
        acceleration_weight: None,
    };
    let sources = [
        Excitation::Case(case("A")),
        Excitation::Case(case("B")),
        Excitation::Ground([1.0, 0.0, 0.0]),
    ];
    let error = Random::run_with_check(&mut built.system, &sources, &density, &options, &mut go);
    assert_eq!(error.unwrap_err().code, "ENG-E-0010");
}
