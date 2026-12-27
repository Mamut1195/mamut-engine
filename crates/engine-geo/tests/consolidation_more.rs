//! Drains, lifts, goals and secondary compression, against closed forms and a published design.
use engine_core::math;
use engine_geo::consolidation::{
    band_diameter, ConsolidationLayer, ConsolidationOptions, ConsolidationProfile, DrainEnds,
    Drainage, Embankment, Goal, Lift, LoadPoint, Pattern, Secondary, Smear, VerticalDrains,
};
use engine_geo::{Parameter, Provenance};
use std::f64::consts::PI;

fn p(v: f64) -> Parameter {
    Parameter::new(v, Provenance::Measured)
}
/// `mv` of 0.001 1/kPa and `γw` of 10 kN/m³: `k = 0.01·cv`.
fn layer(thickness: f64, cv: f64, elements: usize) -> ConsolidationLayer {
    ConsolidationLayer {
        thickness_m: p(thickness),
        cv_m2_s: Some(p(cv)),
        mv_per_kpa: Some(p(0.001)),
        k_m_s: None,
        elements,
    }
}
fn soil(layers: Vec<ConsolidationLayer>, drainage: Drainage) -> ConsolidationProfile {
    ConsolidationProfile::new(layers, Some(p(10.0)), drainage).unwrap()
}
fn history(stress: f64, end: f64) -> [LoadPoint; 2] {
    [0.0, end].map(|time_s| LoadPoint {
        time_s,
        delta_stress_kpa: Some(p(stress)),
    })
}
fn drains(influence: f64, depth: f64) -> VerticalDrains {
    VerticalDrains {
        influence_m: influence,
        diameter_m: 0.05,
        depth_m: depth,
        smear: None,
        discharge_m3_s: None,
    }
}
fn lift(pressure: f64, placed_s: [f64; 2], removed_s: Option<[f64; 2]>) -> Lift {
    Lift {
        pressure_kpa: p(pressure),
        placed_s,
        removed_s,
        embankment: None,
    }
}
fn close(found: f64, expected: f64, tolerance: f64) {
    assert!(
        (found - expected).abs() <= tolerance * expected.abs().max(1e-9),
        "{found} != {expected}"
    );
}
/// `F(n)` of Barron, as printed in FHWA/RD-86/168.
fn barron(n: f64) -> f64 {
    n * n / (n * n - 1.0) * math::ln(n) - (3.0 * n * n - 1.0) / (4.0 * n * n)
}
/// Terzaghi's average degree, for a sudden load.
fn vertical(factor: f64) -> f64 {
    1.0 - (0..60)
        .map(|i| {
            let m = PI * (2 * i + 1) as f64 / 2.0;
            2.0 / (m * m) * math::exp(-m * m * factor)
        })
        .sum::<f64>()
}

/// FHWA/RD-86/168, appendix C: 60 ft of clay between drains, `cv = ch = 0.1 ft²/day`, drains of
/// 0.16 ft each 9.5 ft of influence. Page 92 has 689 days for the 89 % of the settlement.
#[test]
fn the_design_example_of_the_federal_manual() {
    let (ft, day) = (0.3048, 86400.0);
    let cv = 0.1 * ft * ft / day;
    let mut plan = drains(9.5 * ft, 60.0 * ft);
    plan.diameter_m = 0.16 * ft;
    let found = soil(vec![layer(60.0 * ft, cv, 60)], Drainage::Double)
        .with_drains(&plan, &[p(0.01 * cv)])
        .unwrap()
        .with_goals(vec![Goal::Degree(0.89)])
        .unwrap()
        .solve(
            &history(100.0, 800.0 * day),
            &[730.0 * day],
            ConsolidationOptions::new(2.0 * day),
        )
        .unwrap();
    close(found.goals[0].unwrap() / day, 689.0, 0.005);
    // Page 87: 32 % at 730 days without drains, so 1 − U = 0.68·(1 − Uh).
    let time = 730.0 * day;
    let radial = math::exp(-8.0 * cv * time / (9.5 * ft * 9.5 * ft * barron(9.5 / 0.16)));
    let own = vertical(cv * time / (30.0 * ft * 30.0 * ft));
    close(own, 0.32, 0.01);
    close(
        found.states[0].mean_degree.unwrap(),
        1.0 - (1.0 - own) * radial,
        2e-4,
    );
    // Page 85: 2.50, 2.35 and 2.20 of 2.5 ksf, read from a chart.
    let bank = Embankment {
        half_crest_m: 50.0 * ft,
        slope_m: 40.0 * ft,
        offset_m: 0.0,
    };
    for (depth, stress) in [(10.0, 2.50), (30.0, 2.35), (50.0, 2.20)] {
        close(2.5 * bank.influence(depth * ft), stress, 0.035);
    }
}

