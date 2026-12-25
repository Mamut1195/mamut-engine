//! Liquefaction against published case histories and hand calculations.
use engine_core::EResult;
use engine_geo::liquefaction::*;

fn close(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance * expected.abs(),
        "{value} instead of {expected}"
    );
}

/// Depth, stresses in kPa, acceleration and magnitude.
fn demand(depth: f64, total: f64, effective: f64, acceleration: f64, magnitude: f64) -> Demand {
    Demand {
        depth,
        total_stress: total * 1e3,
        effective_stress: effective * 1e3,
        acceleration,
        magnitude,
        reduction: None,
    }
}

const FACTORS: YoudFactors = YoudFactors {
    magnitude: MagnitudeScaling::Idriss,
    overburden_exponent: 0.75,
};

/// Table 3.1 of Boulanger and Idriss (2014). It prints the stresses rounded to 1 kPa, which moves
/// the ratio of 54 to 40 kPa up to 2.2 %.
#[test]
fn boulanger_idriss_case_histories() -> EResult<()> {
    let at = |z, total, effective, a, m| demand(z, total, effective, a, m);
    // Demand, qcN, fines; qc1N, qc1Ncs, rd, CSR, Kσ, MSF and CSR over both factors.
    let cases = [
        (
            at(4.4, 82.0, 49.0, 0.162, 7.6),
            (39.8, 0.03),
            [61.2, 61.2, 0.97, 0.170, 1.06, 1.00, 0.161],
        ),
        (
            at(3.0, 54.0, 40.0, 0.300, 7.0),
            (14.6, 0.60),
            [24.4, 80.0, 0.97, 0.261, 1.09, 1.03, 0.233],
        ),
        (
            at(3.4, 59.0, 55.0, 0.640, 7.6),
            (42.0, 0.41),
            [55.9, 112.2, 0.98, 0.437, 1.07, 0.99, 0.412],
        ),
    ];
    for (demand, (tip, fines), expected) in cases {
        let r = boulanger_idriss_cpt(&demand, tip * 100e3, fines)?;
        let both = r.magnitude_factor * r.overburden_factor;
        let values = [
            r.normalized,
            r.clean_sand,
            r.reduction,
            r.stress_ratio,
            r.overburden_factor,
            r.magnitude_factor,
            r.stress_ratio / both,
        ];
        for (i, (value, expected)) in values.into_iter().zip(expected).enumerate() {
            close(
                value,
                expected,
                if i == 3 || i == 6 { 0.022 } else { 0.013 },
            );
        }
        assert!(r.factor().is_some_and(|f| f < 1.0), "{r:?}"); // all three liquefied
    }
    Ok(())
}

/// Hand calculations, with stresses over 100 kPa and other magnitudes.
#[test]
fn boulanger_idriss_by_hand() -> EResult<()> {
    let r = boulanger_idriss_spt(&demand(10.5, 200.0, 150.0, 0.25, 6.5), 12.0, 0.15)?;
    close(r.normalized, 9.771196467977536, 1e-9);
    close(r.clean_sand, 13.032685840409048, 1e-9);
    assert!(matches!(r.resistance, Resistance::Ratio(c) if (c - 0.14762640486).abs() < 1e-10));
    let deep = Demand {
        reduction: Some(0.6),
        ..demand(25.0, 450.0, 300.0, 0.3, 6.0)
    };
    let r = boulanger_idriss_cpt(&deep, 15e6, 0.12)?;
    close(r.normalized, 86.70474355007185, 1e-9);
    close(r.clean_sand, 99.6523379389787, 1e-9);
    close(r.factor().unwrap(), 0.796782916341725, 1e-9);
    // Below 20 m the reduction must be given.
    let missing = Demand {
        reduction: None,
        ..deep
    };
    assert!(boulanger_idriss_cpt(&missing, 15e6, 0.12).is_err());
    Ok(())
}

