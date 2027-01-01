//! SOURCE: own derivation, provenance/ENG-ELM-018.md. No published values or oracles.
use engine_contracts::{Element, ElementCtx, ElementParams, MemberLoad, SurfaceElement};
use engine_core::math;
use engine_core::Dim;
use engine_elements_shell::second_order::SecondOrderSlab;
use engine_elements_shell::section::{Section, Stiffness};
use engine_elements_shell::{Shell, Slab, Triangle};

/// Out of its mean plane, without right angles, in a skew position.
const WARPED: [[f64; 3]; 4] = [
    [0.0, 0.0, 0.0],
    [1.1, 0.1, 0.3],
    [1.0, 0.9, 0.5],
    [-0.1, 1.0, 0.1],
];
/// The same in its plane.
const FLAT: [[f64; 3]; 4] = [
    [0.0, 0.0, 0.0],
    [1.1, 0.1, 0.0],
    [1.0, 0.9, 0.0],
    [-0.1, 1.0, 0.0],
];

/// Orthotropic and off the plane of its nodes: forces and moments are coupled.
fn section() -> Section {
    let membrane = [[6e9, 1e9, 0.0], [1e9, 4e9, 0.0], [0.0, 0.0, 2e9]];
    let coupling = membrane.map(|row| row.map(|v| 0.03 * v));
    let bending = membrane.map(|row| row.map(|v| 0.004 * v));
    let shear = [[1.5e9, 0.2e9], [0.2e9, 1.1e9]];
    let stiffness = Stiffness {
        membrane,
        coupling,
        bending,
        shear,
    };
    Section::from_stiffness(&stiffness, Default::default()).unwrap()
}

fn slabs() -> [Slab; 2] {
    let axis = Some([1.0, 0.2, 0.1]);
    let triangle = Triangle::with_section(section(), axis).unwrap();
    [
        Slab::Quad(Shell::with_section(section(), axis).unwrap()),
        Slab::Triangle(triangle.beside_quads([false, true, false])),
    ]
}

fn ctx<'a>(coords: &'a [[f64; 3]], params: &'a ElementParams) -> ElementCtx<'a> {
    ElementCtx {
        dim: Dim::D3,
        coords,
        params,
    }
}

fn most(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |m, v| m.max(v.abs()))
}

#[test]
fn the_tangent_is_the_derivative_of_the_force_and_rest_is_the_linear_shell() {
    let params = ElementParams::default();
    let shape = [
        3.0, -2.0, 1.0, 0.4, 0.9, -0.7, 1.4, 2.2, -1.9, 0.8, -1.1, 0.5,
    ];
    for slab in slabs() {
        let own = SecondOrderSlab::new(slab);
        let ctx = ctx(&WARPED[..slab.n_nodes()], &params);
        let size = 6 * slab.n_nodes();
        let displacement = |scale: f64| -> Vec<f64> {
            (0..size)
                .map(|i| scale * shape[(5 * i + i / 6) % 12])
                .collect()
        };
        let state = own.initial_state();
        let linear = slab.respond(&ctx, &vec![0.0; size], &[]).unwrap().tangent;
        let still = own.respond(&ctx, &vec![0.0; size], &state).unwrap();
        let greatest = most(linear.values());
        for (a, b) in still.tangent.values().iter().zip(linear.values()) {
            assert!((a - b).abs() < 1e-14 * greatest, "{a} {b}");
        }
        for scale in [0.02, -0.02] {
            let u = displacement(scale);
            let here = own.respond(&ctx, &u, &state).unwrap();
            // Only the geometry moves it away from the linear one.
            let moved = here.tangent.values().iter().zip(linear.values());
            let moved: Vec<_> = moved.map(|(a, b)| a - b).collect();
            assert!(most(&moved) > 0.02 * greatest);
            for j in 0..size {
                let at = |step: f64| {
                    let mut u = u.clone();
                    u[j] += step;
                    own.respond(&ctx, &u, &state).unwrap().internal_force
                };
                let (up, down) = (at(1e-6), at(-1e-6));
                for i in 0..size {
                    let slope = (up[i] - down[i]) / 2e-6;
                    let found = here.tangent.get(i, j).unwrap();
                    assert!(
                        (slope - found).abs() < 1e-8 * greatest,
                        "{scale} {i} {j}: {slope} {found}"
                    );
                }
            }
            for axis in 0..3 {
                let forces = here.internal_force.chunks_exact(6);
                let sum: f64 = forces.map(|node| node[axis]).sum();
                assert!(sum.abs() < 1e-10 * most(&here.internal_force), "{sum}");
            }
        }
    }
}

/// Heat in the plane and across the thickness, different along each axis.
fn heated(factor: f64) -> [MemberLoad; 1] {
    [MemberLoad::SurfaceStrain {
        membrane: [4e-3, 1e-3, -6e-4],
        curvature: [2e-2, -1e-2, 5e-3],
    }
    .scaled(factor)
    .unwrap()]
}

