//! Tests of soils against sums done apart from the published formulas, and exact lines.
use engine_core::math;
use engine_geo::soil_tests::classification::{aashto, proportions, unified, Grading, Limits};
use engine_geo::soil_tests::correlations::*;
use engine_geo::soil_tests::cpt::{Behaviour, Cone};
use engine_geo::soil_tests::laboratory::{direct_shear, triaxial, Oedometer};
use engine_geo::soil_tests::phases::{relative_density, Known};
use engine_geo::soil_tests::{spt, Estimate, Quantity};

fn close(found: f64, expected: f64, tolerance: f64) {
    assert!(
        (found - expected).abs() <= tolerance * expected.abs(),
        "{found} is not {expected}"
    );
}

const WATER: f64 = 9810.0;

#[test]
fn any_three_data_give_the_same_sample() {
    // w = 24 %, Gs = 2.7 and γ = 19.2 kN/m³: γd = γ/(1+w), e = Gs·γw/γd − 1, S = w·Gs/e.
    let given = Known {
        water_content: Some(0.24),
        specific_gravity: Some(2.7),
        unit_weight: Some(19.2e3),
        ..Known::default()
    };
    let all = given.solve(WATER).unwrap();
    let list = |k: &Known| {
        [
            k.water_content,
            k.specific_gravity,
            k.void_ratio,
            k.saturation,
            k.unit_weight,
            k.dry_unit_weight,
        ]
    };
    let full = list(&all.known).map(Option::unwrap);
    let hand = [
        0.24,
        2.7,
        0.71061875,
        0.9118813709883111,
        19.2e3,
        15483.870967741936,
    ];
    for (found, expected) in full.iter().zip(hand) {
        close(*found, expected, 1e-12);
    }
    close(all.saturated_unit_weight.unwrap(), 19559.10394265233, 1e-12);
    close(all.porosity.unwrap(), 0.41541620539351626, 1e-12);
    // Every set of three that decides the sample must come back to it, and the others be refused.
    let (mut solved, mut refused) = (0, 0);
    for mask in 0_u32..64 {
        if mask.count_ones() != 3 {
            continue;
        }
        let keep = |i: usize| (mask >> i & 1 == 1).then(|| full[i]);
        let some = Known {
            water_content: keep(0),
            specific_gravity: keep(1),
            void_ratio: keep(2),
            saturation: keep(3),
            unit_weight: keep(4),
            dry_unit_weight: keep(5),
        };
        match some.solve(WATER) {
            Ok(found) => {
                for (value, expected) in list(&found.known).iter().zip(full) {
                    close(value.unwrap(), expected, 1e-9);
                }
                solved += 1;
            }
            Err(error) => {
                assert_eq!(error.code, "ENG-E-0010");
                refused += 1;
            }
        }
    }
    assert_eq!((solved, refused), (18, 2));
    // 40 % of water do not fit in these voids.
    let wet = Known {
        water_content: Some(0.4),
        specific_gravity: Some(2.7),
        void_ratio: Some(0.7),
        ..Known::default()
    };
    assert!(wet
        .solve(WATER)
        .unwrap_err()
        .to_string()
        .contains("above 1"));
    close(relative_density(0.6, [0.45, 0.85]).unwrap(), 0.625, 1e-12);
}

/// Sieves of 75, 4.75, 2, 0.425 and 0.075 mm.
fn sieves(finer: [f64; 5]) -> Grading {
    let sizes = [75e-3, 4.75e-3, 2e-3, 0.425e-3, 75e-6];
    Grading::new(sizes.iter().zip(finer).map(|(s, f)| [*s, f]).collect()).unwrap()
}

