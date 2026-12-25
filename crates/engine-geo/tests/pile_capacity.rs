//! Axial capacity, neutral plane, blocks, equivalent footings, and uplift: the hand examples of
//! FHWA NHI-05-042, appendix F, uniform ground, and integration written here.
use engine_core::math;
use engine_geo::pile::block::{skempton, Block, SpreadLayer};
use engine_geo::pile::capacity::cpt::{Ground, Reading, Sounding};
use engine_geo::pile::capacity::*;
use engine_geo::pile::neutral_plane;
use engine_geo::pile::uplift::{Base, Cover};
use engine_geo::settlement::{Compressibility, Elastic, Preconsolidation, SoilLayer};
use engine_geo::{Layer, Parameter, Provenance, StratifiedProfile};

const SIDE: f64 = 0.356;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() <= tolerance * expected.abs().max(1e-9),
        "{actual} vs {expected}"
    );
}

fn code<T: std::fmt::Debug>(result: engine_core::EResult<T>) -> &'static str {
    result.unwrap_err().code
}

/// Three clays of the south abutment: thickness, su, adhesion, unit weight.
const CLAYS: [(f64, f64, f64, f64); 3] = [
    (5.5, 33e3, 33e3, 9.2e3),
    (9.5, 93e3, 85e3, 9.7e3),
    (2.5, 157e3, 67e3, 10.5e3),
];

fn clays(value: impl Fn(&(f64, f64, f64, f64)) -> f64) -> Vec<Friction> {
    let mut top = 0.0;
    CLAYS
        .iter()
        .map(|clay| {
            let depths = [top, top + clay.0];
            top += clay.0;
            Friction::uniform(depths, value(clay))
        })
        .collect()
}

#[test]
fn south_abutment_in_total_and_effective_stresses() {
    // F.2.4.1: Rs = 1648 kN, Rt = 182 kN, Qu = 1830 kN.
    let area = SIDE * SIDE;
    let pieces = CLAYS.iter().zip(clays(|_| 0.0)).map(|(clay, piece)| {
        total_stress::shaft(piece.depths, [clay.1; 2], clay.2 / clay.1).unwrap()
    });
    let shaft = Shaft::new(4.0 * SIDE, pieces.collect()).unwrap();
    let toe = area * total_stress::toe(159e3, 9.0).unwrap();
    let water = Some(Water {
        depth: 0.0,
        unit_weight: 9.8e3,
    });
    let weight = effective_weight(area, 17.5, 24e3, water).unwrap();
    close(24.0 * weight, 756e3, 1e-3); // F.5.4
    let pile = Capacity::new(&shaft, &shaft, toe, weight).unwrap();
    close(pile.shaft, 1648e3, 1e-3);
    close(pile.toe, 182e3, 5e-3);
    close(pile.compression + weight, 1830e3, 1e-3);
    close(pile.tension - weight, 1648e3, 1e-3);

    // F.2.4.2: Rs = 898 kN and Rt = 715 kN, with the stress at the middle of each layer.
    let betas = [(0.30, 44.0e3), (0.35, 115.4e3), (0.40, 174.6e3)];
    let mut pieces = Vec::new();
    for ((beta, stress), piece) in betas.into_iter().zip(clays(|_| 0.0)) {
        let [top, bottom] = piece.depths;
        let line = effective_stress::Overburden::new(vec![[top, stress], [bottom, stress]]);
        let line = line.unwrap();
        pieces.extend(effective_stress::shaft(&line, piece.depths, beta, None).unwrap());
    }
    let shaft = Shaft::new(4.0 * SIDE, pieces).unwrap();
    close(shaft.resistance(), 898e3, 1e-3);
    let toe = effective_stress::toe(187.7e3, 30.0, None).unwrap();
    close(area * toe, 715e3, 3e-3);
}

