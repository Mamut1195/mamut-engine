use super::support::close;
use engine_analysis::dynamics::fatigue::{
    equivalent_range, rainflow, reversals, BelowCurve, Cycle, SnCurve,
};
use engine_analysis::dynamics::response_spectrum::{broaden, response_spectrum};
use engine_core::math;
use std::f64::consts::{PI, TAU};

#[test]
fn spectra_of_records_with_a_closed_response() {
    // A constant acceleration: the peak is a/ω² (1 + e^(−πζ/√(1−ζ²))), half a cycle later.
    let record = [2.0; 11];
    for z in [0.0, 0.05, 0.4] {
        let points = response_spectrum(&record, 0.2, &[0.0, 0.31, 1.7], z).unwrap();
        assert_eq!(points[0].acceleration, 2.0);
        for p in &points[1..] {
            let overshoot = 1.0 + math::exp(-PI * z / math::sqrt(1.0 - z * z));
            // The end of the record is another jump, in any phase.
            let w = TAU / p.period;
            assert!(p.displacement >= 2.0 / (w * w) * overshoot * (1.0 - 1e-6));
            close(p.pseudo_acceleration, w * w * p.displacement, 1e-12);
        }
    }
    // It ends after a whole number of cycles, so nothing moves later.
    let points = response_spectrum(&record, 0.2, &[0.5], 0.0).unwrap();
    let w = TAU / 0.5;
    close(points[0].pseudo_acceleration, 4.0, 1e-5);
    close(points[0].velocity, 2.0 / w, 1e-6);
    close(points[0].acceleration, 4.0, 1e-5);

    // Undamped at resonance with a sine of n cycles: ω² u = a n π at the end.
    let sine: Vec<_> = (0..=4000)
        .map(|i| math::sin(TAU * f64::from(i) / 400.0))
        .collect();
    let points = response_spectrum(&sine, 0.01, &[4.0], 0.0).unwrap();
    close(points[0].pseudo_acceleration, 10.0 * PI, 1e-3 * 10.0 * PI);
    // A stiff oscillator follows the record, and a soft one stays still.
    let points = response_spectrum(&sine, 0.01, &[0.02, 4000.0], 0.02).unwrap();
    close(points[0].acceleration, 1.0, 1e-3);
    // ∫∫ sin over 40 s is 40·4/(2π) and the free motion later is slower.
    assert!(points[1].displacement > 25.0);

    assert!(response_spectrum(&sine, 0.01, &[-1.0], 0.0).is_err());
    assert!(response_spectrum(&sine, 0.01, &[1.0], 1.0).is_err());
    let wide = broaden(&[0.5, 1.0, 2.0], &[1.0, 5.0, 1.0], 0.15).unwrap();
    // 0.5 reaches 0.588, where the line is 1 + 4 · 0.176.
    close(wide[0], 1.0 + 8.0 * (0.5 / 0.85 - 0.5), 1e-12);
    assert_eq!(wide[1], 5.0);
}

fn table(cycles: &[Cycle]) -> Vec<(f64, f64, f64)> {
    let mut rows: Vec<_> = cycles.iter().map(|c| (c.range, c.mean, c.count)).collect();
    rows.sort_by(|a, b| a.partial_cmp(b).unwrap());
    rows
}

#[test]
fn rainflow_counts_the_published_series() {
    // https://www.mathworks.com/help/signal/ref/rainflow.html, both worked by hand there.
    let short = [-2.0, 1.0, -3.0, 5.0, -1.0, 3.0, -4.0, 4.0, -2.0];
    let expected = [
        (3.0, -0.5, 0.5),
        (4.0, -1.0, 0.5),
        (4.0, 1.0, 1.0),
        (6.0, 1.0, 0.5),
        (8.0, 0.0, 0.5),
        (8.0, 1.0, 0.5),
        (9.0, 0.5, 0.5),
    ];
    assert_eq!(table(&rainflow(&short).unwrap()), expected);
    let long = [
        -2.0, 1.0, -3.0, 5.0, -1.0, 3.0, -4.0, 4.0, -3.0, 1.0, -2.0, 3.0, 2.0, 6.0,
    ];
    let expected = [
        (1.0, 2.5, 1.0),
        (3.0, -0.5, 0.5),
        (3.0, -0.5, 1.0),
        (4.0, -1.0, 0.5),
        (4.0, 1.0, 1.0),
        (7.0, 0.5, 1.0),
        (8.0, 1.0, 0.5),
        (9.0, 0.5, 0.5),
        (10.0, 1.0, 0.5),
    ];
    let cycles = rainflow(&long).unwrap();
    assert_eq!(table(&cycles), expected);
    assert_eq!(cycles[2].ends, [4, 5]);

    // Repeated values and points along a ramp change nothing.
    let filled = [
        -2.0, -2.0, 0.0, 1.0, 1.0, -1.0, -3.0, 5.0, -1.0, 3.0, 3.0, -4.0, 4.0, -2.0,
    ];
    assert_eq!(reversals(&filled), [0, 3, 6, 7, 8, 9, 11, 12, 13]);
    assert_eq!(
        table(&rainflow(&filled).unwrap()),
        table(&rainflow(&short).unwrap())
    );
    assert!(rainflow(&[1.0, 1.0]).unwrap().is_empty());
    assert_eq!(rainflow(&[1.0, f64::NAN]).unwrap_err().code, "ENG-E-0008");
}

#[test]
fn miner_adds_the_damage_of_a_curve_of_two_slopes() {
    let points = vec![[200e6, 1e5], [100e6, 8e5], [50e6, 8e5 * 32.0]];
    let curve = SnCurve::new(points.clone(), BelowCurve::NoDamage).unwrap();
    // Slopes 3 and 5.
    close(curve.cycles(400e6).unwrap(), 1e5 / 8.0, 1e-6);
    close(curve.cycles(100e6).unwrap(), 8e5, 1e-6);
    close(
        curve.cycles(75e6).unwrap(),
        8e5 * math::powf(4.0 / 3.0, 5.0),
        1e-3,
    );
    close(curve.cycles(50e6).unwrap(), 256e5, 1e-3);
    assert_eq!(curve.cycles(49.9e6), None);
    let extended = SnCurve::new(points, BelowCurve::Extend).unwrap();
    close(extended.cycles(25e6).unwrap(), 256e5 * 32.0, 1.0);

    // Ranges of 60, 160, and 140 MPa.
    let cycles = rainflow(&[0.0, 160e6, 60e6, 120e6, 20e6]).unwrap();
    let ranges: Vec<_> = cycles.iter().map(|c| (c.range, c.count)).collect();
    assert_eq!(ranges, [(60e6, 1.0), (160e6, 0.5), (140e6, 0.5)]);
    let n = |r: f64, n: f64| n / curve.cycles(r).unwrap();
    let expected = n(60e6, 1.0) + n(160e6, 0.5) + n(140e6, 0.5);
    close(curve.damage(&cycles).unwrap(), expected, 1e-18);

    let power = SnCurve::power(90e6, 2e6, 3.0).unwrap();
    let equal = equivalent_range(&cycles, 3.0).unwrap();
    let damage = 2.0 / power.cycles(equal).unwrap();
    close(damage / power.damage(&cycles).unwrap(), 1.0, 1e-12);
    assert!(SnCurve::new(vec![[1.0, 1.0], [2.0, 2.0]], BelowCurve::Extend).is_err());
}