#[test]
fn groups_follow_the_charts() {
    let limits = |liquid, plastic| Some(Limits { liquid, plastic });
    let fine = sieves([1.0, 1.0, 0.98, 0.95, 0.88]);
    let sandy = sieves([1.0, 0.98, 0.95, 0.85, 0.62]);
    let clayey = sieves([1.0, 0.9, 0.8, 0.55, 0.30]);
    let gravel = sieves([1.0, 0.45, 0.35, 0.25, 0.14]);
    for (grading, limits, organic, symbol, name, group) in [
        // PI 23 over 0.73·(45 − 20) = 18.25; index 21.4.
        (
            &fine,
            limits(0.45, 0.22),
            false,
            "CL",
            "lean clay",
            ("A-7-6", 21),
        ),
        // On the A line itself, 0.73·(60 − 20) = 29.2, and just under it; index 15.9 + 13.87.
        (
            &fine,
            limits(0.6, 0.308),
            false,
            "CH",
            "fat clay",
            ("A-7-5", 30),
        ),
        (
            &fine,
            limits(0.6, 0.309),
            false,
            "MH",
            "elastic silt",
            ("A-7-5", 30),
        ),
        (
            &fine,
            limits(0.6, 0.309),
            true,
            "OH",
            "organic silt",
            ("A-7-5", 30),
        ),
        // 36 % of sand and 2 % of gravel; index 5.46.
        (
            &sandy,
            limits(0.30, 0.17),
            false,
            "CL",
            "sandy lean clay",
            ("A-6", 5),
        ),
        (
            &sandy,
            limits(0.25, 0.19),
            false,
            "CL-ML",
            "sandy silty clay",
            ("A-4", 1),
        ),
        (&sandy, None, false, "ML", "sandy silt", ("A-4", 0)),
        (
            &clayey,
            limits(0.45, 0.25),
            false,
            "SC",
            "clayey sand",
            ("A-2-7", 2),
        ),
        (
            &clayey,
            limits(0.25, 0.19),
            false,
            "SC-SM",
            "silty, clayey sand",
            ("A-2-4", 0),
        ),
        (
            &gravel,
            None,
            false,
            "GM",
            "silty gravel with sand",
            ("A-1-a", 0),
        ),
    ] {
        let found = unified(grading, limits, organic).unwrap();
        assert_eq!((found.symbol.as_str(), found.name.as_str()), (symbol, name));
        let found = aashto(grading, limits).unwrap();
        assert_eq!((found.group, found.index), group, "{symbol}");
    }
}

#[test]
fn the_shape_of_the_grading_parts_the_clean_soils() {
    // Exact sizes at 10, 30 and 60 %: D10 = 0.1 mm, D30 = 1.2 mm, D60 = 10 mm.
    let points = |d: [f64; 3], fines: f64| {
        Grading::new(vec![
            [75e-6, fines],
            [d[0], 0.1],
            [d[1], 0.3],
            [d[2], 0.6],
            [75e-3, 1.0],
        ])
        .unwrap()
    };
    let gravel = points([0.1e-3, 1.2e-3, 10e-3], 0.06);
    let shape = proportions(&gravel).unwrap().shape.unwrap();
    close(shape.uniformity, 100.0, 1e-12);
    close(shape.curvature, 1.44, 1e-12);
    let found = unified(&gravel, None, false).unwrap();
    assert_eq!(found.symbol, "GW-GM");
    assert_eq!(found.name, "well graded gravel with silt and sand");
    // A uniform sand: D60/D10 = 2.
    let sand = points([0.2e-3, 0.3e-3, 0.4e-3], 0.02);
    let found = unified(&sand, None, false).unwrap();
    assert_eq!(found.symbol, "SP");
    // Without the 10 % size a clean soil has no group, and one with many fines does.
    let short = Grading::new(vec![[75e-6, 0.11], [1e-3, 0.5], [75e-3, 1.0]]).unwrap();
    assert!(unified(&short, None, false)
        .unwrap_err()
        .to_string()
        .contains("hydrometer"));
    // Cobbles are taken out: half of a soil over 75 mm leaves the rest as it was.
    let whole = Grading::new(vec![[75e-6, 0.3], [4.75e-3, 0.8], [75e-3, 1.0]]).unwrap();
    let half = Grading::new(vec![
        [75e-6, 0.15],
        [4.75e-3, 0.4],
        [75e-3, 0.5],
        [0.3, 1.0],
    ])
    .unwrap();
    let (a, b) = (proportions(&whole).unwrap(), proportions(&half).unwrap());
    close(b.gravel, a.gravel, 1e-12);
    close(b.fines, a.fines, 1e-12);
}

fn value(estimate: Estimate, quantity: Quantity) -> f64 {
    assert_eq!(estimate.quantity, quantity);
    estimate.value
}

