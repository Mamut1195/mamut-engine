//! Statics of the hinges of a beam, and columns under axial force; see
//! `provenance/ENG-CNX-003.md`.
use engine_connections::components::bar_stiffness;
use engine_connections::plastic_hinge::{ColumnEnd, HingedBeam};

fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-12 * b.abs(), "{a} is not {b}");
}

#[test]
fn a_hinge_moves_its_moment_to_the_face_and_to_the_axis() {
    let beam = HingedBeam {
        moments: [1000e3, 800e3],
        distance: 0.4,
        clear_span: 8.0,
        column: 0.2,
    };
    let [with, against] = beam.forces(30e3, 5e3).unwrap();
    // 7.2 m between hinges: 1800/7.2 = 250 kN of sway and 108 + 5 of gravity.
    near(with.shear, 363e3);
    near(with.face_shear, 375e3);
    near(with.face_moment, 1000e3 + 363e3 * 0.4 + 30e3 * 0.08);
    near(with.axis_moment, with.face_moment + 375e3 * 0.2);
    near(against.shear, 137e3);
    near(against.face_shear, 125e3);
    near(against.face_moment, 1000e3 + 137e3 * 0.4 - 30e3 * 0.08);
    // Both hinges and the load between them balance the beam.
    let sway = with.shear + against.shear;
    near(sway * 7.2 / 2.0, 1800e3);
    let short = HingedBeam {
        clear_span: 0.8,
        ..beam
    };
    assert!(short.forces(0.0, 0.0).is_err());
}

#[test]
fn a_column_loses_moment_to_its_axial_force() {
    let column = |reach| ColumnEnd {
        modulus: 4e-3,
        area: 0.03,
        stress: 345e6,
        reach,
    };
    near(column(None).moment(1.8e6).unwrap(), 4e-3 * (345e6 - 60e6));
    near(column(None).moment(-1.8e6).unwrap(), 4e-3 * 285e6);
    // From the face of the beam, at 0.3 m, to its axis, with the hinge at 2 m.
    near(
        column(Some([0.3, 2.0])).moment(0.0).unwrap(),
        4e-3 * 345e6 * 2.0 / 1.7,
    );
    assert_eq!(column(None).moment(20e6).unwrap(), 0.0);
    assert!(column(Some([0.3, 0.2])).moment(0.0).is_err());
}

#[test]
fn a_bar_stretches() {
    // Two bolts of 245 mm² over 60 mm.
    let stiffness = bar_stiffness(2, 200e9, [245e-6, 0.06], 1.0).unwrap();
    near(stiffness, 2.0 * 200e9 * 245e-6 / 0.06);
    assert!(bar_stiffness(0, 200e9, [245e-6, 0.06], 1.0).is_err());
}
