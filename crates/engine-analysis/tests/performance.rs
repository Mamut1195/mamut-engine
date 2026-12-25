//! SOURCE: own derivation, provenance/ENG-ANL-016.md. No published values or oracles.
use engine_analysis::performance::{BilinearFit, Demand, DemandRule, EquivalentOscillator};
use engine_analysis::spectrum::{Extrapolation, Interpolation, SpectrumUnits, TabulatedSpectrum};
use engine_core::math;
use std::f64::consts::TAU;

fn near(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance * expected.abs(),
        "{value} {expected}"
    );
}

#[test]
fn both_fits_keep_the_energy_of_the_curve() {
    // Trapezoids of the area up to 5
    let curve = [[0.0, 0.0], [1.0, 100.0], [2.0, 160.0], [5.0, 130.0]];
    let area = 50.0 + 130.0 + 435.0;
    let plastic = BilinearFit::Plastic.fit(&curve, 5.0).unwrap();
    assert_eq!((plastic.force, plastic.hardening), (160.0, 0.0));
    near(plastic.displacement, 2.0 * (5.0 - area / 160.0), 1e-14);
    // It softens, as the curve does.
    let secant = 0.6;
    let fit = BilinearFit::Hardening { secant }.fit(&curve, 5.0).unwrap();
    let below =
        0.5 * fit.force * fit.displacement + 0.5 * (fit.force + 130.0) * (5.0 - fit.displacement);
    near(below, area, 1e-12);
    // At 60 % of the yield force the curve is still on its first line, of slope 100.
    near(fit.force / fit.displacement, 100.0, 1e-12);
    let end = fit.force + fit.hardening * 100.0 * (5.0 - fit.displacement);
    near(end, 130.0, 1e-12);
    assert!(fit.hardening < 0.0);
    // A bilinear curve is its own fit, wherever it ends.
    let own = [[0.0, 0.0], [2.0, 50.0], [6.0, 60.0]];
    for end in [3.0, 6.0] {
        let fit = BilinearFit::Hardening { secant }.fit(&own, end).unwrap();
        near(fit.displacement, 2.0, 1e-12);
        near(fit.force, 50.0, 1e-12);
        near(fit.hardening, 0.1, 1e-11);
    }
    assert!(BilinearFit::Hardening { secant: 0.0 }
        .fit(&own, 6.0)
        .is_err());
}

#[test]
fn rules_change_at_the_corner_period_and_between_coefficients() {
    let spectrum = |a: f64| {
        TabulatedSpectrum::new(
            &[(0.0, a), (10.0, a)],
            SpectrumUnits::PeriodSecondsAccelerationMetersPerSecondSquared,
            0.05,
            Interpolation::Linear,
            Extrapolation::Error,
        )
        .unwrap()
    };
    // m* = 1000 kg, Γ = 1.25; the oscillator yields at d* = 0.01 m with 5 kN.
    let oscillator = EquivalentOscillator {
        mass: 1000.0,
        participation: 1.25,
        unit_force: 1.0,
    };
    let curve = [[0.0, 0.0], [0.0125, 6250.0], [0.25, 6250.0]];
    let period = TAU * math::sqrt(1000.0 * 0.01 / 5000.0);
    let demand = |a: f64, rule: DemandRule| Demand {
        spectrum: spectrum(a),
        rule,
        fit: BilinearFit::Plastic,
        iterate: true,
        control_ratio: None,
    };
    for (corner, ductility) in [(0.5 * period, 3.0), (2.0 * period, 1.0 + 2.0 * 2.0)] {
        // R = 1000·15/5000 = 3.
        let rule = DemandRule::N2 {
            corner_period: corner,
        };
        let point = demand(15.0, rule).point(&oscillator, &curve).unwrap();
        near(point.period, period, 1e-9);
        near(point.strength_ratio, 3.0, 1e-9);
        near(point.ductility, ductility, 1e-9);
        near(point.control_displacement, 1.25 * 0.01 * ductility, 1e-9);
        assert_eq!((point.within_curve, point.force), (true, 6250.0));
    }
    // Without yielding, the displacement is the elastic one, whatever the corner.
    let rule = DemandRule::N2 { corner_period: 9.0 };
    let point = demand(4.0, rule).point(&oscillator, &curve).unwrap();
    near(point.ductility, 0.8, 1e-9);
    // Halfway between periods and strengths: the mean of the four.
    let rule = DemandRule::Coefficients {
        periods: vec![0.5 * period, 1.5 * period],
        strengths: vec![2.0, 4.0],
        values: vec![vec![1.1, 1.7], vec![1.0, 1.2]],
    };
    let point = demand(15.0, rule).point(&oscillator, &curve).unwrap();
    near(point.ductility, 3.0 * 1.25, 1e-9);
    let far = DemandRule::N2 { corner_period: 0.1 };
    let point = demand(300.0, far).point(&oscillator, &curve).unwrap();
    assert!(!point.within_curve);
}