/// With hardly any vertical flow, a ramp of `q` in `T` leaves `u = q/(λT)·(1 − e^(−λt))`, and a
/// sudden load decays as `e^(−λt)`: the field is even, so only the time steps add error.
#[test]
fn ramps_and_steps_with_radial_flow_alone() {
    let plan = VerticalDrains {
        smear: Some(Smear {
            diameter_m: 0.15,
            permeability_ratio: 3.0,
        }),
        ..drains(1.5, 10.0)
    };
    let ch = 1e-7;
    let rate = 8.0 * ch / (1.5 * 1.5 * (barron(30.0) + 2.0 * math::ln(3f64)));
    let (ramp, sudden, end) = (0.8 / rate, 1.5 / rate, 3.0 / rate);
    let found = soil(vec![layer(10.0, 1e-16, 20)], Drainage::Top)
        .with_drains(&plan, &[p(0.01 * ch)])
        .unwrap()
        .with_lifts(vec![
            lift(60.0, [0.0, ramp], None),
            lift(40.0, [sudden, sudden], Some([2.0 / rate, 2.0 / rate])),
        ])
        .unwrap()
        .solve(
            &history(0.0, end),
            &[ramp, sudden, 1.9 / rate, end],
            ConsolidationOptions::new(0.005 / rate),
        )
        .unwrap();
    let first = 60.0 / 0.8 * (1.0 - math::exp(-0.8f64));
    let step = 40.0 * math::exp(-0.5f64) - 40.0;
    let expected = [
        first,
        first * math::exp(-0.7f64) + 40.0,
        first * math::exp(-1.1f64) + 40.0 * math::exp(-0.4f64),
        first * math::exp(-2.2f64) + step * math::exp(-1.0f64),
    ];
    for (state, expected) in found.states.iter().zip(expected) {
        let u = state.excess_pore_pressure_kpa[10];
        close(u, expected, 2e-5);
        // Ten metres with an mv of 0.001: 1 cm per kPa of effective stress, and at most what 100 kPa in the
        // element beside the surface, whose upper node drains, can add.
        let effective = state.lift_stress_kpa[10] - u;
        let more = state.settlement_m - 0.01 * effective;
        assert!(more.abs() < 0.0005 * 100.0, "{more}");
    }
    assert_eq!(found.states[1].lift_stress_kpa[10], 100.0);
    assert_eq!(found.states[3].lift_stress_kpa[10], 60.0);
}

/// Barron's equal strain with `qw`: the water in the drain runs up to its outlet through
/// `π(2L − z)z·kh/qw`, so its mean is `2πL²kh/(3qw)`, and half of the length with two outlets.
#[test]
fn a_drain_with_resistance() {
    let mut plan = drains(1.5, 12.0);
    plan.discharge_m3_s = Some(1e-6);
    let k = 2e-9;
    let mean = |ends| {
        (0..12000)
            .map(|i| plan.factor((i as f64 + 0.5) / 1000.0, k, ends).well)
            .sum::<f64>()
            / 12000.0
    };
    for (ends, length) in [
        (DrainEnds::Top, 12.0),
        (DrainEnds::Bottom, 12.0),
        (DrainEnds::Both, 6.0),
    ] {
        close(mean(ends), 2.0 * PI * length * length * k / 3e-6, 1e-6);
    }
    let at = |z, ends| plan.factor(z, k, ends).well;
    assert_eq!(at(2.0, DrainEnds::Top), at(10.0, DrainEnds::Bottom));
    assert_eq!(at(2.0, DrainEnds::Both), at(10.0, DrainEnds::Both));
    // Manuals: 1.05 and 1.13 times the spacing, and (a + b)/2 for a band.
    close(Pattern::Triangle.influence(1.0), 1.05, 1e-3);
    close(Pattern::Square.influence(1.0), 1.128, 1e-3);
    close(band_diameter(0.1, 0.004), 0.052, 1e-12);
}