#[test]
fn north_abutment_with_meyerhof() {
    // F.2.1.1: Rs = 418 kN, qt = 6724 kPa, Rt = 854 kN (rounded there from 852 kN).
    use spt::*;
    let layers = [([0.0, 4.0], 8.0), ([4.0, 11.0], 14.0), ([11.0, 11.5], 34.0)];
    let pieces = layers.map(|(depths, blows)| {
        Friction::uniform(depths, meyerhof_shaft(blows, Displacement::Large).unwrap())
    });
    let shaft = Shaft::new(4.0 * SIDE, pieces.to_vec()).unwrap();
    close(shaft.resistance(), 418e3, 2e-3);
    let toe = |depth| meyerhof_toe(34.0, 14.0, depth, SIDE, Grain::Sand).unwrap();
    close(toe(0.5), 6724e3, 1e-4);
    close(toe(10.0 * SIDE), 13_600e3, 1e-12);
    close(toe(20.0), 13_600e3, 1e-12);
    // Under a stronger layer the toe never has more than its own ground.
    close(
        meyerhof_toe(10.0, 40.0, 30.0, SIDE, Grain::Silt).unwrap(),
        3e6,
        1e-12,
    );
    // Brown: 0.555 + 0.04·20 = 1.355 ksf and 3.55·50 ksf, with the count kept between 3 and 50.
    close(
        BrownLine::COMPRESSION.shaft(20.0).unwrap(),
        1.355 * 47_880.26,
        1e-6,
    );
    close(brown_toe(80.0).unwrap(), 177.5 * 47_880.26, 1e-6);
    close(
        BrownLine::TENSION.shaft(0.0).unwrap(),
        0.6348 * 47_880.26,
        1e-6,
    );
}

#[test]
fn overburden_limits_and_profile() {
    let measured = |value| Some(Parameter::new(value, Provenance::Measured));
    let profile = StratifiedProfile::new(
        vec![
            Layer::new(4.0, measured(17.0), measured(19.0)),
            Layer::new(8.0, measured(18.0), measured(20.0)),
        ],
        measured(2.0),
        measured(10.0),
    )
    .unwrap();
    let line =
        effective_stress::Overburden::from_profile(&profile, &[0.0, 2.0, 4.0, 12.0]).unwrap();
    // 34 kPa at 2 m, 52 at 4 m, 132 at 12 m.
    let beta = effective_stress::beta(0.8, 0.4).unwrap();
    close(beta, 0.8 * math::tan(0.4), 1e-15);
    let whole = effective_stress::shaft(&line, [1.0, 10.0], beta, None).unwrap();
    let area = (17.0 + 34.0) / 2.0 + (34.0 + 52.0) + (52.0 + 112.0) / 2.0 * 6.0;
    close(
        Shaft::new(1.0, whole).unwrap().resistance(),
        beta * area * 1e3,
        1e-12,
    );
    // A limit reached at 82 kPa, 7 m deep, and a constant stress below that depth, give the same.
    let limited = effective_stress::shaft(&line, [1.0, 10.0], beta, Some(beta * 82e3)).unwrap();
    let limited = Shaft::new(2.0, limited).unwrap();
    let area = 25.5 + 86.0 + (52.0 + 82.0) / 2.0 * 3.0 + 82.0 * 3.0;
    close(limited.resistance(), 2.0 * beta * area * 1e3, 1e-12);
    let critical = line.constant_below(7.0).unwrap();
    let same = effective_stress::shaft(&critical, [1.0, 10.0], beta, None).unwrap();
    close(
        Shaft::new(2.0, same).unwrap().resistance(),
        limited.resistance(),
        1e-12,
    );
    close(
        limited.above(5.5),
        2.0 * beta * 1e3 * (25.5 + 86.0 + (52.0 + 67.0) / 2.0 * 1.5),
        1e-12,
    );
    assert_eq!(code(line.at(12.1)), "ENG-E-0010");
    assert_eq!(
        code(Shaft::new(1.0, vec![Friction::uniform([1.0, 1.0], 1.0)])),
        "ENG-E-0010"
    );
    assert_eq!(code(total_stress::toe(f64::NAN, 9.0)), "ENG-E-0008");
}

