//! Bars of slabs against the normal moment in every direction; see `provenance/ENG-SEC-010.md`.
use engine_core::math;
use engine_core::Real;
use engine_design::section::{
    Bar, Concrete, Reduction, Section, SectionStrength, Shape, Steel, StrainLimits,
};
use engine_design::slab::{strip_utilization, Demand, FaceMoments, Mesh, Moments, StripStrength};

const PI: f64 = std::f64::consts::PI;

#[track_caller]
fn close(actual: f64, expected: f64) {
    let error = (actual - expected).abs();
    assert!(
        error <= 1e-9 * expected.abs().max(1.0),
        "{actual} is not {expected}"
    );
}

fn moments(x: f64, y: f64, xy: f64) -> Moments {
    Moments { x, y, xy }
}

/// Moment of the slab and of the bars across the direction at `angle`.
fn normal(m: Moments, bars: [f64; 2], angles: [f64; 2], angle: f64) -> [f64; 2] {
    let (s, c) = math::sin_cos(angle);
    let given = [0, 1].map(|i| {
        let along = math::cos(angles[i] - angle);
        bars[i] * along * along
    });
    [
        m.x * c * c + m.y * s * s + 2.0 * m.xy * s * c,
        given[0] + given[1],
    ]
}

/// Least margin of the bars over all the directions.
fn margin(m: Moments, bars: [f64; 2], angles: [f64; 2]) -> f64 {
    let step = |i: u32| {
        let [asked, given] = normal(m, bars, angles, PI * f64::from(i) / 720.0);
        given - asked
    };
    (0..720).map(step).fold(f64::INFINITY, f64::min)
}

#[test]
fn torsion_adds_to_both_directions() {
    let needed = |x, y, xy| Mesh::ORTHOGONAL.required(moments(x, y, xy)).unwrap();
    let both = needed(10.0, 5.0, -3.0);
    assert_eq!((both.positive, both.negative), ([13.0, 8.0], [0.0, 0.0]));
    // Torsion alone needs all the bars.
    let twist = needed(0.0, 0.0, 4.0);
    assert_eq!((twist.positive, twist.negative), ([4.0; 2], [4.0; 2]));
    // A moment of the other sign helps the torsion.
    let mixed = needed(10.0, -8.0, 3.0);
    assert_eq!(
        (mixed.positive, mixed.negative),
        ([11.125, 0.0], [0.0, 8.9])
    );
}

/// The bars cover every direction, and no pair with less sum does.
#[test]
fn bars_at_any_angle_take_the_least_steel() {
    for angles in [[0.0, PI / 2.0], [0.3, 1.4], [0.0, PI / 3.0], [-0.5, 2.0]] {
        let mesh = Mesh::new(angles).unwrap();
        for (x, y, xy) in [
            (10.0, 5.0, 3.0),
            (10.0, -8.0, 3.0),
            (-6.0, 7.0, -5.0),
            (2.0, 9.0, 0.0),
        ] {
            let m = moments(x, y, xy);
            let needed = mesh.required(m).unwrap();
            let other = moments(-x, -y, -xy);
            for (m, bars) in [(m, needed.positive), (other, needed.negative)] {
                let sum = bars[0] + bars[1];
                assert!(margin(m, bars, angles) > -1e-9, "{angles:?} {m:?} {bars:?}");
                for i in 0..=100 {
                    let first = 0.998 * sum * f64::from(i) / 100.0;
                    let fewer = [first, 0.998 * sum - first];
                    assert!(
                        sum == 0.0 || margin(m, fewer, angles) < 0.0,
                        "{fewer:?} is enough"
                    );
                }
            }
            // What it asks for resists exactly.
            let share = mesh.utilization(m, needed).unwrap();
            close(share.unwrap(), 1.0);
        }
    }
}

