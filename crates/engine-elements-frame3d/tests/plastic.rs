//! `frame3d.fiber` and `frame3d.hinged`: tangents, elastic limit, plane limit, and hinges.
use engine_contracts::{Element, ElementCtx, ElementParams, MemberLoad, Moving, UniaxialLaw};
use engine_core::math;
use engine_core::Dim;
use engine_elements_frame::{FiberFrame2D, RigidOffsets};
use engine_elements_frame3d::{EulerFrame3D, MomentReleases, PlasticFrame3D};
use engine_laws::hinge::{HingeCapacity, HingeParams, InteractionHinge};
use engine_laws::section::{polygon, Fiber, FiberSection, SpatialFiber, SpatialFiberSection};
use engine_laws::uniaxial::{ParabolicConcrete, ParabolicConcreteParams, SteelBilinearKinematic};
use std::sync::Arc;

const COORDS: [[f64; 3]; 2] = [[0.0; 3], [1.0, 2.0, 2.0]];
const UP: [f64; 3] = [0.2, -0.5, 1.0];

fn laws() -> Vec<Arc<dyn UniaxialLaw>> {
    let concrete = ParabolicConcrete::new(ParabolicConcreteParams {
        fc: 28e6,
        ec0: 0.002,
        fcu: 5.6e6,
        ecu: 0.008,
    });
    let steel = SteelBilinearKinematic::new(200e9, 420e6, 0.01);
    vec![Arc::new(concrete.unwrap()), Arc::new(steel.unwrap())]
}

/// An L of concrete with unequal bars: nothing cancels by symmetry and the axes are not
/// principal ones.
fn angle() -> SpatialFiberSection {
    let l = [
        [-0.2, -0.2],
        [0.4, -0.2],
        [0.4, 0.05],
        [0.05, 0.05],
        [0.05, 0.4],
        [-0.2, 0.4],
    ];
    let mut fibers: Vec<_> = polygon(&l, &[], [12, 12])
        .unwrap()
        .iter()
        .map(|c| SpatialFiber {
            area: c.area,
            y: c.center[0],
            z: c.center[1],
            law: 0,
        })
        .collect();
    for (area, y, z) in [(1e-3, -0.15, -0.15), (6e-4, 0.35, -0.1), (8e-4, -0.1, 0.35)] {
        fibers.push(SpatialFiber { area, y, z, law: 1 });
    }
    SpatialFiberSection::new(laws(), fibers, 4e7).unwrap()
}

fn context(params: &ElementParams) -> ElementCtx<'_> {
    ElementCtx {
        dim: Dim::D3,
        coords: &COORDS,
        params,
    }
}

fn loads(factor: f64) -> Vec<MemberLoad> {
    [
        MemberLoad::Uniform {
            force_per_length: [2e3, -2e4, 7e3],
            moment_per_length: [100.0, 300.0, 500.0],
        },
        MemberLoad::Trapezoidal {
            start: 0.2,
            end: 0.7,
            force_per_length_start: [0.0, -5e3, 4e3],
            force_per_length_end: [2e3, -9e3, 0.0],
        },
        MemberLoad::Point {
            position: 0.4,
            force: [3e3, -1e4, 6e3],
            moment: [500.0, -700.0, 2e3],
        },
        MemberLoad::InitialStrain {
            axial: 3e-4,
            curvature: [1e-3, -7e-4],
        },
    ]
    .iter()
    .map(|load| load.scaled(factor).unwrap())
    .collect()
}

