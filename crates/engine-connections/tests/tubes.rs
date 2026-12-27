//! Joints of rectangular tubes by hand; see `provenance/ENG-CNX-003.md`.
use engine_connections::shear::through_plate;
use engine_connections::tube_joint::{
    effective_width, uneven_branch, ChordEffect, FaceFit, Perimeter,
};
use engine_connections::yield_line::{GapFace, TubeFace};
use engine_core::math;

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() <= tolerance * b.abs(), "{a} is not {b}");
}

#[test]
fn a_soft_face_leaves_walls_without_work() {
    // 10·(8/200)·1.2·100 = 48 mm.
    near(
        effective_width(0.1, [0.008, 0.2], 10.0, 1.2).unwrap(),
        0.048,
        1e-12,
    );
    near(
        effective_width(0.1, [0.02, 0.2], 10.0, 1.2).unwrap(),
        0.1,
        1e-12,
    );
    let half = Perimeter {
        size: [0.1, 0.15],
        effective: 0.048,
        full_sides: 1,
    };
    near(half.length().unwrap(), 0.3 + 0.1 + 0.048, 1e-12);
    let strength = uneven_branch(&half, 0.005, 300e6).unwrap();
    near(strength, 300e6 * 0.005 * (0.448 - 0.02), 1e-12);
    // Whole: a line around a rectangle, by its section moduli.
    let whole = Perimeter {
        size: [0.1, 0.15],
        effective: 0.1,
        full_sides: 0,
    };
    let along = 0.1 * 0.15 + 0.15 * 0.15 / 3.0;
    let across = 0.1 * 0.15 + 0.1 * 0.1 / 3.0;
    let peak = whole.peak(-90e3, [2e3, -1e3]).unwrap();
    near(peak, 90e3 / 0.5 + 2e3 / along + 1e3 / across, 1e-12);
    // A plate along the tube is two lines.
    let plate = Perimeter {
        size: [0.0, 0.3],
        effective: 0.0,
        full_sides: 0,
    };
    near(
        plate.peak(0.0, [6e3, 0.0]).unwrap(),
        6e3 * 3.0 / 0.09,
        1e-12,
    );
    assert!(plate.peak(0.0, [0.0, 1.0]).is_err());
}

#[test]
fn the_chord_takes_part_of_its_face() {
    let effect = ChordEffect {
        constant: 1.3,
        linear: 0.4,
        square: 0.0,
        exponent: 1.0,
        over_width: true,
        free_in_tension: true,
    };
    near(
        effect.factor(-0.8, 0.5).unwrap(),
        1.3 - 0.4 * 0.8 / 0.5,
        1e-12,
    );
    near(effect.factor(-0.2, 0.5).unwrap(), 1.0, 1e-12);
    near(effect.factor(0.9, 0.5).unwrap(), 1.0, 1e-12);
    let power = ChordEffect {
        constant: 1.0,
        linear: 0.0,
        square: 1.0,
        exponent: 0.5,
        over_width: false,
        free_in_tension: false,
    };
    near(power.factor(0.6, 0.5).unwrap(), 0.8, 1e-12);
    assert!(power.factor(-1.0, 0.5).is_err());
    let fit = FaceFit {
        coefficient: 9.0,
        width_exponent: 1.0,
        slenderness_exponent: 0.5,
    };
    // γ = 200/16 = 12.5.
    let by_hand = 9.0 * 0.6 * math::sqrt(12.5) * 350e6 * 64e-6;
    near(
        fit.strength(0.6, [0.2, 0.008], 350e6).unwrap(),
        by_hand,
        1e-12,
    );
}

fn alone(across: f64, along: f64) -> f64 {
    let face = TubeFace {
        width: 0.2,
        patch: [across, along],
        offset: 0.0,
    };
    face.force().unwrap().work
}

#[test]
fn two_branches_share_the_face_between_them() {
    let joint = |gap: f64| GapFace {
        width: 0.2,
        patches: [[0.1, 0.12], [0.08, 0.15]],
        gap,
    };
    let factor = |gap, forces| joint(gap).load_factor(forces, 1.0).unwrap().unwrap();
    // Far away, each one is alone.
    let (one, two) = (alone(0.1, 0.12), alone(0.08, 0.15));
    near(factor(2.0, [1.0, 0.0]), one, 1e-4);
    near(factor(2.0, [0.0, -1.0]), two, 1e-4);
    near(factor(2.0, [1.0, -1.0]), one.min(two), 1e-4);
    // Side by side and in the same direction, they are one longer branch.
    let same = GapFace {
        width: 0.2,
        patches: [[0.1, 0.12], [0.1, 0.15]],
        gap: 1e-6,
    };
    let found = same.load_factor([0.6, 0.6], 1.0).unwrap().unwrap();
    near(1.2 * found, alone(0.1, 0.27), 2e-3);
    // Opposite forces: never more than one alone beside the other, held.
    for gap in [0.02, 0.08] {
        let found = factor(gap, [1.0, -1.0]);
        let held = f64::min(factor(gap, [1.0, 0.0]), factor(gap, [0.0, 1.0]));
        assert!(found <= held * (1.0 + 1e-9), "{found} over {held}");
        near(factor(gap, [-1.0, 1.0]), found, 1e-9);
        near(factor(gap, [3.0, -3.0]), found / 3.0, 1e-9);
    }
    assert!(joint(0.05).load_factor([0.0; 2], 1.0).unwrap().is_none());
}

/// Two equal branches with opposite forces turn the face between them about its middle line. For
/// each one, of length L, width c, and a distance b to the walls: both sides, 4L/b; the far end,
/// 4x/b + (2c + 4b)/x at its best x; and its half of the gap g, 2g/b + (2c + 4b)/g.
#[test]
fn a_gap_folds_about_its_middle() {
    let (width, across, along) = (0.2, 0.12, 0.1);
    let side = (width - across) / 2.0;
    let ends = 2.0 * across + 4.0 * side;
    for gap in [0.03, 0.08] {
        let joint = GapFace {
            width,
            patches: [[across, along]; 2],
            gap,
        };
        let found = joint.load_factor([1.0, -1.0], 1.0).unwrap().unwrap();
        let far = 2.0 * math::sqrt(4.0 / side * ends);
        let by_hand = 4.0 * along / side + far + 2.0 * gap / side + ends / gap;
        near(found, by_hand, 1e-6);
    }
}

#[test]
fn a_through_plate_works_as_a_beam_on_both_faces() {
    let force = [20e3, -100e3];
    let [near_face, far_face] = through_plate(force, 0.06, 0.2).unwrap();
    near(far_face[1], 30e3, 1e-12);
    near(near_face[1], -130e3, 1e-12);
    assert_eq!((near_face[0], far_face[0]), (20e3, 0.0));
    // About the near face, 0.2 behind it and 0.06 before it.
    let moment = far_face[1] * -0.2 - force[1] * 0.06;
    assert!(moment.abs() < 1e-9);
}