#[test]
fn blows_give_what_their_authors_publish() {
    // From the tables of Skempton: 12 m of rods, and half way from 0.15 m to 0.2 m of borehole.
    assert_eq!(spt::rod_factor(12.0).unwrap(), 1.0);
    assert_eq!(spt::rod_factor(3.0).unwrap(), 0.8);
    close(spt::borehole_factor(0.175).unwrap(), 1.1, 1e-12);
    assert!(spt::rod_factor(31.0).is_err() && spt::borehole_factor(0.21).is_err());
    close(spt::liao_whitman(400e3), 0.5, 1e-14);
    assert_eq!(spt::liao_whitman(10e3), 1.7);
    let friction = hatanaka_uchida(18.0).unwrap();
    close(
        value(friction, Quantity::FrictionAngle).to_degrees(),
        36.64932431061393,
        1e-12,
    );
    assert_eq!(hatanaka_uchida(50.1).unwrap().in_range, Some(false));
    let deposit = Deposit {
        mean_size: 0.4e-3,
        age: 1000.0,
        overconsolidation: 2.0,
    };
    let density = kulhawy_mayne_blows(18.0, &deposit).unwrap();
    close(
        value(density, Quantity::RelativeDensity),
        0.5039413541651245,
        1e-12,
    );
    for (ground, expected) in [
        (Ground::Any, 176.42572578227535),
        (Ground::Clay, 167.4139960513062),
        (Ground::Sand, 149.5576796215873),
    ] {
        let wave = wair_blows(12.0, 90e3, ground).unwrap();
        close(value(wave, Quantity::ShearWaveVelocity), expected, 1e-12);
    }
}

#[test]
fn the_cone_gives_what_its_authors_publish() {
    let clay = Cone {
        tip: 0.9e6,
        sleeve: 22e3,
        pore: Some(0.36e6),
        area_ratio: 0.8,
        total_stress: 150e3,
        effective_stress: 80e3,
    };
    let c = clay.normalized().unwrap();
    close(c.total_tip, 972e3, 1e-14);
    close(c.index, 2.9592668713255983, 1e-12);
    assert_eq!(c.exponent, 1.0);
    assert_eq!(c.behaviour(), Behaviour::Clay);
    let sand = Cone {
        tip: 12e6,
        sleeve: 60e3,
        pore: Some(100e3),
        area_ratio: 0.8,
        total_stress: 180e3,
        effective_stress: 110e3,
    };
    let s = sand.normalized().unwrap();
    close(s.exponent, 0.5504600086038639, 1e-10);
    close(s.tip, 112.34834638009329, 1e-10);
    assert_eq!(s.behaviour(), Behaviour::Sand);
    let degrees = f64::to_degrees;
    let all = [
        (
            degrees(robertson_campanella(&s, 110e3).unwrap().value),
            40.985668275709344,
        ),
        (
            degrees(kulhawy_mayne_friction(&s).unwrap().value),
            40.15623353014425,
        ),
        (
            degrees(robertson_friction(&s, 33_f64.to_radians()).unwrap().value),
            38.83017826290802,
        ),
        (
            degrees(mayne_friction(&c, 80e3).unwrap().value),
            36.052616733156256,
        ),
        (cone_factor(&c, 14.0).unwrap().value, 58714.28571428572),
        (robertson_strength(&c).unwrap().value, 60921.12725296327),
        (mayne_peuchen(&c).unwrap().value, 58113.96170752863),
        (
            kulhawy_mayne_preconsolidation(&c, 80e3).unwrap().value,
            271260.0,
        ),
        (robertson_yield(&c, 80e3).unwrap().value, 271260.0),
        (
            robertson_yield(&s, 110e3).unwrap().value,
            1089540.4987061997,
        ),
        (robertson_density(&s).unwrap().value, 0.5760819010519964),
        (
            robertson_cabal(&s, 60e3, 2.7, WATER).unwrap().value,
            19023.58549160909,
        ),
        (robertson_constrained(&c, 80e3).unwrap().value, 8446050.0),
        (
            robertson_constrained(&s, 110e3).unwrap().value,
            91049165.20526658,
        ),
        (robertson_young(&s).unwrap().value, 72645610.53611694),
        (robertson_velocity(&s).unwrap().value, 220.0690960223129),
        (mayne_velocity(60e3).unwrap().value, 229.74436854557686),
        (robertson_blows(&s).unwrap().value, 26.93632138180134),
    ];
    for (found, expected) in all {
        close(found, expected, 1e-10);
    }
    // A correlation of sands asked of a clay answers, and says so.
    assert_eq!(kulhawy_mayne_friction(&c).unwrap().in_range, Some(false));
    assert_eq!(robertson_strength(&c).unwrap().in_range, Some(true));
    let blind = Cone { pore: None, ..clay }.normalized().unwrap();
    assert!(mayne_peuchen(&blind)
        .unwrap_err()
        .to_string()
        .contains("pore pressure"));
}

