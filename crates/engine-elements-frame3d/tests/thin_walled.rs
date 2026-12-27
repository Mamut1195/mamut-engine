//! Members with warping against closed solutions of a bar between forks that warps freely:
//! provenance/ENG-ANL-019.md.
use engine_contracts::{
    Element, ElementCtx, ElementParams, MassKind, MemberLoad, SectionReference,
};
use engine_core::math;
use engine_core::Dim;
use engine_elements_frame::DividedMember;
use engine_elements_frame3d::{EulerFrame3D, MomentReleases, ThinWalledFrame3D, ThinWalls};
use std::f64::consts::PI;

const E: f64 = 210e9;
const GJ: f64 = 81e9 * 2.0e-7;
const AREA: f64 = 5e-3;
/// About the weak axis, y, and the strong one.
const INERTIAS: [f64; 2] = [6e-6, 9e-5];
const WARPING: f64 = 1.3e-7;
const LENGTH: f64 = 5.0;
/// Displacements that a fork at each end holds.
const FORKS: [usize; 7] = [0, 1, 2, 3, 7, 8, 9];

fn walls(monosymmetry: [f64; 2]) -> ThinWalls {
    ThinWalls {
        warping: WARPING,
        shear_center: [0.0; 2],
        monosymmetry,
    }
}

/// Along global X, with the local axes along the global ones.
fn member(inertias: [f64; 2], walls: ThinWalls, parts: usize) -> Box<dyn Element> {
    let [iy, iz] = inertias;
    let beam = EulerFrame3D::new(
        E,
        81e9,
        AREA,
        GJ / 81e9,
        iy,
        iz,
        7850.0,
        [0.0, 0.0, 1.0],
        MomentReleases::default(),
    );
    let whole = ThinWalledFrame3D::new(beam.unwrap(), walls).unwrap();
    if parts == 1 {
        return Box::new(whole);
    }
    let each = (0..parts).map(|_| Box::new(whole.part()) as Box<dyn Element>);
    Box::new(DividedMember::new(Box::new(whole), each.collect()).unwrap())
}

fn places(parts: usize) -> Vec<[f64; 3]> {
    let ends = [[0.0; 3], [LENGTH, 0.0, 0.0]];
    let mut places = ends.to_vec();
    if parts > 1 {
        places.extend(DividedMember::joint_coordinates(ends, parts));
    }
    places
}

/// Solves `a x = b` and counts the negative pivots of `a`.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> (Vec<f64>, usize) {
    let n = b.len();
    for i in 0..n {
        for r in i + 1..n {
            let f = a[r][i] / a[i][i];
            let row = a[i].clone();
            for (value, own) in a[r].iter_mut().zip(&row) {
                *value -= f * own;
            }
            b[r] -= f * b[i];
        }
    }
    let negative = (0..n).filter(|&i| a[i][i] < 0.0).count();
    for i in (0..n).rev() {
        let known: f64 = (i + 1..n).map(|j| a[i][j] * b[j]).sum();
        b[i] = (b[i] - known) / a[i][i];
    }
    (b, negative)
}

/// Least factor of the forces on the nodes that buckles a member between forks.
fn critical(element: &dyn Element, parts: usize, forces: &[(usize, f64)]) -> f64 {
    let (places, params) = (places(parts), ElementParams::default());
    let ctx = ElementCtx {
        dim: Dim::D3,
        coords: &places,
        params: &params,
    };
    let n = 6 * places.len();
    let free: Vec<_> = (0..n).filter(|i| !FORKS.contains(i)).collect();
    let k = element.respond(&ctx, &vec![0.0; n], &[]).unwrap().tangent;
    let pick = |kg: &dyn Fn(usize) -> f64| -> Vec<Vec<f64>> {
        let value = |i: &usize, j: &usize| k.values()[n * i + j] + kg(n * i + j);
        let row = |i: &usize| free.iter().map(|j| value(i, j)).collect();
        free.iter().map(row).collect()
    };
    let force = |i: &usize| forces.iter().filter(|f| f.0 == *i).map(|f| f.1).sum();
    let (found, _) = solve(pick(&|_| 0.0), free.iter().map(force).collect());
    let mut u = vec![0.0; n];
    for (i, value) in free.iter().zip(found) {
        u[*i] = value;
    }
    let axial = element.geometric_stiffness(&ctx, &u, &[]).unwrap().unwrap();
    let reference = SectionReference {
        displacements: &u,
        loads: &[],
        inside: &[],
    };
    let lateral = element.lateral_stiffness(&ctx, &reference);
    let lateral = lateral.unwrap().unwrap();
    let stands = |factor: f64| {
        let kg = |at: usize| factor * (axial.values()[at] + lateral.values()[at]);
        solve(pick(&kg), vec![0.0; free.len()]).1 == 0
    };
    let mut above = 1.0;
    while stands(above) {
        above *= 1.2;
    }
    let mut below = above / 1.2;
    for _ in 0..40 {
        let middle = (below + above) / 2.0;
        *(if stands(middle) {
            &mut below
        } else {
            &mut above
        }) = middle;
    }
    below
}