#[test]
fn some_bars_resist_up_to_the_first_direction_that_yields() {
    let face = |positive| FaceMoments {
        positive,
        negative: [1e3; 2],
    };
    let angles = [0.2, 1.5];
    let mesh = Mesh::new(angles).unwrap();
    let m = moments(10.0, 4.0, -6.0);
    let share = mesh.utilization(m, face([20.0, 9.0])).unwrap().unwrap();
    let scaled = |by: f64| moments(m.x * by, m.y * by, m.xy * by);
    assert!(margin(scaled(0.9999 / share), [20.0, 9.0], angles) > 0.0);
    assert!(margin(scaled(1.001 / share), [20.0, 9.0], angles) < 0.0);
    // Without torsion, the worst direction.
    let usage = |m, bars| Mesh::ORTHOGONAL.utilization(m, bars).unwrap();
    close(
        usage(moments(10.0, 4.0, 0.0), face([20.0, 5.0])).unwrap(),
        0.8,
    );
}

#[test]
fn a_face_without_bars_only_resists_what_does_not_stretch_it() {
    let usage = |x, y, xy, positive, negative| {
        let bars = FaceMoments { positive, negative };
        Mesh::ORTHOGONAL
            .utilization(moments(x, y, xy), bars)
            .unwrap()
    };
    let none = [0.0; 2];
    assert_eq!(usage(10.0, 5.0, 3.0, [26.0, 16.0], none), Some(0.5));
    assert_eq!(usage(0.0, 0.0, 0.0, none, none), Some(0.0));
    assert_eq!(usage(10.0, 5.0, 8.0, [50.0, 50.0], none), None);
    // One direction alone: 10 + 3²/8 over 22.25.
    assert_eq!(usage(10.0, -8.0, 3.0, [22.25, 0.0], [0.0, 89.0]), Some(0.5));
    assert_eq!(usage(10.0, 0.0, 3.0, [50.0, 0.0], [50.0; 2]), None);
}

#[test]
fn wrong_values_are_rejected() {
    assert!(Mesh::new([0.1, 0.1 + PI]).is_err());
    assert!(Mesh::new([0.0, f64::NAN]).is_err());
    let one = moments(1.0, 1.0, 0.0);
    assert!(Mesh::ORTHOGONAL
        .required(moments(f64::NAN, 0.0, 0.0))
        .is_err());
    let bars = FaceMoments {
        positive: [-1.0, 1.0],
        negative: [0.0; 2],
    };
    assert!(Mesh::ORTHOGONAL.utilization(one, bars).is_err());
}

/// A meter of slab 0.2 m thick with bars of 400 MPa, 0.06 m from mid depth, `below` and `above`.
fn strip(below: f64, above: f64) -> SectionStrength {
    let mut bars = vec![];
    for (area, z) in [(below, -0.06), (above, 0.06)] {
        if area > 0.0 {
            bars.push(Bar { area, y: 0.0, z });
        }
    }
    // A stiff steel, so that all of it yields.
    let steel = Steel::elastic_plastic(2e13, 4e8).unwrap();
    let concrete = Concrete::block(20e6, 0.8).unwrap();
    let shape = Shape::polygon(vec![[-0.5, -0.1], [0.5, -0.1], [0.5, 0.1], [-0.5, 0.1]]).unwrap();
    let section = Section::new(shape, concrete)
        .with_bars(bars, steel)
        .unwrap();
    let limits = StrainLimits {
        crushing: 0.003,
        uniform: None,
        steel: None,
    };
    SectionStrength::new(section, limits, Reduction::none()).unwrap()
}

/// Moment about mid depth with bars only below and an axial tension: the bars yield, and a
/// block of concrete under the top face takes what the tension leaves.
fn left(area: f64, tension: f64) -> f64 {
    let push = 4e8 * area - tension;
    4e8 * area * 0.06 + push * (0.1 - push / 20e6 / 2.0)
}