/// Compares the tangent and the rate of the loads with central differences.
fn check_derivatives(bar: &dyn Element, u: &[f64], state: &[f64], tolerance: f64) {
    let params = ElementParams::default();
    let ctx = context(&params);
    let respond = |u: &[f64], factor: f64| {
        bar.respond_loaded(&ctx, u, state, &loads(factor), &loads(1.0))
            .unwrap()
    };
    let (response, rate) = respond(u, 1.0);
    let most = response
        .tangent
        .values()
        .iter()
        .fold(0.0_f64, |m, v| m.max(v.abs()));
    let force = |u: &[f64], factor: f64| respond(u, factor).0.internal_force;
    for j in 0..12 {
        let (mut a, mut b) = (u.to_vec(), u.to_vec());
        a[j] += 1e-8;
        b[j] -= 1e-8;
        let (a, b) = (force(&a, 1.0), force(&b, 1.0));
        for i in 0..12 {
            let k = response.tangent.get(i, j).unwrap();
            let slope = (a[i] - b[i]) / 2e-8;
            assert!(
                (k - slope).abs() < tolerance * most,
                "{i} {j}: {k} {slope} of {most}"
            );
        }
    }
    let (a, b) = (force(u, 1.0 + 1e-5), force(u, 1.0 - 1e-5));
    let most = rate.iter().fold(1.0_f64, |m, v| m.max(v.abs()));
    for i in 0..12 {
        let slope = (a[i] - b[i]) / 2e-5;
        assert!(
            (rate[i] - slope).abs() < 1e-3 * most,
            "rate {i}: {} {slope}",
            rate[i]
        );
    }
}

#[test]
fn cracked_and_yielded_angle_has_consistent_derivatives_and_balances() {
    let params = ElementParams::default();
    let ctx = context(&params);
    let u = [
        0.001, -0.002, 0.004, 0.01, -0.012, 0.006, 0.0, 0.002, -0.0005, -0.009, 0.011, 0.013,
    ];
    for second_order in [false, true] {
        let bar = PlasticFrame3D::fibers(&angle(), UP, second_order, 3.0, 0.4).unwrap();
        let state = bar.initial_state();
        check_derivatives(&bar, &u, &state, 1e-6);
        let sections = bar.section_states(&ctx, &u, &state, &loads(1.0)).unwrap();
        let at: Vec<_> = sections.iter().map(|s| s.position).collect();
        let out = bar.recover(&ctx, &u, &state, &loads(1.0), &at).unwrap();
        for (section, station) in sections.iter().zip(&out.stations) {
            let f = station.forces_local;
            assert!(
                (section.axial_force - f[0]).abs() < 1e-2,
                "{section:?} {f:?}"
            );
            assert!((section.moment - f[5]).abs() < 1e-2, "{section:?} {f:?}");
            assert!(
                (section.about_y.unwrap()[1] - f[4]).abs() < 1e-2,
                "{section:?} {f:?}"
            );
        }
        assert!(sections[0].strains[1][1] > 0.0021, "{sections:?}");
        // The same bar with the global axes renamed gives the same forces.
        let turn = |v: [f64; 3]| [v[2], v[0], v[1]];
        let turned = PlasticFrame3D::fibers(&angle(), turn(UP), second_order, 3.0, 0.4).unwrap();
        let coords = COORDS.map(turn);
        let there = ElementCtx {
            coords: &coords,
            ..context(&params)
        };
        let moved = |v: &[f64]| -> Vec<f64> {
            v.chunks(3).flat_map(|c| turn([c[0], c[1], c[2]])).collect()
        };
        let a = bar.respond(&ctx, &u, &state).unwrap().internal_force;
        let b = turned.respond(&there, &moved(&u), &state).unwrap();
        for (a, b) in moved(&a).iter().zip(b.internal_force) {
            assert!((a - b).abs() < 1e-3, "{a} {b}");
        }
        // The diagram closes at end j with the action of the end.
        let ends = &out.end_forces_local;
        for (station, end) in [(4, 10), (5, 11)] {
            let gap = out.stations[6].forces_local[station] - ends[end];
            assert!(gap.abs() < 1e-3, "{station} {gap}");
        }
    }
}