#[test]
fn samples_and_waves_give_what_their_authors_publish() {
    for (found, expected) in [
        (tiwari_ajmera(0.28).unwrap().value, 0.392),
        (
            sorensen_okkels(0.28, Bound::Mean)
                .unwrap()
                .value
                .to_degrees(),
            28.528419686577806,
        ),
        (
            sorensen_okkels(0.28, Bound::Low)
                .unwrap()
                .value
                .to_degrees(),
            23.081261655235586,
        ),
        (jamiolkowski(80e3, 3.0).unwrap().value, 44311.33420916474),
        // The exponent 0.228 is on the straight line from 0.18 to 0.30.
        (
            hardin(60e3, 0.9, 2.0, 0.28).unwrap().value,
            65399041.62008392,
        ),
        (dickenson(180.0).unwrap().value, 76058.31008943237),
    ] {
        close(found, expected, 1e-11);
    }
    assert!(jamiolkowski(80e3, 0.9).is_err());
}

#[test]
fn an_oedometer_gives_back_the_soil_it_was_made_with() {
    // Two exact lines with Cr = 0.05 and Cc = 0.4 that meet at 160 kPa with e = 0.95.
    let line = |index: f64, stress: f64| [stress, 0.95 - index * math::log10(stress / 160e3)];
    let flat = [12.5e3, 25e3, 50e3, 100e3].map(|s| line(0.05, s));
    let virgin = [400e3, 800e3, 1600e3].map(|s| line(0.4, s));
    let test = Oedometer {
        recompression: &flat,
        compression: &virgin,
        swelling: &[[1600e3, 0.55], [160e3, 0.62]],
    };
    let found = test.solve().unwrap();
    close(found.recompression.index, 0.05, 1e-10);
    close(found.compression.index, 0.4, 1e-10);
    close(found.swelling.unwrap().index, 0.07, 1e-10);
    close(found.preconsolidation, 160e3, 1e-9);
    close(found.compression.fit, 1.0, 1e-12);
    let same = Oedometer {
        compression: &flat,
        ..test
    };
    assert!(same
        .solve()
        .unwrap_err()
        .to_string()
        .contains("not steeper"));
}

#[test]
fn shear_tests_give_the_line_of_least_squares() {
    // σ = 100, 200, 300 and τ = 70, 104, 141 kPa: slope (141 − 70)/200 = 0.355, mean 105, and
    // cohesion 105 − 0.355·200 = 34 kPa.
    let shear = [[100e3, 70e3], [200e3, 104e3], [300e3, 141e3]];
    let found = direct_shear(&shear, false).unwrap();
    close(found.cohesion, 34e3, 1e-12);
    close(math::tan(found.friction_angle), 0.355, 1e-12);
    // Without cohesion, Σστ/Σσ² = 70 100/140 000.
    let found = direct_shear(&shear, true).unwrap();
    assert_eq!(found.cohesion, 0.0);
    close(math::tan(found.friction_angle), 70.1 / 140.0, 1e-12);
    // Exact circles of c = 12 kPa and φ = 28°: σ1 = σ3·Kp + 2c·√Kp.
    let half = math::tan((45.0_f64 + 14.0).to_radians());
    let circles = [50e3, 100e3, 200e3].map(|s| [s, s * half * half + 24e3 * half]);
    let found = triaxial(&circles, false).unwrap();
    close(found.cohesion, 12e3, 1e-9);
    close(found.friction_angle.to_degrees(), 28.0, 1e-11);
    close(found.fit, 1.0, 1e-12);
    let bent = [[100e3, 40e3], [200e3, 100e3]];
    assert!(direct_shear(&bent, false)
        .unwrap_err()
        .to_string()
        .contains("negative cohesion"));
}