#[test]
fn a_free_strain_has_consistent_derivatives_and_the_forces_of_the_linear_shell() {
    let params = ElementParams::default();
    let shape = [
        3.0, -2.0, 1.0, 0.4, 0.9, -0.7, 1.4, 2.2, -1.9, 0.8, -1.1, 0.5,
    ];
    for slab in slabs() {
        let own = SecondOrderSlab::new(slab);
        let ctx = ctx(&WARPED[..slab.n_nodes()], &params);
        let size = 6 * slab.n_nodes();
        let state = own.initial_state();
        let respond = |u: &[f64], factor: f64| {
            own.respond_loaded(&ctx, u, &state, &heated(factor), &heated(1.0))
                .unwrap()
        };
        let load = slab.load_vector(&ctx, &heated(1.0)[0]).unwrap();
        // Held, all of it is in the load: nothing else pushes the nodes.
        let (none, flat) = (vec![0.0; size], self::ctx(&FLAT[..slab.n_nodes()], &params));
        let still = own.respond_loaded(&flat, &none, &state, &heated(1.0), &[]);
        let still = still.unwrap().0;
        assert!(most(&still.internal_force) < 1e-12 * most(&load));
        let held = slab.recover_loaded_surface(&flat, &none, &heated(1.0));
        let held = held.unwrap();
        let found = own.recover_state(&flat, &none, &still.trial_state, &heated(1.0));
        let found = found.unwrap();
        for (a, b) in found.iter().zip(&held) {
            for (a, b) in a.resultants.iter().zip(b.resultants) {
                assert!((a - b).abs() < 1e-9 * most(&held[0].resultants), "{a} {b}");
            }
        }
        let u: Vec<_> = (0..size)
            .map(|i| 0.02 * shape[(5 * i + i / 6) % 12])
            .collect();
        let (here, rate) = respond(&u, 1.0);
        let greatest = most(here.tangent.values());
        for j in 0..size {
            let at = |step: f64| {
                let mut u = u.clone();
                u[j] += step;
                respond(&u, 1.0).0.internal_force
            };
            let (up, down) = (at(1e-6), at(-1e-6));
            for i in 0..size {
                let slope = (up[i] - down[i]) / 2e-6;
                let found = here.tangent.get(i, j).unwrap();
                assert!((slope - found).abs() < 1e-8 * greatest, "{i} {j}");
            }
        }
        let (up, down) = (respond(&u, 1.01).0, respond(&u, 0.99).0);
        assert!(most(&rate) > 1e-3 * most(&load), "{rate:?}");
        for i in 0..size {
            let slope = (up.internal_force[i] - down.internal_force[i]) / 0.02;
            assert!(
                (slope - rate[i]).abs() < 1e-6 * most(&rate),
                "{i}: {slope} {}",
                rate[i]
            );
        }
    }
}

/// `εx + ½(u,x² + …)` is half of the change of the squared lengths, so an element that turns
/// as a solid has no membrane force whatever the angle, and one that stretches has an exact one.
#[test]
fn a_large_turn_has_no_membrane_force_and_a_stretch_has_the_exact_one() {
    let params = ElementParams::default();
    let quad = Slab::Quad(Shell::new(30e9, 0.2, 0.2, 0.0, Some([1.0, 0.0, 0.0])).unwrap());
    let triangle = Triangle::new(30e9, 0.2, 0.2, 0.0, Some([1.0, 0.0, 0.0])).unwrap();
    for slab in [quad, Slab::Triangle(triangle)] {
        let own = SecondOrderSlab::new(slab);
        let nodes = &FLAT[..slab.n_nodes()];
        let ctx = ctx(nodes, &params);
        for angle in [0.3, -0.7] {
            for (in_plane, stretch) in [(true, 1.0), (false, 1.0), (true, 1.01), (false, 0.99)] {
                let (c, s) = (math::cos(angle), math::sin(angle));
                let mut u = vec![];
                for [x, y, _] in nodes {
                    let long = stretch * x;
                    u.extend(if in_plane {
                        // The tie takes the turn from the mean of u,y and v,x.
                        let turn = s * (1.0 + stretch) / 2.0;
                        [
                            c * long - s * y - x,
                            s * long + c * y - y,
                            0.0,
                            0.0,
                            0.0,
                            turn,
                        ]
                    } else {
                        [c * long - x, 0.0, s * long, 0.0, -s * stretch, 0.0]
                    });
                }
                let response = own.respond(&ctx, &u, &vec![0.0; own.state_len()]).unwrap();
                let points = own
                    .recover_state(&ctx, &u, &response.trial_state, &[])
                    .unwrap();
                let strain = (stretch * stretch - 1.0) / 2.0;
                let force = 30e9 * 0.2 / 0.96 * strain;
                for point in points {
                    let [x, y, xy] = [0, 1, 2].map(|i| point.resultants[i]);
                    for (found, exact) in [(x, force), (y, 0.2 * force), (xy, 0.0)] {
                        assert!((found - exact).abs() < 1.0, "{angle} {found} {exact}");
                    }
                }
            }
        }
    }
}