#[test]
fn elastic_bar_is_the_euler_one_with_shear_releases_and_arms() {
    let params = ElementParams::default();
    let ctx = context(&params);
    let u = [
        0.001, -0.002, 0.003, 0.002, 0.0015, -0.004, -0.001, 0.0005, 0.002, -0.001, 0.003, 0.001,
    ];
    let arms = [[0.1, 0.2, -0.05], [-0.2, 0.0, 0.1]];
    let d = [0, 1, 2].map(|a| COORDS[1][a] + arms[1][a] - arms[0][a]);
    let length = math::hypot(math::hypot(d[0], d[1]), d[2]);
    let releases = [
        MomentReleases::default(),
        MomentReleases {
            i: [false, true, false],
            j: [true, false, true],
        },
        MomentReleases {
            i: [false, true, true],
            j: [false, true, false],
        },
    ];
    for releases in releases {
        let beam = EulerFrame3D::new(
            30e9, 12e9, 0.18, 4e-3, 5.4e-3, 1.35e-3, 2500.0, UP, releases,
        )
        .unwrap()
        .with_shear_areas([Some(0.15), Some(0.12)])
        .unwrap();
        let bar = PlasticFrame3D::elastic(&beam, false, length).unwrap();
        let beam = RigidOffsets::new(Box::new(beam), arms).unwrap();
        let bar = RigidOffsets::new(Box::new(bar), arms).unwrap();
        let state = bar.initial_state();
        let close = |a: &[f64], b: &[f64], tolerance: f64| {
            for (x, y) in a.iter().zip(b) {
                assert!((x - y).abs() < tolerance, "{releases:?}: {a:?} {b:?}");
            }
        };
        let (a, b) = (
            bar.respond(&ctx, &u, &state).unwrap(),
            beam.respond(&ctx, &u, &[]).unwrap(),
        );
        close(a.tangent.values(), b.tangent.values(), 20.0);
        close(&a.internal_force, &b.internal_force, 0.1);
        let at = [0.0, 0.3, 0.55, 1.0];
        let a = bar.recover(&ctx, &u, &state, &loads(1.0), &at).unwrap();
        let b = beam.recover(&ctx, &u, &[], &loads(1.0), &at).unwrap();
        close(&a.end_forces_local, &b.end_forces_local, 0.1);
        if releases == MomentReleases::default() {
            // What holds the heated bar.
            let heat = loads(1.0).pop().unwrap();
            let [a, b] = [&bar, &beam].map(|e| e.load_vector(&ctx, &heat).unwrap());
            close(&a, &b, 1e-3);
        }
        for (a, b) in a.stations.iter().zip(&b.stations) {
            close(&a.forces_local, &b.forces_local, 0.1);
        }
        let mass = |e: &dyn Element| {
            e.mass(&ctx, engine_contracts::MassKind::Lumped)
                .unwrap()
                .unwrap()
        };
        close(mass(&bar).values(), mass(&beam).values(), 1e-9);
    }
}

#[test]
fn elastic_column_bends_in_both_planes_as_the_beam_column() {
    let (e, length, p) = (200e9, 3.0, 2e5);
    let inertia = [8e-6, 2e-5];
    let beam = EulerFrame3D::new(
        e,
        80e9,
        0.01,
        1e-5,
        inertia[0],
        inertia[1],
        0.0,
        [0.0, 1.0, 0.0],
        MomentReleases::default(),
    )
    .unwrap();
    let bar = PlasticFrame3D::elastic(&beam, true, length).unwrap();
    let params = ElementParams::default();
    let coords = [[0.0; 3], [0.0, 0.0, length]];
    let ctx = ElementCtx {
        dim: Dim::D3,
        coords: &coords,
        params: &params,
    };
    // Local x is up and z is global Y, so y is global X. Newton on a cantilever with P down and
    // a force along X and Y.
    let push = [900.0, 400.0];
    let mut u = vec![0.0; 12];
    let state = bar.initial_state();
    for _ in 0..12 {
        let r = bar.respond(&ctx, &u, &state).unwrap();
        let external = [push[0], push[1], -p, 0.0, 0.0, 0.0];
        let mut a = [[0.0; 7]; 6];
        for (i, row) in a.iter_mut().enumerate() {
            for (j, value) in row[..6].iter_mut().enumerate() {
                *value = r.tangent.get(6 + i, 6 + j).unwrap();
            }
            row[6] = external[i] - r.internal_force[6 + i];
        }
        for k in 0..6 {
            let pivot = a[k];
            for (i, row) in a.iter_mut().enumerate() {
                if i != k {
                    let f = row[k] / pivot[k];
                    row.iter_mut().zip(pivot).for_each(|(v, p)| *v -= f * p);
                }
            }
        }
        for i in 0..6 {
            u[6 + i] += a[i][6] / a[i][i];
        }
    }
    for (axis, ei) in [(0, e * inertia[1]), (1, e * inertia[0])] {
        let k = math::sqrt(p / ei);
        let expected = push[axis] * (math::tan(k * length) - k * length) / (p * k);
        assert!(
            (u[6 + axis] / expected - 1.0).abs() < 2e-5,
            "{axis} {} {expected}",
            u[6 + axis]
        );
    }
}