/// Uneven readings of a cone with a strong layer in the middle.
fn sounding() -> Sounding {
    let reading = |i: u32| {
        let z = 0.23 * f64::from(i);
        let cone = 3e6 + 2.5e6 * math::sin(0.9 * z) + 0.3e6 * z;
        Reading {
            depth: z,
            cone,
            sleeve: 0.012 * cone,
            pore: 8e3 * z - 5e3,
        }
    };
    Sounding::new((0..80).map(reading).collect()).unwrap()
}

/// The same quantities from many thin slices of the straight lines between readings.
fn slices(top: f64, bottom: f64, n: u32, value: impl Fn(f64) -> f64) -> Vec<f64> {
    (0..n)
        .map(|i| value(top + (bottom - top) * (f64::from(i) + 0.5) / f64::from(n)))
        .collect()
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

#[test]
fn cone_methods_match_thin_slices() {
    let sounding = sounding();
    let line = |z: f64, value: &dyn Fn(f64) -> f64| {
        let i = (z / 0.23).floor();
        let (a, b) = (value(0.23 * i), value(0.23 * (i + 1.0)));
        a + (b - a) * (z / 0.23 - i)
    };
    let raw = |z: f64| 3e6 + 2.5e6 * math::sin(0.9 * z) + 0.3e6 * z;
    let cone = |z: f64| line(z, &raw);
    let effective = |z: f64| line(z, &|z| raw(z) - 0.8 * (8e3 * z - 5e3));
    let (toe, b) = (11.0, 0.5);

    let logs = slices(toe - 8.0 * b, toe + 4.0 * b, 60_000, |z| {
        math::ln(effective(z))
    });
    let expected = math::exp(mean(&logs)) / (3.0 * b);
    close(
        sounding.eslami_fellenius_toe(toe, b, 0.8, 8.0).unwrap(),
        expected,
        1e-7,
    );
    let shaft = sounding
        .eslami_fellenius_shaft([1.1, 7.7], 0.8, 0.025)
        .unwrap();
    let expected = 0.025 * 6.6 * mean(&slices(1.1, 7.7, 60_000, effective));
    close(Shaft::new(1.0, shaft).unwrap().resistance(), expected, 1e-7);

    let shaft = sounding
        .nottingham_schmertmann_shaft([1.0, 9.0], b, 0.7, Ground::Sand)
        .unwrap();
    let friction = |z: f64| 0.7 * 0.012 * cone(z);
    let expected = 0.5 * 3.0 * mean(&slices(1.0, 4.0, 60_000, friction))
        + 5.0 * mean(&slices(4.0, 9.0, 60_000, friction));
    close(Shaft::new(1.0, shaft).unwrap().resistance(), expected, 1e-7);

    // Three toes: with the cone falling, rising, and near its peak.
    for toe in [9.0, 13.0, 9.9] {
        let mut best = (f64::INFINITY, 0.0);
        for step in 0..=61 {
            let height = (0.7 + 0.05 * f64::from(step)) * b;
            let down = slices(toe, toe + height, 4000, cone);
            let mut least = f64::INFINITY;
            let up: Vec<f64> = down
                .iter()
                .rev()
                .map(|q| {
                    least = least.min(*q);
                    least
                })
                .collect();
            let both = 0.5 * (mean(&down) + mean(&up));
            if both < best.0 {
                best = (both, least);
            }
        }
        let mut least = best.1;
        let over: Vec<f64> = slices(toe - 8.0 * b, toe, 20_000, cone)
            .iter()
            .rev()
            .map(|q| {
                least = least.min(*q);
                least
            })
            .collect();
        let expected = 0.5 * (best.0 + mean(&over));
        close(
            sounding.nottingham_schmertmann_toe(toe, b).unwrap(),
            expected,
            2e-4,
        );
    }
    assert_eq!(
        code(sounding.nottingham_schmertmann_toe(17.5, b)),
        "ENG-E-0010"
    );
}

#[test]
fn neutral_plane_balances_both_sides() {
    // Uniform friction: Qd + τUz = Rt + τU(L − z).
    let shaft = Shaft::new(1.5, vec![Friction::uniform([0.0, 20.0], 40e3)]).unwrap();
    let plane = neutral_plane::find(&shaft, &shaft, 20.0, 300e3, 400e3).unwrap();
    close(plane.depth, (400.0 - 300.0 + 1200.0) / 120.0, 1e-12);
    close(plane.largest_force, 950e3, 1e-12);
    // Less toe raises it; a toe that holds everything takes it down to the toe.
    let higher = neutral_plane::find(&shaft, &shaft, 20.0, 300e3, 0.0).unwrap();
    assert!(higher.depth < plane.depth && higher.drag_force < plane.drag_force);
    let rock = neutral_plane::find(&shaft, &shaft, 20.0, 300e3, 9e6).unwrap();
    assert_eq!((rock.depth, rock.toe_force), (20.0, 1500e3));
    // Two layers, with less friction where the ground hangs than where it holds.
    let negative = Shaft::new(1.5, clays(|c| 0.5 * c.2)).unwrap();
    let positive = Shaft::new(1.5, clays(|c| c.2)).unwrap();
    let plane = neutral_plane::find(&negative, &positive, 17.5, 500e3, 182e3).unwrap();
    let held = 182e3 + positive.resistance() - positive.above(plane.depth);
    close(500e3 + negative.above(plane.depth), held, 1e-12);
    assert_eq!(
        code(neutral_plane::find(&shaft, &shaft, 20.0, 2e6, 400e3)),
        "ENG-E-0010"
    );
}

#[test]
fn block_of_the_south_abutment() {
    // F.2.4.1, step 8: sides 41 452 kN and 94 654 kN in all; 24 piles hold 43 920 kN.
    let block = Block {
        width: 3.36,
        length: 10.86,
        depth: 17.5,
    };
    let sides = block.sides(clays(|c| c.1)).unwrap();
    close(sides.resistance(), 41_452e3, 1e-4);
    let group = block.capacity(&sides, 162e3, 1830e3, 24, 1.0).unwrap();
    close(group.block, 94_654e3, 1e-4);
    close(group.governing, 43_920e3, 1e-12);
    close(skempton(4.0, 8.0, 2.0).unwrap(), 5.0 * 1.1 * 1.1, 1e-14);
    assert_eq!(skempton(1.0, 1.0, 10.0).unwrap(), 9.0);

    // F.5.4: ground 169.1 kPa over 36.49 m² less the piles, and their submerged weight.
    let cover = CLAYS.map(|c| Cover {
        thickness: c.0,
        unit_weight: c.3,
    });
    let piles = 24.0 * SIDE * SIDE;
    let foundation = 756e3 - 169.1e3 * piles;
    let base = Base::Rectangle([block.width, block.length]);
    let uplift = base.vertical_shear(&cover, &sides, foundation).unwrap();
    close(uplift.ground + uplift.foundation, 6412e3, 1e-3);
    close(uplift.friction, 41_452e3, 1e-4);
}

#[test]
fn settlement_of_the_south_abutment() {
    // F.3.4: footing of 9.20 × 16.70 m at 11.67 m, tables F-3 and F-4, 26.0 mm.
    let block = Block {
        width: 3.36,
        length: 10.86,
        depth: 17.5,
    };
    let footing = block.equivalent_footing(11.67, 0.25).unwrap();
    close(footing.width, 9.20, 1e-3);
    close(footing.length, 16.70, 1e-3);
    let load = 12_600e3;
    for (below, pressure) in [(0.0, 82.08), (1.08, 68.94), (4.08, 45.66), (11.58, 21.44)] {
        close(
            footing.spread_pressure(load, below, 0.5).unwrap(),
            pressure * 1e3,
            1.5e-3,
        );
    }
    let clay = |compression, recompression, void_ratio, past| Compressibility::Indices {
        compression,
        recompression,
        void_ratio,
        preconsolidation: Preconsolidation::Stress(past),
    };
    let second = clay(0.30, 0.030, 0.80, 200e3);
    let third = clay(0.20, 0.020, 0.54, 297e3);
    let layers = [
        (0.33, 130.80, second),
        (1.5, 139.63, second),
        (1.5, 154.18, second),
        (1.5, 169.33, third),
        (1.5, 185.08, third),
        (1.5, 200.83, third),
        (1.5, 216.58, third),
        (1.5, 232.33, third),
    ]
    .map(|(thickness, stress, compressibility)| SpreadLayer {
        thickness,
        initial_stress: stress * 1e3,
        compressibility,
    });
    let settlements = footing.settlement(load, &layers, 0.5).unwrap();
    for (found, table) in settlements.iter().zip([2.2, 8.5, 7.9, 2.0, 1.6, 1.3, 1.0]) {
        assert!((found * 1e3 - table).abs() < 0.11, "{found} vs {table} mm");
    }

    // The same footing in the settlement module: the load comes back, and the elastic settlement
    // of a deep uniform ground is that of the footing alone.
    let shape = footing.footing([1.0, -2.0], load).unwrap();
    close(shape.pressure * shape.area(), load, 1e-14);
    let measured = |value| Some(Parameter::new(value, Provenance::Measured));
    let ground = vec![Layer::new(100.0, measured(19.0), measured(19.0))];
    let profile = StratifiedProfile::new(ground, measured(0.0), measured(9.8)).unwrap();
    let elastic = Elastic {
        modulus: 30e6,
        poisson: 0.3,
    };
    let soil = vec![SoilLayer {
        thickness: 60.0,
        elastic,
        compressibility: None,
    }];
    let ground = engine_geo::settlement::Ground::new(soil, &profile, footing.depth).unwrap();
    let found = ground.settlement_at(&[shape], 1.0, -2.0).unwrap().total;
    let expected = shape.displacement_at(1.0, -2.0, 0.0, elastic).unwrap()
        - shape.displacement_at(1.0, -2.0, 60.0, elastic).unwrap();
    close(found, expected, 1e-12);
}

#[test]
fn uplift_cone_and_deep_base() {
    // Two layers against thin horizontal slices, and a cone of revolution in closed form.
    let cover = [
        Cover {
            thickness: 1.2,
            unit_weight: 17e3,
        },
        Cover {
            thickness: 1.8,
            unit_weight: 9e3,
        },
    ];
    let angle = 0.35;
    let weight = |area: &dyn Fn(f64) -> f64| {
        let part = |from: f64, to: f64| (to - from) * mean(&slices(from, to, 20_000, area));
        9e3 * part(0.0, 1.8) + 17e3 * part(1.8, 3.0)
    };
    let out = |z: f64| 2.0 * z * math::tan(angle);
    let expected = weight(&|z| (1.4 + out(z)) * (2.1 + out(z)));
    let found = Base::Rectangle([1.4, 2.1])
        .cone(&cover, angle, 30e3)
        .unwrap();
    close(found.ground, expected, 1e-8);
    close(found.total, expected + 30e3, 1e-8);
    let single = [Cover {
        thickness: 3.0,
        unit_weight: 18e3,
    }];
    let (r, top) = (0.7, 0.7 + 3.0 * math::tan(angle));
    let frustum = std::f64::consts::PI * (r * r + r * top + top * top);
    let circle = Base::Circle(1.4);
    close(
        circle.cone(&single, angle, 0.0).unwrap().ground,
        18e3 * frustum,
        1e-13,
    );
    // An angle of zero is the prism of the vertical shear method.
    let sides = Shaft::new(
        circle.perimeter(),
        vec![Friction::uniform([0.0, 3.0], 20e3)],
    )
    .unwrap();
    let prism = circle.vertical_shear(&single, &sides, 0.0).unwrap();
    close(
        prism.ground,
        circle.cone(&single, 0.0, 0.0).unwrap().ground,
        1e-15,
    );
    close(
        prism.friction,
        20e3 * 3.0 * 1.4 * std::f64::consts::PI,
        1e-14,
    );
    close(
        circle.bearing_above(0.25, 450e3).unwrap(),
        (circle.area() - 0.25) * 450e3,
        1e-14,
    );
    assert_eq!(code(circle.cone(&single, 1.6, 0.0)), "ENG-E-0010");
}