/// Table E.2 of Andrus et al. (2003): Treasure Island, crosshole test. Its total stress of the
/// second row is a misprint, so only the first and the third are used.
#[test]
fn andrus_stokoe_treasure_island() -> EResult<()> {
    for (z, total, effective, velocity, csr, expected) in [
        (4.57, 84.0, 52.7, 134.0, 0.13, 158.0),
        (6.40, 118.5, 69.2, 144.0, 0.14, 158.0),
    ] {
        let wave = ShearWave {
            velocity,
            fines: 0.24,
            cementation: 1.0,
        };
        let demand = demand(z, total, effective, 0.13, 7.0);
        let r = andrus_stokoe(&demand, &wave, MagnitudeScaling::AndrusStokoe)?;
        close(r.normalized, expected, 0.005);
        assert!((r.stress_ratio - csr).abs() < 0.005);
    }
    // By hand, 20 % of fines: limit velocity 207.5 m/s.
    let wave = |velocity| ShearWave {
        velocity,
        fines: 0.20,
        cementation: 1.0,
    };
    let point = demand(5.0, 90.0, 60.0, 0.2, 7.0);
    let run = |v| andrus_stokoe(&point, &wave(v), MagnitudeScaling::AndrusStokoe);
    close(run(160.0)?.factor().unwrap(), 1.1258015587545347, 1e-9);
    let limit = 207.5 / run(1.0)?.normalized;
    assert!(run(limit * 0.9999)?.factor().unwrap() > 100.0);
    assert_eq!(run(limit * 1.0001)?.resistance, Resistance::Dense);
    Ok(())
}

#[test]
fn youd_by_hand() -> EResult<()> {
    let point = demand(10.5, 200.0, 150.0, 0.25, 6.5);
    let r = youd_spt(&point, 12.0, 0.15, &FACTORS)?;
    close(r.clean_sand, 12.767352094894935, 1e-9);
    close(r.factor().unwrap(), 0.9309574187402664, 1e-9);
    let upper = YoudFactors {
        magnitude: MagnitudeScaling::AndrusStokoe,
        ..FACTORS
    };
    let r = youd_spt(&point, 12.0, 0.15, &upper)?;
    close(r.factor().unwrap(), 1.035323572924583, 1e-9);

    // Silty sand, exponent 0.5, and sandy silt, whose index is over 2.6 only with 0.5: 0.7.
    let point = demand(5.0, 90.0, 60.0, 0.2, 7.0);
    for (tip, sleeve, expected) in [
        (
            4000e3,
            60e3,
            [51.63977794943223, 94.0412066330758, 1.0007088834685747],
        ),
        (
            1400e3,
            17e3,
            [20.018068010362214, 63.042757493585434, 0.6569917150628275],
        ),
    ] {
        let r = youd_cpt(&point, tip, sleeve, &FACTORS)?;
        close(r.normalized, expected[0], 1e-9);
        close(r.clean_sand, expected[1], 1e-9);
        close(r.factor().unwrap(), expected[2], 1e-9);
        assert_eq!(r.overburden_factor, 1.0);
    }
    let clay = youd_cpt(&point, 800e3, 30e3, &FACTORS)?;
    assert_eq!((clay.resistance, clay.factor()), (Resistance::Clay, None));
    Ok(())
}

/// Both sides of each change of formula: the curves are continuous, and end where they must.
#[test]
fn youd_limits() -> EResult<()> {
    let point = demand(5.0, 100.0, 100.0, 0.2, 7.5);
    let ratio = |a: Assessment| match a.resistance {
        Resistance::Ratio(r) => r,
        other => panic!("{other:?}"),
    };
    let spt = |n, fines| youd_spt(&point, n, fines, &FACTORS);
    assert!(ratio(spt(29.999, 0.0)?) > 0.45);
    assert_eq!(spt(30.0, 0.0)?.resistance, Resistance::Dense);
    for fines in [0.05, 0.35] {
        let (a, b) = (spt(15.0, fines - 1e-9)?, spt(15.0, fines + 1e-9)?);
        close(a.clean_sand, b.clean_sand, 0.005);
    }
    // Clean sand under a tiny friction: Kc = 1, so the tip is the abscissa.
    let cpt = |q: f64| youd_cpt(&point, q * 100e3, 50.0 * q, &FACTORS);
    assert_eq!(cpt(159.9)?.clean_sand, cpt(159.9)?.normalized);
    assert_eq!(cpt(160.1)?.resistance, Resistance::Dense);
    close(
        ratio(cpt(159.9)?),
        0.08 + 93.0 * 0.1599 * 0.1599 * 0.1599,
        2e-3,
    );
    let shallow = demand(9.15, 100.0, 100.0, 0.2, 7.5);
    let deeper = Demand {
        depth: 9.1501,
        ..shallow
    };
    let run = |d: Demand| youd_spt(&d, 10.0, 0.0, &FACTORS);
    close(run(shallow)?.reduction, run(deeper)?.reduction, 2e-3);
    let deep = |depth| Demand { depth, ..shallow };
    assert!(run(deep(23.0))?.reduction > 0.5);
    assert!(run(deep(23.1)).is_err());
    Ok(())
}

