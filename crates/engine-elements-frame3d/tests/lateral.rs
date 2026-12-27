//! Lateral Kg: rigid rotations turn the forces, and stations balance the ends.
mod fixtures;
use engine_contracts::{Element, ElementParams, MemberLoad, SectionReference};
use engine_core::math;
use engine_elements_frame::{DividedMember, ElasticEnds, RigidOffsets};
use engine_elements_frame3d::{
    EulerFrame3D, MomentReleases, ThinWalledFrame3D, ThinWalls, WinklerFrame3D,
};
use fixtures::*;

type Vector = [f64; 3];

const COORDS: [Vector; 2] = [[0.2, -0.4, 0.3], [2.0, 1.3, 3.4]];
const MOVED: [f64; 12] = [
    0.002, -0.003, 0.005, 0.001, -0.002, 0.004, -0.001, 0.004, -0.007, 0.003, 0.005, -0.006,
];

fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn axes(up: Vector) -> [Vector; 3] {
    let unit = |v: Vector| {
        let l = math::sqrt(v.iter().map(|v| v * v).sum());
        v.map(|v| v / l)
    };
    let x = unit([0, 1, 2].map(|i| COORDS[1][i] - COORDS[0][i]));
    let y = unit(cross(up, x));
    [x, y, cross(x, y)]
}

fn beam(releases: MomentReleases) -> EulerFrame3D {
    let up = [0.3, 0.1, 1.0];
    EulerFrame3D::new(E, G, A, J, IY, IZ, RHO, up, releases)
        .unwrap()
        .with_shear_areas([Some(A / 3.0), Some(A / 5.0)])
        .unwrap()
}

/// The same beam with a section without symmetry.
fn thin(releases: MomentReleases) -> ThinWalledFrame3D {
    let walls = ThinWalls {
        warping: 0.02 * IY * A,
        shear_center: [0.11, -0.07],
        monosymmetry: [-0.2, 0.13],
    };
    ThinWalledFrame3D::new(beam(releases), walls).unwrap()
}

#[test]
fn a_rigid_rotation_turns_the_actions_of_the_ends() {
    let p = ElementParams::default();
    let c = ctx(&COORDS, &p);
    let along = axes([0.3, 0.1, 1.0])[0];
    let bodies: [Box<dyn Element>; 2] = [
        Box::new(beam(MomentReleases::default())),
        Box::new(thin(MomentReleases::default())),
    ];
    for b in bodies {
        let own = b.respond(&c, &MOVED, &[]).unwrap().internal_force;
        let reference = SectionReference {
            displacements: &MOVED,
            loads: &[],
            inside: &[],
        };
        let axial = b.geometric_stiffness(&c, &MOVED, &[]).unwrap().unwrap();
        let lateral = b.lateral_stiffness(&c, &reference).unwrap().unwrap();
        let size = own.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
        for turn in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.3, -0.7, 1.1]] {
            let arm = [0, 1, 2].map(|i| COORDS[1][i] - COORDS[0][i]);
            let u = [[0.0; 3], turn, cross(turn, arm), turn].concat();
            let times = |row: usize| -> f64 {
                let k = |j: usize| axial.values()[12 * row + j] + lateral.values()[12 * row + j];
                u.iter().enumerate().map(|(j, u)| k(j) * u).sum()
            };
            for first in [0, 3, 6, 9] {
                let old = [0, 1, 2].map(|i| own[first + i]);
                let new = cross(turn, old);
                let mut left = [0, 1, 2].map(|i| times(first + i) - new[i]);
                if first % 6 == 3 {
                    // Half of the turn of a moment is in how rotations are measured.
                    left = [0, 1, 2].map(|i| times(first + i) - new[i] / 2.0);
                } else {
                    // The shear that inclines along the member is left out.
                    let out: f64 = left.iter().zip(along).map(|(l, x)| l * x).sum();
                    left = [0, 1, 2].map(|i| left[i] - out * along[i]);
                }
                assert!(left.iter().all(|v| v.abs() < 1e-12 * size), "{left:?}");
            }
        }
    }
}

