//! Ends that turn against springs, compared with slope-deflection by hand.
use engine_contracts::{Element, ElementCtx, ElementParams, MassKind, MemberLoad};
use engine_core::Dim;
use engine_elements_frame::{ElasticEnds, EulerFrame2D, MomentReleases};
use engine_linalg::DMat;

const E: f64 = 2e11;
const I: f64 = 8e-5;
const A: f64 = 9e-3;
const L: f64 = 5.0;
const AXES: [[f64; 3]; 3] = [[0.6, 0.8, 0.0], [-0.8, 0.6, 0.0], [0.0, 0.0, 1.0]];

fn beam(releases: MomentReleases) -> Box<dyn Element> {
    Box::new(EulerFrame2D::new(E, A, I, 7850.0, releases).unwrap())
}

fn sprung(stiffness: [Option<f64>; 2]) -> ElasticEnds {
    let ends = stiffness.map(|k| [None, None, k]);
    ElasticEnds::new(beam(MomentReleases::default()), AXES, ends).unwrap()
}

fn on_beam<T>(f: impl FnOnce(&ElementCtx<'_>) -> T) -> T {
    let coords = [[1.0, 2.0, 0.0], [4.0, 6.0, 0.0]];
    f(&ElementCtx {
        dim: Dim::D2,
        coords: &coords,
        params: &ElementParams::default(),
    })
}

fn near(a: f64, b: f64, size: f64) {
    assert!((a - b).abs() <= 1e-10 * size, "{a} is not {b}");
}

fn alike(a: &DMat, b: &DMat, tolerance: f64) {
    let size = b.values().iter().fold(0.0, |m: f64, v| m.max(v.abs()));
    for (a, b) in a.values().iter().zip(b.values()) {
        assert!((a - b).abs() <= tolerance * size, "{a} is not {b}");
    }
}

/// Both nodes turn, and a load acts on the span: the 2 × 2 system of the ends, by hand.
#[test]
fn ends_with_two_springs_follow_slope_deflection() {
    let (k, load) = ([3e6, 9e6], -20e3);
    let turns = [2e-3, -1e-3];
    let b = E * I / L;
    let fixed = load * L * L / 12.0;
    // Beam ends at a and b: (4b + k₁) a + 2b b = k₁ φ₁ + qL²/12, and the other one.
    let (m, r) = (
        [[4.0 * b + k[0], 2.0 * b], [2.0 * b, 4.0 * b + k[1]]],
        [k[0] * turns[0] + fixed, k[1] * turns[1] - fixed],
    );
    let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
    let ends = [
        (r[0] * m[1][1] - r[1] * m[0][1]) / det,
        (r[1] * m[0][0] - r[0] * m[1][0]) / det,
    ];
    let moments = [0, 1].map(|i| k[i] * (turns[i] - ends[i]));
    let element = sprung(k.map(Some));
    let loads = [MemberLoad::Uniform {
        force_per_length: AXES[1].map(|a| a * load),
        moment_per_length: [0.0; 3],
    }];
    let u = [0.0, 0.0, turns[0], 0.0, 0.0, turns[1]];
    on_beam(|ctx| {
        let out = element.recover(ctx, &u, &[], &loads, &[0.0, 1.0]).unwrap();
        for (i, moment) in moments.into_iter().enumerate() {
            near(out.end_forces_local[3 * i + 2], moment, 1e5);
        }
        let shear = (moments[0] + moments[1]) / L - load * L / 2.0;
        near(out.end_forces_local[1], shear, 1e5);
        // The nodal vectors say the same as the recovery.
        let force = element.respond(ctx, &u, &[]).unwrap().internal_force;
        let taken = element.load_vector(ctx, &loads[0]).unwrap();
        near(force[2] - taken[2], moments[0], 1e5);
        near(force[5] - taken[5], moments[1], 1e5);
    });
}

/// Between a release and a rigid joint, with the matrices of both.
#[test]
fn the_limits_are_a_release_and_a_rigid_joint() {
    let (soft, stiff) = (sprung([Some(1e-3), None]), sprung([Some(1e19), None]));
    let hinge = beam(MomentReleases { i: true, j: false });
    let rigid = beam(MomentReleases::default());
    on_beam(|ctx| {
        let u = [1e-4, 0.0, 0.0, -2e-3, 1e-3, 0.0];
        for (own, other) in [(&soft, &hinge), (&stiff, &rigid)] {
            let tangent = |e: &dyn Element| e.respond(ctx, &u, &[]).unwrap().tangent;
            alike(&tangent(own), &tangent(other.as_ref()), 1e-9);
            let mass = |e: &dyn Element| e.mass(ctx, MassKind::Consistent).unwrap().unwrap();
            alike(&mass(own), &mass(other.as_ref()), 1e-9);
            let kg = |e: &dyn Element| e.geometric_stiffness(ctx, &u, &[]).unwrap().unwrap();
            alike(&kg(own), &kg(other.as_ref()), 1e-9);
        }
    });
}

#[test]
fn a_stiffness_must_be_positive_and_about_z_in_the_plane() {
    let new = |ends| ElasticEnds::new(beam(MomentReleases::default()), AXES, ends);
    let none = [None; 3];
    for (own, code) in [
        ([None, None, Some(0.0)], "ENG-E-0010"),
        ([None, None, Some(f64::NAN)], "ENG-E-0008"),
        ([None, Some(1e6), None], "ENG-E-0010"),
    ] {
        assert_eq!(new([none, own]).err().unwrap().code, code);
    }
}