/// Bars along global X, bending in one plane, so that the plane bar can be compared.
#[test]
fn plane_bending_is_that_of_the_plane_bar_through_a_cycle() {
    let strips = |y: u32| (f64::from(y) + 0.5) * 0.02 - 0.2;
    let bars = [(1.2e-3, -0.15), (0.7e-3, 0.15)];
    let mut plane: Vec<_> = (0..20)
        .map(|i| Fiber {
            area: 8e-3,
            y: strips(i),
            law: 0,
        })
        .collect();
    plane.extend(bars.map(|(area, y)| Fiber { area, y, law: 1 }));
    let flat =
        FiberFrame2D::new(FiberSection::new(laws(), plane).unwrap(), true, 3.0, 0.4).unwrap();
    let params = ElementParams::default();
    let coords = [[0.0; 3], [3.0, 0.0, 0.0]];
    // About z with y as depth, and about y with z as depth.
    for about_y in [false, true] {
        let place = |depth: f64, area: f64, law: usize| {
            let (y, z) = if about_y { (0.0, depth) } else { (depth, 0.0) };
            SpatialFiber { area, y, z, law }
        };
        // Two halves apart keep some stiffness in the other plane.
        let mut fibers = Vec::new();
        for (area, depth, law) in (0..20)
            .map(|i| (8e-3, strips(i), 0))
            .chain(bars.map(|(a, y)| (a, y, 1)))
        {
            for side in [-0.1, 0.1] {
                let mut fiber = place(depth, area / 2.0, law);
                if about_y {
                    fiber.y = side;
                } else {
                    fiber.z = side;
                }
                fibers.push(fiber);
            }
        }
        let section = SpatialFiberSection::new(laws(), fibers, 1e7).unwrap();
        let bar = PlasticFrame3D::fibers(&section, [0.0, 0.0, 1.0], true, 3.0, 0.4).unwrap();
        let [d2, d3] = [Dim::D2, Dim::D3].map(|dim| ElementCtx {
            dim,
            coords: &coords,
            params: &params,
        });
        let (mut a, mut b) = (flat.initial_state(), bar.initial_state());
        for step in [0.4, 1.0, 0.2, -0.7, -1.0, 0.5] {
            let u = [0.0, 0.0, 0.002 * step, -0.0008, 0.04 * step, 0.015 * step];
            let mut v = [0.0; 12];
            for end in 0..2 {
                v[6 * end] = u[3 * end];
                if about_y {
                    v[6 * end + 2] = u[3 * end + 1];
                    v[6 * end + 4] = -u[3 * end + 2];
                } else {
                    v[6 * end + 1] = u[3 * end + 1];
                    v[6 * end + 5] = u[3 * end + 2];
                }
            }
            let (x, y) = (
                flat.respond(&d2, &u, &a).unwrap(),
                bar.respond(&d3, &v, &b).unwrap(),
            );
            for end in 0..2 {
                let f = &y.internal_force[6 * end..];
                let f = if about_y {
                    [f[0], f[2], -f[4]]
                } else {
                    [f[0], f[1], f[5]]
                };
                for (a, b) in f.iter().zip(&x.internal_force[3 * end..]) {
                    assert!((a - b).abs() < 1e-3, "{about_y} {step}: {a} {b}");
                }
            }
            (a, b) = (x.trial_state, y.trial_state);
        }
    }
}