#[test]
fn potential_index_of_iwasaki() -> EResult<()> {
    let layer = |top, bottom, factor| PotentialLayer {
        top,
        bottom,
        factor,
    };
    close(
        potential_index(&[layer(0.0, 30.0, Some(0.4))])?,
        60.0,
        1e-12,
    );
    // 0.3·∫₂⁵(10 − z/2) + 0.8·∫₁₈²⁰: 0.3·24.75 + 0.8·1.
    let layers = [
        layer(0.0, 2.0, None),
        layer(2.0, 5.0, Some(0.7)),
        layer(5.0, 18.0, Some(1.0)),
        layer(18.0, 21.0, Some(0.2)),
    ];
    close(potential_index(&layers)?, 0.3 * 24.75 + 0.8, 1e-12);
    assert!(potential_index(&[layers[1], layers[0]]).is_err());
    assert!(potential_index(&[layer(0.0, 1.0, Some(0.0))]).is_err());
    Ok(())
}

#[test]
fn reconsolidation_by_hand() -> EResult<()> {
    let cases = [
        (
            Density::Blows(16.0),
            1.1,
            0.023381443298969073,
            0.008015745496921325,
        ),
        (
            Density::Blows(16.0),
            0.5,
            0.24693515077411304,
            0.02742600752033046,
        ),
        (
            Density::Cone(110.0),
            1.1,
            0.02353155009861612,
            0.008563794029004987,
        ),
        (
            Density::Cone(110.0),
            0.5,
            0.2461417824767594,
            0.029114253818777948,
        ),
        (
            Density::Velocity(190.0),
            1.1,
            0.02516388375130543,
            0.007650435280787615,
        ),
        (Density::Velocity(190.0), 0.3, f64::NAN, 0.02432195397625212),
    ];
    let layers = cases.map(|(density, factor, ..)| SandLayer {
        thickness: 2.5,
        density,
        factor: Some(factor),
    });
    let result = reconsolidation(&layers)?;
    let mut total = 0.0;
    for (strain, (.., shear, volume)) in result.strains.iter().zip(cases) {
        match strain.shear {
            Some(s) => close(s, shear, 1e-9),
            None => assert!(shear.is_nan()),
        }
        close(strain.volume, volume, 1e-9);
        total += 2.5 * volume;
    }
    close(result.total, total, 1e-12);
    // Nothing from a factor of 2 up, nor in sand that does not liquefy.
    for factor in [Some(2.0), None] {
        let none = reconsolidation(&[SandLayer {
            factor,
            ..layers[0]
        }])?;
        assert_eq!(none.total, 0.0);
    }
    Ok(())
}

/// Percentages, clays under their own weight and stresses that cannot be are errors, and any
/// other data gives finite results.
#[test]
fn data_out_of_range() -> EResult<()> {
    let point = demand(5.0, 90.0, 60.0, 0.2, 7.0);
    assert!(youd_spt(&point, 10.0, 15.0, &FACTORS).is_err());
    assert!(youd_cpt(&point, 80e3, 1e3, &FACTORS).is_err());
    let floating = demand(5.0, 50.0, 60.0, 0.2, 7.0);
    assert!(boulanger_idriss_spt(&floating, 10.0, 0.0).is_err());
    let wrong = demand(5.0, 90.0, f64::NAN, 0.2, 7.0);
    let error = boulanger_idriss_spt(&wrong, 10.0, 0.0).unwrap_err();
    assert!(format!("{error}").contains("ENG-E-0008"), "{error}");
    for (blows, tip) in [(0.0, 1.0), (500.0, 1e9)] {
        for fines in [0.0, 1.0] {
            let spt = boulanger_idriss_spt(&point, blows, fines)?;
            let cpt = boulanger_idriss_cpt(&point, tip, fines)?;
            for f in [spt.factor(), cpt.factor()] {
                assert!(f.is_some_and(|f| f.is_finite() && f > 0.0));
            }
        }
    }
    Ok(())
}