#[test]
fn stations_balance_the_ends_with_loads_releases_and_elastic_ends() {
    let p = ElementParams::default();
    let loads = [
        MemberLoad::Uniform {
            force_per_length: [30.0, -20.0, 50.0],
            moment_per_length: [4.0, 3.0, -7.0],
        },
        MemberLoad::Trapezoidal {
            start: 0.2,
            end: 0.7,
            force_per_length_start: [10.0, 40.0, -20.0],
            force_per_length_end: [-30.0, 5.0, 60.0],
        },
        MemberLoad::Point {
            position: 0.45,
            force: [70.0, -90.0, 20.0],
            moment: [15.0, -8.0, 11.0],
        },
        MemberLoad::Uniform {
            force_per_length: [10.0, 60.0, -40.0],
            moment_per_length: [0.0; 3],
        }
        .beside([0.03, -0.12, 0.2])
        .unwrap(),
    ];
    let hinge = MomentReleases {
        i: [false, true, false],
        j: [false, false, true],
    };
    let up = [0.3, 0.1, 1.0];
    let bare = |r| EulerFrame3D::new(E, G, A, J, IY, IZ, RHO, up, r).unwrap();
    let soft = [
        [Some(30.0), None, Some(800.0)],
        [None, Some(500.0), Some(200.0)],
    ];
    let elastic = |k| ElasticEnds::new(Box::new(beam(MomentReleases::default())), axes(up), k);
    let hard = [[Some(1e25); 3]; 2];
    let part = || -> Box<dyn Element> { Box::new(thin(MomentReleases::default()).part()) };
    let whole = Box::new(thin(MomentReleases::default()));
    let divided = DividedMember::new(whole.clone(), vec![part(), part()]).unwrap();
    let arms = [[0.1, 0.2, -0.3], [-0.2, 0.1, 0.05]];
    let inner = Box::new(beam(MomentReleases::default()));
    let bodies: Vec<Box<dyn Element>> = vec![
        Box::new(beam(MomentReleases::default())),
        Box::new(elastic(hard).unwrap()),
        Box::new(bare(hinge)),
        Box::new(elastic(soft).unwrap()),
        Box::new(RigidOffsets::new(inner, arms).unwrap()),
        Box::new(WinklerFrame3D::new(bare(MomentReleases::default()), 2e6, 3e6).unwrap()),
        whole,
        Box::new(thin(hinge)),
        Box::new(divided),
    ];
    let middle = [0, 1, 2].map(|i| (COORDS[0][i] + COORDS[1][i]) / 2.0);
    let places = [COORDS[0], COORDS[1], middle];
    let displacements = [
        MOVED.to_vec(),
        vec![-0.004, 0.002, 0.003, 0.002, 0.001, -0.005],
    ]
    .concat();
    let mut first = None;
    for (k, body) in bodies.iter().enumerate() {
        let nodes = body.n_nodes();
        let (c, moved) = (ctx(&places[..nodes], &p), &displacements[..6 * nodes]);
        let reference = SectionReference {
            displacements: moved,
            loads: &loads,
            inside: &[],
        };
        let u: Vec<_> = moved.iter().map(|u| 0.7 * u + 1e-3).collect();
        let all = [0.0, 0.3, 0.45, 1.0];
        let out = body.lateral_recover(&c, &reference, &u, &all).unwrap();
        let out = out.unwrap();
        let ends = &out.end_forces_local;
        let size = ends.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
        // The bed takes a part of the forces that this balance does not know.
        for i in (0..6).filter(|_| k != 5) {
            let near = out.stations[0].forces_local[i] + ends[i];
            assert!(near.abs() < 1e-10 * size, "{k} {i}: {near:e} of {size:e}");
            let far = out.stations[3].forces_local[i] - ends[6 + i];
            assert!(far.abs() < 1e-10 * size, "{k} {i}: {far:e} of {size:e}");
        }
        match &first {
            None => first = Some(ends.clone()),
            Some(first) if k == 1 => {
                for (a, b) in ends.iter().zip(first) {
                    assert!((a - b).abs() < 1e-9 * size);
                }
            }
            _ => {}
        }
    }
}