fn hinge(repeated: f64) -> InteractionHinge {
    let at = |axial: f64, y: [f64; 2], z: [f64; 2]| HingeCapacity {
        axial,
        about_y: y,
        about_z: z,
    };
    InteractionHinge::new(HingeParams {
        capacity: vec![
            at(-3e6, [0.0, 0.0], [0.0, 0.0]),
            at(-1.2e6, [2.2e5, 2.6e5], [3.4e5, 3.0e5]),
            at(4e5, [0.0, 0.0], [0.0, 0.0]),
        ],
        exponent: 1.6,
        curve_y: vec![[0.0, 1.0], [0.01, 1.1], [0.03, 0.4], [0.06, 0.2]],
        curve_z: vec![[0.0, 1.0], [0.02, 1.05], [0.05, 0.3]],
        repeated,
    })
    .unwrap()
}

#[test]
fn hinge_stays_on_its_surface_and_follows_its_curve() {
    let hinge = hinge(0.3);
    let stiff = [6e7, 9e7];
    // One axis: moment = capacity · curve(plastic rotation), with P between two points.
    let capacity = 2.6e5 * (4e5 + 8e5) / 1.6e6;
    let r = hinge
        .respond(stiff, [0.0205, 0.0], -8e5, &[0.0; 4])
        .unwrap();
    let plastic = 0.0205 - r.moment[0] / stiff[0];
    let expected = capacity * (1.1 - 0.7 * (plastic - 0.01) / 0.02);
    assert!(
        (r.moment[0] / expected - 1.0).abs() < 1e-12,
        "{r:?} {expected}"
    );
    assert!((r.trial_state[0] - plastic).abs() < 1e-15);
    // A cycle inside the greatest rotation counts three tenths.
    let back = hinge
        .respond(stiff, [-0.005, 0.0], -8e5, &r.trial_state)
        .unwrap();
    let moved = r.trial_state[0] - back.trial_state[0];
    assert!(
        (back.trial_state[3] - 0.3 * moved).abs() < 1e-14,
        "{back:?}"
    );
    // Both axes and any history: derivatives against differences.
    let mut state = [0.0; 4];
    for (rotation, axial) in [
        ([0.012, -0.004], -9e5),
        ([0.02, -0.03], -1.4e6),
        ([-0.01, -0.02], -3e5),
        ([-0.05, 0.03], -1e6),
    ] {
        let r = hinge.respond(stiff, rotation, axial, &state).unwrap();
        let usage = hinge.usage(axial, r.moment, &r.trial_state);
        assert!((usage - 1.0).abs() < 1e-12, "{usage}");
        let moment = |d: [f64; 3]| {
            let turned = [rotation[0] + d[0], rotation[1] + d[1]];
            hinge
                .respond(stiff, turned, axial + d[2], &state)
                .unwrap()
                .moment
        };
        for j in 0..3 {
            let step = [1e-8, 1e-8, 1.0][j];
            let mut d = [0.0; 3];
            d[j] = step;
            let (more, less) = (moment(d), moment(d.map(|v| -v)));
            for i in 0..2 {
                let slope = (more[i] - less[i]) / (2.0 * step);
                let exact = if j < 2 { r.stiffness[i][j] } else { r.axial[i] };
                let scale = if j < 2 { stiff[i] } else { 1.0 };
                assert!(
                    (exact - slope).abs() < 1e-5 * scale,
                    "{i} {j}: {exact} {slope}"
                );
            }
        }
        state = r.trial_state;
    }
}

/// On a circle the moment follows the rotation, M = c·θ/|θ|, so a turn across it finds the
/// stiffness c/|θ|, and one along it finds none.
#[test]
fn hinge_keeps_the_stiffness_across_its_moment() {
    let hinge = InteractionHinge::new(HingeParams {
        capacity: vec![HingeCapacity {
            axial: 0.0,
            about_y: [2e5; 2],
            about_z: [2e5; 2],
        }],
        exponent: 2.0,
        curve_y: vec![[0.0, 1.0]],
        curve_z: vec![[0.0, 1.0]],
        repeated: 0.0,
    })
    .unwrap();
    let r = hinge
        .respond([8e7; 2], [0.02, 0.0], 0.0, &[0.0; 4])
        .unwrap();
    assert!((r.moment[0] - 2e5).abs() < 1e-9 && r.moment[1] == 0.0);
    assert!((r.stiffness[1][1] / (2e5 / 0.02) - 1.0).abs() < 1e-12);
    assert!(r.stiffness[0][0].abs() < 1e-6, "{r:?}");
}

