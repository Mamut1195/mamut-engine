//! Capacity design against equilibrium by hand; see `provenance/ENG-SEC-007.md`.
use engine_design::capacity::{joint_shear, sway_shear, Hinge, Yielded};
use engine_design::section::{Bar, Concrete, Section, Shape, Steel, StrainLimits};

/// 0.3 by 0.6 m with 2000 mm² at −y and 1000 mm² at +y, all at 0.06 m from the faces.
fn hinge(factor: f64) -> Hinge {
    let bar = |y: f64, z: f64, area: f64| Bar { area, y, z };
    let bars = vec![
        bar(-0.24, -0.09, 1e-3),
        bar(-0.24, 0.09, 1e-3),
        bar(0.24, -0.09, 5e-4),
        bar(0.24, 0.09, 5e-4),
    ];
    let shape = Shape::rectangle(0.3, 0.6).unwrap();
    let section = Section::new(shape, Concrete::block(25e6, 0.8).unwrap())
        .with_bars(bars, Steel::elastic_plastic(200e9, 500e6).unwrap())
        .unwrap();
    let limits = StrainLimits {
        crushing: 0.0035,
        uniform: None,
        steel: None,
    };
    Hinge::new(section, limits, factor).unwrap()
}

/// Force of each chord and moment, with compression on the side of `compressed` bars, by
/// bisection of the depth of the neutral axis.
fn by_hand(tensioned: f64, compressed: f64, axial: f64) -> [f64; 3] {
    let stress = |strain: f64| (200e9 * strain).clamp(-500e6, 500e6);
    let state = |x: f64| {
        let near = stress(0.0035 * (x - 0.06) / x);
        // The block covers the whole bar at these depths.
        let freed = 25e6;
        let tension = tensioned * stress(0.0035 * (0.54 - x) / x);
        let block = 25e6 * 0.3 * 0.8 * x;
        let bars = compressed * (near - freed);
        let moment = tension * 0.24 + block * (0.3 - 0.4 * x) + bars * 0.24;
        [tension, block + bars, moment]
    };
    let (mut low, mut high) = (0.1, 0.54);
    for _ in 0..200 {
        let x = (low + high) / 2.0;
        let [tension, compression, _] = state(x);
        if tension - compression > axial {
            low = x;
        } else {
            high = x;
        }
    }
    state(low)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-8 * b.abs(), "{a} is not {b}");
}

#[test]
fn a_hinge_has_its_moment_and_chords() {
    // Positive Mz compresses the side of +y. An axial force moves both chords.
    let axial = -900e3;
    let up = hinge(1.0).at(axial, [0.0, 1.0]).unwrap().unwrap();
    let [tension, compression, moment] = by_hand(2e-3, 1e-3, axial);
    close(up.moment, moment);
    close(up.tension, tension);
    close(up.compression, compression);
    let down = hinge(1.2).at(axial, [0.0, -1.0]).unwrap().unwrap();
    let [tension, compression, moment] = by_hand(1e-3, 2e-3, axial);
    close(down.moment, 1.2 * moment);
    close(down.tension, 1.2 * tension);
    close(down.compression, 1.2 * compression);
    assert!(up.moment > 1.1 * moment);
    assert!(hinge(1.0).at(-1e8, [0.0, 1.0]).unwrap().is_none());
}

#[test]
fn shears_follow_equilibrium() {
    assert_eq!(sway_shear([300e3, 200e3], 5.0).unwrap(), 100e3);
    assert!(sway_shear([-1.0, 2.0], 5.0).is_err() && sway_shear([1.0, 2.0], 0.0).is_err());
    let side = |moment, tension, compression| Yielded {
        moment,
        tension,
        compression,
    };
    let beams = [side(300e3, 700e3, 650e3), side(200e3, 400e3, 450e3)];
    let joint = joint_shear(&beams, &[3.0, 4.0]).unwrap();
    // Half of each column: 1.5 + 2.0 m.
    close(joint.columns, 500e3 / 3.5);
    close(joint.total, 700e3 + 450e3 - 500e3 / 3.5);
    assert!(joint_shear(&beams, &[]).is_err());
}