/// Long strip: `(α + sin α)/π` under the centre; triangle: `(2/π)·atan(a/z)`; far away, a line load.
#[test]
fn stress_under_an_embankment() {
    let bank = |half_crest_m, slope_m, offset_m| Embankment {
        half_crest_m,
        slope_m,
        offset_m,
    };
    let angle = 2.0 * math::atan(1f64);
    close(
        bank(5.0, 0.0, 0.0).influence(5.0),
        (angle + math::sin(angle)) / PI,
        1e-14,
    );
    close(bank(0.0, 8.0, 0.0).influence(8.0), 0.5, 1e-14);
    close(
        bank(4.0, 1e-6, 3.0).influence(2.0),
        bank(4.0, 0.0, 3.0).influence(2.0),
        1e-6,
    );
    let (load, x, z) = (2.0 * 4.0 + 6.0, 300.0, 400.0f64);
    close(
        bank(4.0, 6.0, x).influence(z),
        2.0 * load * (z * z * z) / (PI * ((x * x + z * z) * (x * x + z * z))),
        1e-3,
    );
    assert_eq!(bank(4.0, 6.0, 7.0).influence(0.0), 0.5);
}

/// A preload: the surcharge goes when the final settlement is reached, and what is left is the
/// secondary one, 0.004·10 m for each tenfold time since the end of the primary.
#[test]
fn a_preload_and_what_comes_after() {
    let plan = drains(1.5, 10.0);
    let (ch, day) = (5e-8, 86400.0);
    let ground = || {
        soil(vec![layer(10.0, 2e-8, 20)], Drainage::Double)
            .with_drains(&plan, &[p(0.01 * ch)])
            .unwrap()
    };
    let options = ConsolidationOptions::new(2.0 * day);
    let steady = |t: f64| lift(50.0, [0.0, t], None);
    let final_settlement = 0.001 * 50.0 * 10.0;
    let trial = ground()
        .with_lifts(vec![
            steady(30.0 * day),
            lift(30.0, [0.0, 30.0 * day], None),
        ])
        .unwrap()
        .with_goals(vec![
            Goal::Settlement(final_settlement),
            Goal::EffectiveStress(50.0),
            Goal::Degree(0.999999),
        ])
        .unwrap()
        .solve(&history(0.0, 400.0 * day), &[400.0 * day], options)
        .unwrap();
    let off = trial.goals[0].unwrap();
    // The slowest point needs longer than the mean, and the last goal is not met.
    assert!(trial.goals[1].unwrap() > off && trial.goals[2].is_none());

    let (far, origin) = (4000.0 * day, 15.0 * day);
    let found = ground()
        .with_lifts(vec![
            steady(30.0 * day),
            lift(30.0, [0.0, 30.0 * day], Some([off, off])),
        ])
        .unwrap()
        .with_secondary(Secondary {
            ratios: vec![p(0.004)],
            origin_s: origin,
            primary_degree: 0.95,
        })
        .unwrap()
        .solve(&history(0.0, far), &[off, far], options)
        .unwrap();
    // Seen after the removal: the settlement is there, and the water is under less than nothing.
    close(found.states[0].settlement_m, final_settlement, 0.05);
    close(found.states[1].settlement_m, final_settlement, 1e-6);
    let ended = found.primary_end_s.unwrap();
    assert!(ended < off);
    close(
        found.states[1].secondary_m.unwrap(),
        0.04 * math::log10((far - origin) / (ended - origin)),
        1e-12,
    );
}

#[test]
fn what_cannot_be() {
    let ground = || {
        soil(
            vec![layer(5.0, 1e-7, 5), layer(5.0, 1e-7, 5)],
            Drainage::Top,
        )
    };
    let k = [p(1e-9), p(1e-9)];
    let code = |d: engine_geo::Diagnostic| d.code;
    let bad = [
        ground().with_drains(&drains(1.5, 4.5), &k).unwrap_err(),
        ground().with_drains(&drains(0.04, 5.0), &k).unwrap_err(),
        ground().with_drains(&drains(1.5, 11.0), &k).unwrap_err(),
        ground()
            .with_drains(&drains(1.5, 5.0), &k[..1])
            .unwrap_err(),
        ground()
            .with_lifts(vec![lift(10.0, [5.0, 6.0], Some([5.5, 7.0]))])
            .unwrap_err(),
        ground().with_goals(vec![Goal::Degree(1.0)]).unwrap_err(),
        ground()
            .with_lifts(vec![lift(10.0, [5.0, 20.0], None)])
            .unwrap()
            .solve(&history(0.0, 10.0), &[10.0], ConsolidationOptions::new(1.0))
            .unwrap_err(),
    ];
    for found in bad {
        assert_eq!(code(found), "ENG-E-0010");
    }
    // Drains that do not reach the only outlet have none.
    assert!(soil(vec![layer(5.0, 1e-7, 5)], Drainage::Bottom)
        .with_drains(&drains(1.5, 4.0), &k[..1])
        .is_err());
}