#[test]
fn hinged_bar_reaches_its_mechanism_without_flexibility_of_its_own() {
    let hinge = Arc::new(
        InteractionHinge::new(HingeParams {
            capacity: vec![HingeCapacity {
                axial: 0.0,
                about_y: [3e5, 2e5],
                about_z: [4e5, 1e5],
            }],
            exponent: 2.0,
            curve_y: vec![[0.0, 1.0]],
            curve_z: vec![[0.0, 1.0]],
            repeated: 0.0,
        })
        .unwrap(),
    );
    let beam = EulerFrame3D::new(
        200e9,
        80e9,
        0.01,
        1e-5,
        8e-5,
        2e-4,
        0.0,
        [0.0, 0.0, 1.0],
        MomentReleases::default(),
    )
    .unwrap();
    let bar = PlasticFrame3D::elastic(&beam, false, 4.0).unwrap();
    let bar = bar.with_hinges([Some(hinge.clone()), Some(hinge)]).unwrap();
    assert_eq!(bar.kind(), "frame3d.euler_elastic");
    let params = ElementParams::default();
    let coords = [[0.0; 3], [4.0, 0.0, 0.0]];
    let ctx = ElementCtx {
        dim: Dim::D3,
        coords: &coords,
        params: &params,
    };
    let state = bar.initial_state();
    // Before yielding it is the elastic bar.
    let small: Vec<f64> = (0..12).map(|i| 1e-4 * f64::from(i * 5 % 7)).collect();
    let (a, b) = (
        bar.respond(&ctx, &small, &state).unwrap(),
        beam.respond(&ctx, &small, &[]).unwrap(),
    );
    for (a, b) in a.internal_force.iter().zip(&b.internal_force) {
        assert!((a - b).abs() < 1e-3, "{a} {b}");
    }
    // Sway along y: the shear is the sum of both plastic moments over the length, and each
    // sense has its own side of the capacity.
    for (sway, expected) in [(0.3, (4e5 + 1e5) / 4.0), (-0.3, -(4e5 + 1e5) / 4.0)] {
        let mut u = [0.0; 12];
        u[7] = sway;
        let r = bar.respond(&ctx, &u, &state).unwrap();
        assert!(
            (r.internal_force[7] / expected - 1.0).abs() < 1e-12,
            "{:?}",
            r.internal_force
        );
        let states = bar.hinge_states(&ctx, &u, &state, &[]).unwrap();
        assert!(
            states.iter().all(|s| (s.usage - 1.0).abs() < 1e-12),
            "{states:?}"
        );
        // The plastic rotation is the chord less the elastic rotation, 2 M L / 6 EI − M' L / 6 EI.
        let flexibility = 4.0 / (6.0 * 200e9 * 2e-4);
        let [i, j] = [states[0].moment[1], states[1].moment[1]];
        let turned = sway / 4.0 + (2.0 * -i - j) * flexibility;
        assert!(
            (states[0].plastic_rotation[1] - turned).abs() < 1e-12,
            "{states:?} {turned}"
        );
    }
    // Both planes with softening, second order, and loads: consistent derivatives.
    let hinge = Arc::new(self::hinge(0.5));
    let bar = PlasticFrame3D::elastic(&beam, true, 3.0).unwrap();
    let bar = bar.with_hinges([Some(hinge), None]).unwrap();
    let u = [
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.0004, 0.05, -0.03, 0.002, 0.01, -0.004,
    ];
    let response = bar
        .respond(&context(&params), &u, &bar.initial_state())
        .unwrap();
    assert!(response.trial_state.iter().any(|v| v.abs() > 0.01));
}