#[test]
fn tension_in_the_plane_takes_part_of_the_bars() {
    let single = StripStrength::new(&strip(1e-3, 0.0), true).unwrap();
    let whole = left(1e-3, 0.0);
    close(single.at(0.0).unwrap()[0] / whole, 1.0);
    // At a place of the table, and between two, where the line is just below the curve.
    close(single.at(2e5).unwrap()[0] / left(1e-3, 2e5), 1.0);
    let between = single.at(2.1e5).unwrap()[0] / left(1e-3, 2.1e5);
    assert!((0.999..1.0).contains(&between), "{between}");
    // Pulled at mid depth, bars below need a moment that stretches them: 0.06 of the force.
    let pulled = single.at(0.999 * 4e5).unwrap();
    assert!((pulled[1] / (-0.06 * 4e5) - 1.0).abs() < 0.01, "{pulled:?}");
    assert_eq!(single.at(4e5), None);
    assert_eq!(
        StripStrength::new(&strip(1e-3, 0.0), false)
            .unwrap()
            .at(1.0),
        None
    );

    let double = StripStrength::new(&strip(1e-3, 1e-3), true).unwrap();
    let mesh = Mesh::ORTHOGONAL;
    let share = |m: Moments, tension, strength: &StripStrength| {
        let demand = Demand {
            moments: m,
            tension,
        };
        mesh.utilization_with_tension(&demand, [strength; 2])
            .unwrap()
    };
    // Tension alone, in either direction: both layers yield.
    let none = moments(0.0, 0.0, 0.0);
    close(share(none, [4e5, 0.0], &double).unwrap(), 0.5 / 0.999);
    close(share(none, [1e5, 2e5], &double).unwrap(), 0.25 / 0.999);
    // The scale that reaches the strength does it with both forces, whatever side of 1 it is.
    for (moment, tension) in [(5e3, 3e4), (60e3, 2e5)] {
        let used = share(moments(moment, 0.0, 0.0), [tension, 0.0], &single).unwrap();
        close(single.at(tension / used).unwrap()[0] * used / moment, 1.0);
    }
    // Alone at mid depth, the concrete of the near face balances the bars: with C = T − N,
    // 0.06 T = C (0.1 − C / 40 MN/m). With the moment of the bars, all of them take tension.
    let alone = share(none, [1e5, 0.0], &single).unwrap();
    let push = 2e7 * (0.1 - math::sqrt(0.01 - 4.0 * 24e3 / 4e7));
    let exact = 1e5 / (4e5 - push);
    assert!((alone / exact - 1.0).abs() < 2e-3, "{alone} {exact}");
    let bent = share(moments(6e3, 0.0, 0.0), [1e5, 0.0], &single).unwrap();
    close(bent, 0.25 / 0.999);
    // Torsion stretches both faces, and the needs of each direction are enough.
    let demand = Demand {
        moments: moments(9e3, -4e3, 6e3),
        tension: [1.5e5, 4e4],
    };
    let needs = mesh.apart(demand.moments).unwrap();
    assert_eq!(needs.positive, [15e3, 2e3]);
    assert_eq!(needs.negative, [-3e3, 10e3]);
    let used = mesh
        .utilization_with_tension(&demand, [&double; 2])
        .unwrap()
        .unwrap();
    let apart = [0, 1].map(|i| {
        let faces = [needs.positive[i], needs.negative[i]];
        let share = strip_utilization(faces, demand.tension[i], &double);
        share.unwrap().unwrap()
    });
    assert!(
        used <= apart[0].max(apart[1]) && used > 0.3,
        "{used} {apart:?}"
    );
}

#[test]
fn the_plane_gives_its_shear_to_the_bars_and_no_credit_for_compression() {
    let mesh = Mesh::ORTHOGONAL;
    assert_eq!(mesh.tension([3.0, 1.0, -2.0]).unwrap(), [5.0, 3.0]);
    assert_eq!(mesh.tension([-8.0, 1.0, 2.0]).unwrap(), [0.0, 1.5]);
    assert_eq!(mesh.tension([-8.0, -1.0, 2.0]).unwrap(), [0.0, 0.0]);
    let strength = StripStrength::new(&strip(1e-3, 0.0), true).unwrap();
    let wrong = Demand {
        moments: moments(1.0, 0.0, 0.0),
        tension: [-1.0, 0.0],
    };
    assert_eq!(
        mesh.utilization_with_tension(&wrong, [&strength; 2])
            .unwrap_err()
            .code,
        "ENG-E-0010"
    );
    let error = strip_utilization([Real::NAN, 0.0], 0.0, &strength).unwrap_err();
    assert_eq!(error.code, "ENG-E-0008");
    assert_eq!(
        strip_utilization([-1.0, 0.0], 0.0, &strength).unwrap(),
        Some(0.0)
    );
}