#[test]
fn bending_and_twist_buckle_at_the_closed_loads() {
    let wave = (PI / LENGTH) * (PI / LENGTH);
    let twist = GJ + wave * E * WARPING;
    let uniform = |m: f64| [(5, -m), (11, m)];
    // The moment that turns over a section with one axis of symmetry solves
    // M² − β n M = n (GJ + π²EIw/L²), with n = π²EIy/L².
    let weak = wave * E * INERTIAS[0];
    for beta in [0.0, 0.15, -0.15] {
        for sign in [1.0, -1.0] {
            let half = -sign * beta * weak / 2.0;
            let exact = half + math::sqrt(half * half + weak * twist);
            let few = |parts| {
                let element = member(INERTIAS, walls([beta, 0.0]), parts);
                critical(element.as_ref(), parts, &uniform(sign)) / exact
            };
            let (two, four) = (few(2), few(4));
            assert!((1.0..1.05).contains(&two), "{beta} {sign}: {two}");
            assert!((1.0..1.01).contains(&four), "{beta} {sign}: {four}");
        }
    }
    // A cross of thin walls only twists under an axial force.
    let equal = [INERTIAS[1]; 2];
    let exact = twist * AREA / (2.0 * INERTIAS[1]);
    for (parts, error) in [(2, 0.02), (4, 0.002)] {
        let element = member(equal, walls([0.0; 2]), parts);
        let found = critical(element.as_ref(), parts, &[(6, -1.0)]) / exact;
        assert!((1.0..1.0 + error).contains(&found), "{parts}: {found}");
    }
}

#[test]
fn free_warping_leaves_the_linear_member_as_it_was() {
    let (places, params) = (places(1), ElementParams::default());
    let ctx = ElementCtx {
        dim: Dim::D3,
        coords: &places,
        params: &params,
    };
    let load = MemberLoad::Uniform {
        force_per_length: [30.0, -20.0, 50.0],
        moment_per_length: [4.0, 3.0, -7.0],
    };
    let of = |warping: f64| {
        let walls = ThinWalls {
            warping,
            ..Default::default()
        };
        let element = member(INERTIAS, walls, 1);
        let k = element.respond(&ctx, &[0.0; 12], &[]).unwrap().tangent;
        let m = element.mass(&ctx, MassKind::Consistent).unwrap().unwrap();
        let f = element.load_vector(&ctx, &load).unwrap();
        [k.values().to_vec(), m.values().to_vec(), f]
    };
    // Without warping it is the plain beam, whose values other tests check.
    let plain = EulerFrame3D::new(
        E,
        81e9,
        AREA,
        GJ / 81e9,
        INERTIAS[0],
        INERTIAS[1],
        7850.0,
        [0.0, 0.0, 1.0],
        MomentReleases::default(),
    )
    .unwrap();
    let k = plain.respond(&ctx, &[0.0; 12], &[]).unwrap().tangent;
    let m = plain.mass(&ctx, MassKind::Consistent).unwrap().unwrap();
    let plain = [
        k.values().to_vec(),
        m.values().to_vec(),
        plain.load_vector(&ctx, &load).unwrap(),
    ];
    for walls in [0.0, WARPING] {
        for (found, plain) in of(walls).iter().zip(&plain) {
            let size = plain.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
            for (a, b) in found.iter().zip(plain) {
                assert!((a - b).abs() < 1e-12 * size, "{a} is not {b}");
            }
        }
    }
}

/// Without a moment at its ends, a member resists nothing across it, whatever its shear center.
#[test]
fn released_at_both_ends_it_has_no_stiffness_across() {
    let ends = [false, true, true];
    for center in [[0.0; 2], [1e-18, -3e-18], [0.03, -0.02]] {
        for length in [3.0, 7.3, 20.0] {
            let releases = MomentReleases { i: ends, j: ends };
            let up = [0.0, 0.0, 1.0];
            let beam = EulerFrame3D::new(E, 81e9, AREA, GJ / 81e9, 6e-6, 9e-5, 0.0, up, releases);
            let own = ThinWalls {
                shear_center: center,
                ..walls([0.0; 2])
            };
            let member = ThinWalledFrame3D::new(beam.unwrap(), own).unwrap();
            let places = [[0.0; 3], [length, 0.0, 0.0]];
            let params = ElementParams::default();
            let ctx = ElementCtx {
                dim: Dim::D3,
                coords: &places,
                params: &params,
            };
            let k = member.respond(&ctx, &[0.0; 12], &[]).unwrap().tangent;
            for at in [1, 2, 4, 5, 7, 8, 10, 11] {
                assert!(
                    (0..12).all(|j| k.values()[12 * at + j] == 0.0),
                    "{center:?} {length} {at}"
                );
            }
            assert!(k.values()[3 * 13] > 0.0 && k.values()[0] > 0.0);
        }
    }
}