#[test]
fn a_hinge_works_with_the_mean_of_its_moments() {
    // A cantilever whose free end turns with the moment, so that it has no shear: the moment
    // is `EI/L` by the elastic rotation, here 15 MN·m, and what is left is of the hinge.
    let (length, stiffness, strength) = (2.0, 200e9 * 1.5e-4 / 2.0, 6e4);
    let bar = |curve: Vec<[f64; 2]>| {
        let hinge = InteractionHinge::new(HingeParams {
            capacity: vec![HingeCapacity {
                axial: 0.0,
                about_y: [strength; 2],
                about_z: [strength; 2],
            }],
            exponent: 2.0,
            curve_y: curve.clone(),
            curve_z: curve,
            repeated: 0.0,
        });
        let up = [0.0, 0.0, 1.0];
        let beam = EulerFrame3D::new(
            200e9,
            80e9,
            0.01,
            1e-5,
            1.5e-4,
            1.5e-4,
            0.0,
            up,
            MomentReleases::default(),
        );
        let bar = PlasticFrame3D::elastic(&beam.unwrap(), false, length).unwrap();
        bar.with_hinges([Some(Arc::new(hinge.unwrap())), None])
            .unwrap()
    };
    let params = ElementParams::default();
    let coords = [[0.0; 3], [length, 0.0, 0.0]];
    let ctx = ElementCtx {
        dim: Dim::D3,
        coords: &coords,
        params: &params,
    };
    // States after a uniform moment, with this much turned in the hinge.
    let bent = |bar: &PlasticFrame3D, axis: usize, state: &[f64], moment: f64, plastic: f64| {
        let turn = moment / stiffness;
        let mut u = [0.0; 12];
        u[10 + axis] = turn + plastic;
        // The far end moves as the rotated chord of an arc.
        let side = length * (plastic + turn / 2.0);
        u[if axis == 0 { 8 } else { 7 }] = if axis == 0 { -side } else { side };
        let found = bar.respond(&ctx, &u, state).unwrap();
        assert!((found.internal_force[10 + axis] - moment).abs() < 1e-6 * strength);
        found.trial_state
    };
    let flat = bar(vec![[0.0, 1.0]]);
    let falls = bar(vec![[0.0, 1.0], [0.04, 0.5]]);
    for axis in [0, 1] {
        for sense in [1.0, -1.0] {
            let work = |bar: &PlasticFrame3D, steps: &[[f64; 2]]| -> f64 {
                let mut state = bar.initial_state();
                let steps = steps.iter().map(|[moment, plastic]| {
                    let next = bent(bar, axis, &state, sense * moment, sense * plastic);
                    let [work, damped] = bar.hinge_work(&state, &next).unwrap();
                    assert_eq!(damped, 0.0);
                    state = next;
                    work
                });
                steps.sum()
            };
            let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-3, "{a} {b}");
            // Elastic; then the step that yields, (45 + 60)/2 · 0.002; and 60 · 0.02 more.
            close(work(&flat, &[[45e3, 0.0]]), 0.0);
            close(work(&flat, &[[45e3, 0.0], [6e4, 0.002]]), 105.0);
            close(
                work(&flat, &[[45e3, 0.0], [6e4, 0.002], [6e4, 0.022]]),
                1305.0,
            );
            // Unloading gives nothing back.
            close(
                work(&flat, &[[6e4, 0.0], [6e4, 0.02], [-3e4, 0.02]]),
                1200.0,
            );
            // Down to three quarters of its strength: 60 · 0.02 · (1 + 0.75)/2.
            close(work(&falls, &[[6e4, 0.0], [45e3, 0.02]]), 1050.0);
        }
    }
    let plain = EulerFrame3D::new(
        200e9,
        80e9,
        0.01,
        1e-5,
        1.5e-4,
        1.5e-4,
        0.0,
        [0.0, 0.0, 1.0],
        MomentReleases::default(),
    );
    assert_eq!(plain.unwrap().hinge_work(&[], &[]).unwrap(), [0.0; 2]);
}

/// Bar with unequal hinges that lose strength, their strength at N = 0, and its damping, s.
fn damped(second_order: bool, time: f64) -> PlasticFrame3D {
    let hinge = |strength: f64| {
        let point = |axial: f64, part: f64| HingeCapacity {
            axial,
            about_y: [part * strength, 0.8 * part * strength],
            about_z: [0.7 * part * strength, 0.9 * part * strength],
        };
        let hinge = InteractionHinge::new(HingeParams {
            capacity: vec![point(-2e6, 0.1), point(0.0, 1.0), point(1e6, 0.1)],
            exponent: 1.6,
            curve_y: vec![[0.0, 1.0], [0.05, 1.1], [0.2, 0.5]],
            curve_z: vec![[0.0, 1.0], [0.3, 0.6]],
            repeated: 0.3,
        });
        Some(Arc::new(hinge.unwrap()))
    };
    let free = MomentReleases::default();
    let beam = EulerFrame3D::new(200e9, 80e9, 0.01, 1e-5, 1.5e-4, 0.8e-4, 0.0, UP, free);
    let bar = PlasticFrame3D::elastic(&beam.unwrap(), second_order, 3.0).unwrap();
    let bar = bar.with_hinges([hinge(6e4), hinge(9e4)]).unwrap();
    bar.with_damping(time).unwrap()
}

#[test]
fn the_damping_between_the_hinges_has_consistent_derivatives() {
    let params = ElementParams::default();
    let ctx = context(&params);
    let (time, step) = (4e-3, 5e-3);
    let rate = 2.0 / step;
    let base = [
        1e-3, -2e-3, 1.5e-3, 4e-3, -6e-3, 5e-3, 2e-3, 3e-3, -1e-3, -3e-3, 7e-3, 9e-3,
    ];
    let speed = [
        0.02, -0.05, 0.03, 0.1, -0.3, 0.2, 0.01, 0.04, -0.02, -0.1, 0.4, 0.5,
    ];
    for second_order in [false, true] {
        for size in [0.02, 1.0, 4.0] {
            let bar = damped(second_order, time);
            let u = base.map(|v| size * v);
            let state = bar.initial_state();
            let found = |u: &[f64]| {
                let moved = u.iter().zip(base).zip(speed);
                let velocity: Vec<_> = moved
                    .map(|((u, b), v)| size * v + rate * (u - size * b))
                    .collect();
                let moving = Moving {
                    velocity: &velocity,
                    step,
                    rate,
                };
                let found = bar.respond_moving(&ctx, u, &state, &loads(0.3), &moving);
                let (response, mut more) = found.unwrap();
                // Nothing if no hinge turns.
                more.resize(12, 0.0);
                (response, more)
            };
            let force = |u: &[f64]| -> Vec<f64> {
                let (response, more) = found(u);
                let sums = response.internal_force.iter().zip(more);
                sums.map(|(a, b)| a + b).collect()
            };
            let columns: Vec<Vec<f64>> = (0..12)
                .map(|j| {
                    let (mut a, mut b) = (u, u);
                    a[j] += 1e-8;
                    b[j] -= 1e-8;
                    let (a, b) = (force(&a), force(&b));
                    a.iter().zip(b).map(|(a, b)| (a - b) / 2e-8).collect()
                })
                .collect();
            let (response, more) = found(&u);
            let turned = more.iter().any(|f| f.abs() > 100.0);
            assert_eq!(turned, size > 0.5, "{size} {more:?}");
            let most = columns
                .iter()
                .flatten()
                .fold(0.0_f64, |m, v| m.max(v.abs()));
            for (i, j) in (0..144).map(|k| (k / 12, k % 12)) {
                let slope = (columns[j][i] + columns[i][j]) / 2.0;
                let k = response.tangent.get(i, j).unwrap();
                assert!(
                    (k - slope).abs() < 1e-5 * most,
                    "{second_order} {size} {i} {j}: {k} {slope} of {most}"
                );
            }
            let hinges = bar.hinge_states(&ctx, &u, &response.trial_state, &loads(0.3));
            for hinge in hinges.unwrap() {
                assert!(hinge.usage < 1.0 + 1e-9, "{}", hinge.usage);
                assert!((hinge.usage > 1.0 - 1e-9) == (hinge.traveled > 0.0));
            }
        }
    }
}
