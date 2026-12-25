//! Plane and axisymmetric elastic elements against exact solutions and published targets.
mod common;
use common::*;
use engine_core::math;
use engine_elements_solid::*;
use engine_linalg::{DMat, LinAlgBackend, ReferenceBackend, SymMatrix};
use std::sync::Arc;

const CELLS: [Cell; 4] = [Cell::Quad4, Cell::Quad8, Cell::Quad8Reduced, Cell::Tri6];
const STRESS: Domain = Domain::PlaneStress { thickness: 0.3 };
const STRAIN: Domain = Domain::PlaneStrain { thickness: 2.0 };

/// Unit square turned into a crooked one, away from the axis of revolution.
fn crooked(a: f64, b: f64) -> [f64; 2] {
    let s = 0.12 * math::sin(PI * a) * math::sin(PI * b);
    [
        1.0 + 2.0 * a + 2.0 * s * (1.0 + a),
        0.5 + 1.3 * b - s * (2.0 - b) + 0.2 * a * b,
    ]
}

#[test]
fn a_distorted_patch_keeps_a_uniform_stress() {
    let (e, nu) = (30e9, 0.3);
    let (a, b, c, d) = (1e-3, 2e-3, 5e-4, -7e-4);
    for cell in CELLS {
        for domain in [STRESS, STRAIN, Domain::Axisymmetric] {
            let (mut nodes, cells) = grid(cell, [3, 3], crooked);
            straighten(&mut nodes, &cells);
            let mesh = Mesh::new(domain, nodes, cells).unwrap();
            let shear = e / 2.0 / (1.0 + nu);
            let lame = e * nu / (1.0 + nu) / (1.0 - 2.0 * nu);
            // Radius times a uniform strain and height times another, or any linear field.
            let turning = domain == Domain::Axisymmetric;
            let (b, c) = if turning { (0.0, 0.0) } else { (b, c) };
            let zz = match domain {
                Domain::PlaneStress { .. } => -lame * (a + d) / (lame + 2.0 * shear),
                Domain::PlaneStrain { .. } => 0.0,
                _ => a,
            };
            let volume = lame * (a + d + zz);
            let expected = [
                volume + 2.0 * shear * a,
                volume + 2.0 * shear * d,
                volume + 2.0 * shear * zz,
                shear * (b + c),
                0.0,
                0.0,
            ];
            let mut supports = Vec::new();
            for (element, face) in mesh.boundary_faces() {
                for n in mesh.face_nodes(element, face).unwrap() {
                    let [x, y, _] = mesh.nodes()[n];
                    supports.push(hold(n, 0, a * x + b * y));
                    supports.push(hold(n, 1, c * x + d * y));
                }
            }
            let problem = SolidProblem::new(mesh, &[elastic(e, nu)], &supports).unwrap();
            let state = solve(&problem, &Default::default());
            for p in state.points.iter().flatten() {
                for (s, x) in p.stress.iter().zip(expected) {
                    assert!((s - x).abs() < 1e-11 * e * 1e-3, "{cell:?} {domain:?}");
                }
            }
            assert!(problem.smooth(&state).relative_error < 1e-12);
        }
    }
}

#[test]
fn only_rigid_motions_have_no_stiffness() {
    for cell in CELLS {
        for (domain, rigid) in [(STRESS, 3), (STRAIN, 3), (Domain::Axisymmetric, 1)] {
            let (nodes, cells) = grid(cell, [1, 1], crooked);
            let coords: Vec<_> = cells[0].nodes.iter().map(|&n| nodes[n]).collect();
            let element = SolidElement::new(cell, domain, &coords, &elastic(1.0, 0.3)).unwrap();
            let n = element.n_dofs();
            let identity = (0..n * n).map(|i| f64::from(i % (n + 1) == 0)).collect();
            let spectrum = ReferenceBackend
                .generalized_eigen(
                    &SymMatrix::new(element.stiffness().unwrap()).unwrap(),
                    &SymMatrix::new(DMat::new(n, n, identity).unwrap()).unwrap(),
                )
                .unwrap()
                .eigenvalues;
            // 2 × 2 points leave one more motion to a lonely eight-node element.
            let free = rigid + usize::from(cell == Cell::Quad8Reduced);
            let largest = spectrum[n - 1];
            if domain != Domain::Axisymmetric || cell != Cell::Quad8Reduced {
                assert!(spectrum[free - 1].abs() < 1e-13 * largest, "{cell:?}");
            }
            assert!(
                spectrum[free] > 1e-5 * largest,
                "{cell:?} {domain:?} {spectrum:?}"
            );
        }
    }
}

/// Thick tube under inner pressure: error of the inner displacement and of the stresses.
fn tube(cell: Cell, domain: Domain, n: usize, nu: f64) -> [f64; 2] {
    let (a, b, q, e) = (1.0, 2.0, 1e6, 10e9);
    let turning = domain == Domain::Axisymmetric;
    let radius = |x: [f64; 3]| {
        if turning {
            x[0]
        } else {
            math::hypot(x[0], x[1])
        }
    };
    let (mut nodes, cells) = if turning {
        grid(cell, [n, 1], |s, t| [a + (b - a) * s, 0.3 * t])
    } else {
        grid(cell, [n, n], |s, t| {
            let r = a + (b - a) * s;
            let (sin, cos) = math::sin_cos(0.5 * PI * t);
            [r * cos, r * sin]
        })
    };
    nodes.iter_mut().flatten().for_each(|x| {
        if x.abs() < 1e-12 {
            *x = 0.0;
        }
    });
    let mesh = Mesh::new(domain, nodes, cells).unwrap();
    let mut supports = Vec::new();
    for (k, x) in mesh.nodes().iter().enumerate() {
        for axis in 0..2 {
            let slides = if turning {
                axis == 1 && (x[1] == 0.0 || near(x[1], 0.3))
            } else {
                x[axis] == 0.0
            };
            if slides {
                supports.push(hold(k, axis, 0.0));
            }
        }
    }
    let faces = mesh
        .faces_where(|x| radius(x) < a + 1e-6)
        .into_iter()
        .map(|(c, f)| (c, f, FaceLoad::Pressure(vec![q])))
        .collect();
    let problem = SolidProblem::new(mesh, &[elastic(e, nu)], &supports).unwrap();
    let state = solve(
        &problem,
        &SolidLoads {
            faces,
            ..Default::default()
        },
    );
    // Lamé, with the ends held.
    let k = q * a * a / (b * b - a * a);
    let u = (1.0 + nu) / e * k * ((1.0 - 2.0 * nu) * a + b * b / a);
    let stress = stress_error(&problem, &state, |x| {
        let r = radius(x);
        let (radial, hoop) = (k * (1.0 - b * b / r / r), k * (1.0 + b * b / r / r));
        let axial = 2.0 * nu * k;
        if turning {
            return [radial, axial, hoop, 0.0, 0.0, 0.0];
        }
        let (c, s) = (x[0] / r, x[1] / r);
        [
            radial * c * c + hoop * s * s,
            radial * s * s + hoop * c * c,
            axial,
            (radial - hoop) * s * c,
            0.0,
            0.0,
        ]
    });
    let inner = state.displacements[2 * node_at(problem.mesh(), [a, 0.0, 0.0])];
    [(inner / u - 1.0).abs(), stress]
}

#[test]
fn a_thick_tube_converges_to_lame_also_when_nearly_incompressible() {
    // Error of displacement and stress with 8 divisions, and least order of both from 8 to
    // 16. The reduced element is exact at the nodes of the ring, so its order says nothing.
    let cases = [
        (Cell::Quad4, 3.3e-3, 0.12, [1.9, 0.95]),
        (Cell::Quad8Reduced, 1.5e-5, 5e-5, [0.0, 2.9]),
        (Cell::Tri6, 1.8e-4, 2.6e-3, [1.6, 0.9]),
    ];
    for nu in [0.3, 0.4999] {
        for domain in [STRAIN, Domain::Axisymmetric] {
            for (cell, u, s, order) in cases {
                let (coarse, fine) = (tube(cell, domain, 8, nu), tube(cell, domain, 16, nu));
                assert!(coarse[0] < u && coarse[1] < s, "{cell:?} {coarse:?}");
                for k in 0..2 {
                    let measured = math::log2(coarse[k] / fine[k]);
                    assert!(
                        measured > order[k] || order[k] == 0.0,
                        "{cell:?} {domain:?} {measured}"
                    );
                }
            }
        }
    }
    let q8 = [8, 16].map(|n| tube(Cell::Quad8, STRAIN, n, 0.3));
    assert!(q8[1][0] < 1e-8 && math::log2(q8[0][1] / q8[1][1]) > 1.9);
}

#[test]
fn a_hole_in_a_plate_concentrates_the_stress_as_kirsch_says() {
    // Quarter plate cut at 4 radii, with the exact stresses applied on the cut.
    let kirsch = |x: [f64; 3]| -> Voigt {
        let (r2, t) = (x[0] * x[0] + x[1] * x[1], math::atan2(x[1], x[0]));
        let (i2, i4) = (1.0 / r2, 1.0 / r2 / r2);
        let (c2, c4) = (math::cos(2.0 * t), math::cos(4.0 * t));
        let (s2, s4) = (math::sin(2.0 * t), math::sin(4.0 * t));
        [
            1.0 - i2 * (1.5 * c2 + c4) + 1.5 * i4 * c4,
            -i2 * (0.5 * c2 - c4) - 1.5 * i4 * c4,
            0.0,
            -i2 * (0.5 * s2 + s4) + 1.5 * i4 * s4,
            0.0,
            0.0,
        ]
    };
    for (cell, limit) in [
        (Cell::Quad4, 0.025),
        (Cell::Quad8, 0.01),
        (Cell::Quad8Reduced, 0.01),
        (Cell::Tri6, 0.01),
    ] {
        let mut mesh = grid(cell, [16, 16], |s, t| {
            let (sin, cos) = math::sin_cos(0.5 * PI * t);
            // Finer near the hole.
            let r = math::powf(4.0, s);
            [r * cos, r * sin]
        });
        mesh.0.iter_mut().flatten().for_each(|x| {
            if x.abs() < 1e-12 {
                *x = 0.0;
            }
        });
        let mesh = Mesh::new(Domain::PlaneStress { thickness: 1.0 }, mesh.0, mesh.1).unwrap();
        let mut supports = Vec::new();
        for (k, x) in mesh.nodes().iter().enumerate() {
            supports.extend((0..2).filter(|&a| x[a] == 0.0).map(|a| hold(k, a, 0.0)));
        }
        let faces = mesh
            .faces_where(|x| math::hypot(x[0], x[1]) > 4.0 - 1e-6)
            .into_iter()
            .map(|(c, f)| {
                let traction = mesh
                    .face_nodes(c, f)
                    .unwrap()
                    .into_iter()
                    .map(|n| {
                        let x = mesh.nodes()[n];
                        let s = kirsch(x);
                        let (nx, ny) = (x[0] / 4.0, x[1] / 4.0);
                        [s[0] * nx + s[3] * ny, s[3] * nx + s[1] * ny, 0.0]
                    })
                    .collect();
                (c, f, FaceLoad::Traction(traction))
            })
            .collect();
        let problem = SolidProblem::new(mesh, &[elastic(1e3, 0.3)], &supports).unwrap();
        let state = solve(
            &problem,
            &SolidLoads {
                faces,
                ..Default::default()
            },
        );
        let top = stress_at(&problem, &state, [0.0, 1.0, 0.0])[0];
        let side = stress_at(&problem, &state, [1.0, 0.0, 0.0])[1];
        assert!((top / 3.0 - 1.0).abs() < limit, "{cell:?} {top}");
        assert!((side + 1.0).abs() < 3.0 * limit, "{cell:?} {side}");
    }
}

#[test]
fn a_beam_one_element_deep_bends_without_locking() {
    // Pure bending by a linear traction at the free end: v = M L²/2EI.
    let (length, depth, e) = (10.0, 1.0, 1e7);
    for (domain, nu, modulus) in [
        (Domain::PlaneStress { thickness: 1.0 }, 0.3, e),
        (
            Domain::PlaneStrain { thickness: 1.0 },
            0.4999,
            e / (1.0 - 0.4999 * 0.4999),
        ),
    ] {
        for cell in CELLS {
            let mesh = mesh(
                domain,
                grid(cell, [5, 1], |a, b| [length * a, depth * (b - 0.5)]),
            );
            let mut supports = vec![hold(node_at(&mesh, [0.0, -0.5, 0.0]), 1, 0.0)];
            supports.extend(
                mesh.nodes_where(|x| x[0] == 0.0)
                    .into_iter()
                    .map(|n| hold(n, 0, 0.0)),
            );
            let faces = mesh
                .faces_where(|x| near(x[0], length))
                .into_iter()
                .map(|(c, f)| {
                    let values = mesh
                        .face_nodes(c, f)
                        .unwrap()
                        .iter()
                        .map(|&n| [-2.0 * mesh.nodes()[n][1], 0.0, 0.0])
                        .collect();
                    (c, f, FaceLoad::Traction(values))
                })
                .collect();
            let problem = SolidProblem::new(mesh, &[elastic(e, nu)], &supports).unwrap();
            let state = solve(
                &problem,
                &SolidLoads {
                    faces,
                    ..Default::default()
                },
            );
            let tip = state.displacements[2 * node_at(problem.mesh(), [length, -0.5, 0.0]) + 1];
            let exact = 2.0 / modulus * length * length / 2.0;
            assert!((tip / exact - 1.0).abs() < 1e-6, "{cell:?} {}", tip / exact);
        }
    }
}

#[test]
fn cook_membrane_and_its_error_estimate() {
    // 23.96 is the usual reference of the vertical displacement in the middle of the free side.
    for (cell, limit) in [
        (Cell::Quad4, 0.012),
        (Cell::Quad8, 0.004),
        (Cell::Quad8Reduced, 0.004),
        (Cell::Tri6, 0.002),
    ] {
        let mut estimates = Vec::new();
        for n in [4, 8] {
            let mesh = mesh(
                Domain::PlaneStress { thickness: 1.0 },
                grid(cell, [n, n], |a, b| {
                    [48.0 * a, 44.0 * a + b * (44.0 - 28.0 * a)]
                }),
            );
            let supports: Vec<_> = mesh
                .nodes_where(|x| x[0] == 0.0)
                .into_iter()
                .flat_map(|n| [hold(n, 0, 0.0), hold(n, 1, 0.0)])
                .collect();
            let faces = mesh
                .faces_where(|x| near(x[0], 48.0))
                .into_iter()
                .map(|(c, f)| (c, f, FaceLoad::Traction(vec![[0.0, 1.0 / 16.0, 0.0]])))
                .collect();
            let problem = SolidProblem::new(mesh, &[elastic(1.0, 1.0 / 3.0)], &supports).unwrap();
            let state = solve(
                &problem,
                &SolidLoads {
                    faces,
                    ..Default::default()
                },
            );
            estimates.push(problem.smooth(&state).relative_error);
            if n == 8 {
                let v = state.displacements[2 * node_at(problem.mesh(), [48.0, 52.0, 0.0]) + 1];
                assert!((v / 23.96 - 1.0).abs() < limit, "{cell:?} {v}");
                let up: f64 = (0..problem.mesh().nodes().len())
                    .map(|n| state.reactions[2 * n + 1])
                    .sum();
                assert!((up + 1.0).abs() < 1e-9, "{up}");
            }
        }
        assert!(estimates[1] < 0.65 * estimates[0], "{estimates:?}");
    }
}

#[test]
fn nafems_elliptic_membrane() {
    // LE1: quarter of a plate between two ellipses, 10 MPa outwards on the outer one. The
    // target is 92.7 MPa of σyy at (2, 0).
    for (cell, limit) in [
        (Cell::Quad4, 0.05),
        (Cell::Quad8, 0.01),
        (Cell::Quad8Reduced, 0.01),
        (Cell::Tri6, 0.01),
    ] {
        let mut mesh = grid(cell, [12, 18], |s, t| {
            let (sin, cos) = math::sin_cos(0.5 * PI * t);
            let s = s * (0.6 + 0.4 * s);
            [(2.0 + 1.25 * s) * cos, (1.0 + 1.75 * s) * sin]
        });
        mesh.0.iter_mut().flatten().for_each(|x| {
            if x.abs() < 1e-12 {
                *x = 0.0;
            }
        });
        let mesh = Mesh::new(Domain::PlaneStress { thickness: 0.1 }, mesh.0, mesh.1).unwrap();
        let mut supports = Vec::new();
        for (k, x) in mesh.nodes().iter().enumerate() {
            supports.extend((0..2).filter(|&a| x[a] == 0.0).map(|a| hold(k, a, 0.0)));
        }
        let outer = |x: [f64; 3]| {
            let (p, q) = (x[0] / 3.25, x[1] / 2.75);
            p * p + q * q > 1.0 - 1e-6
        };
        let faces = mesh
            .faces_where(outer)
            .into_iter()
            .map(|(c, f)| (c, f, FaceLoad::Pressure(vec![-10e6])))
            .collect();
        let problem = SolidProblem::new(mesh, &[elastic(210e9, 0.3)], &supports).unwrap();
        let state = solve(
            &problem,
            &SolidLoads {
                faces,
                ..Default::default()
            },
        );
        let s = stress_at(&problem, &state, [2.0, 0.0, 0.0])[1];
        assert!((s / 92.7e6 - 1.0).abs() < limit, "{cell:?} {s}");
    }
}

#[test]
fn nafems_tapered_membrane_vibrates_at_the_published_frequencies() {
    // FV32: 10 m long, 5 m deep at the clamped side and 1 m at the other.
    let targets = [44.623, 130.03, 162.70, 246.05, 379.90, 391.44];
    let steel = SolidMaterial::new(
        Arc::new(Elastic::isotropic(200e9, 0.3).unwrap()),
        8000.0,
        0.0,
    )
    .unwrap();
    for (cell, n) in [
        (Cell::Quad4, [24, 12]),
        (Cell::Quad8, [12, 6]),
        (Cell::Tri6, [12, 6]),
    ] {
        let mesh = mesh(
            Domain::PlaneStress { thickness: 0.05 },
            grid(cell, n, |a, b| [10.0 * a, (b - 0.5) * (5.0 - 4.0 * a)]),
        );
        let supports: Vec<_> = mesh
            .nodes_where(|x| x[0] == 0.0)
            .into_iter()
            .flat_map(|n| [hold(n, 0, 0.0), hold(n, 1, 0.0)])
            .collect();
        let problem = SolidProblem::new(mesh, std::slice::from_ref(&steel), &supports).unwrap();
        for kind in [MassKind::Consistent, MassKind::Lumped] {
            let found = problem.modes(kind, 6).unwrap().frequencies;
            for (f, t) in found.iter().zip(targets) {
                assert!((f / t - 1.0).abs() < 0.015, "{cell:?} {kind:?} {f} {t}");
            }
        }
    }
}

#[test]
fn loads_have_the_exact_resultant_and_moment() {
    let steel =
        SolidMaterial::new(Arc::new(Elastic::isotropic(1.0, 0.3).unwrap()), 7.0, 0.0).unwrap();
    // Trapezoid (0,0) (2,0) (3,2) (0.5,2): area 4.5, side 1-2 inclined.
    let corners = [[0.0, 0.0], [2.0, 0.0], [3.0, 2.0], [0.5, 2.0]];
    for cell in [Cell::Quad4, Cell::Quad8] {
        let (nodes, _) = grid(cell, [1, 1], |a, b| {
            let w = [(1.0 - a) * (1.0 - b), a * (1.0 - b), a * b, (1.0 - a) * b];
            std::array::from_fn(|k| (0..4).map(|i| w[i] * corners[i][k]).sum())
        });
        let element = SolidElement::new(cell, STRAIN, &nodes, &steel).unwrap();
        let sum = |f: &[f64], axis: usize| f.iter().skip(axis).step_by(2).sum::<f64>();
        // Moment about the origin.
        let moment = |f: &[f64]| -> f64 {
            nodes
                .iter()
                .zip(f.chunks(2))
                .map(|(x, f)| x[0] * f[1] - x[1] * f[0])
                .sum()
        };
        let weight = element.self_weight([0.0, -10.0, 0.0]).unwrap();
        assert!((sum(&weight, 1) + 4.5 * 2.0 * 70.0).abs() < 1e-9);
        for kind in [MassKind::Consistent, MassKind::Lumped] {
            let m = element.mass(kind).unwrap();
            let n = element.n_dofs();
            let total: f64 = (0..n / 2)
                .flat_map(|i| (0..n / 2).map(move |j| (i, j)))
                .map(|(i, j)| m.values()[2 * i * n + 2 * j])
                .sum();
            assert!((total - 4.5 * 2.0 * 7.0).abs() < 1e-9);
        }
        // Water at 1.2 m on the inclined side: ½γh² across and γ times the area that hangs
        // over or under the side, here lifting it. The slope is 1 along x per 2 along y.
        let water = FaceLoad::Hydrostatic {
            level: 1.2,
            unit_weight: 1e4,
        };
        let f = element.face_load(1, &water).unwrap();
        let across = -2.0 * 0.5 * 1e4 * 1.44;
        assert!((sum(&f, 0) - across).abs() < 1e-8, "{f:?}");
        assert!((sum(&f, 1) + across / 2.0).abs() < 1e-8);
        // The resultant acts a third of the depth above the base, on the side.
        let expected = (2.0 + 0.4 / 2.0) * (-across / 2.0) - 0.4 * across;
        assert!((moment(&f) - expected).abs() < 1e-8);
        // Traction from (0, 0) to (0, −6) kPa along the top, 2.5 m and 2 m thick.
        let values = match cell {
            Cell::Quad4 => vec![[0.0; 3], [0.0, -6e3, 0.0]],
            _ => vec![[0.0; 3], [0.0, -6e3, 0.0], [0.0, -3e3, 0.0]],
        };
        let f = element.face_load(2, &FaceLoad::Traction(values)).unwrap();
        assert!((sum(&f, 1) + 15e3).abs() < 1e-8);
        assert!((moment(&f) + 15e3 * (3.0 - 2.5 * 2.0 / 3.0)).abs() < 1e-8);
        // Water below the element does nothing.
        let dry = FaceLoad::Hydrostatic {
            level: -0.1,
            unit_weight: 1e4,
        };
        assert!(element
            .face_load(1, &dry)
            .unwrap()
            .iter()
            .all(|&v| v == 0.0));
    }
    // A ring: Pappus for the weight and for the pressure on its outer wall.
    let ring = [
        [1.0, 0.0, 0.0],
        [3.0, 0.0, 0.0],
        [3.0, 0.5, 0.0],
        [1.0, 0.5, 0.0],
    ];
    let element = SolidElement::new(Cell::Quad4, Domain::Axisymmetric, &ring, &steel).unwrap();
    let weight: f64 = element.self_weight([0.0, -10.0, 0.0]).unwrap().iter().sum();
    assert!((weight + PI * 8.0 * 0.5 * 70.0).abs() < 1e-9);
    let push: f64 = element
        .face_load(1, &FaceLoad::Pressure(vec![5.0]))
        .unwrap()
        .iter()
        .sum();
    assert!((push + 5.0 * 2.0 * PI * 3.0 * 0.5).abs() < 1e-9);
}

#[test]
fn a_free_body_expands_without_stress_and_a_held_one_is_compressed() {
    let (e, nu, alpha) = (30e9, 0.2, 1e-5);
    let concrete =
        SolidMaterial::new(Arc::new(Elastic::isotropic(e, nu).unwrap()), 2400.0, alpha).unwrap();
    for cell in CELLS {
        let mesh = mesh(STRESS, grid(cell, [3, 2], crooked));
        // A linear temperature is compatible: it stresses nothing if the body is free.
        let field: Vec<f64> = mesh
            .nodes()
            .iter()
            .map(|x| 10.0 + 4.0 * x[0] - 3.0 * x[1])
            .collect();
        let corners = [0, node_at(&mesh, [3.0, 0.5, 0.0])];
        let supports = [
            hold(corners[0], 0, 0.0),
            hold(corners[0], 1, 0.0),
            hold(corners[1], 1, 0.0),
        ];
        let loads = |temperature: Vec<f64>| SolidLoads {
            temperature: Some(temperature),
            ..Default::default()
        };
        let problem =
            SolidProblem::new(mesh.clone(), std::slice::from_ref(&concrete), &supports).unwrap();
        let worst = |state: &SolidState| {
            state
                .points
                .iter()
                .flatten()
                .flat_map(|p| p.stress)
                .fold(0.0, |m: f64, s| m.max(s.abs()))
        };
        let count = mesh.nodes().len();
        let state = solve(&problem, &loads(vec![20.0; count]));
        assert!(worst(&state) < 1e-9 * e * alpha * 20.0, "{cell:?}");
        // The exact displacements are quadratic: these few crooked cells come close.
        let state = solve(&problem, &loads(field));
        assert!(worst(&state) < 0.04 * e * alpha * 20.0, "{cell:?}");
        // Every side held in its plane: σ = −EαΔT/(1 − ν).
        let held: Vec<_> = (0..count)
            .flat_map(|n| [hold(n, 0, 0.0), hold(n, 1, 0.0)])
            .collect();
        let problem = SolidProblem::new(mesh, std::slice::from_ref(&concrete), &held).unwrap();
        let state = solve(&problem, &loads(vec![20.0; count]));
        let expected = -e * alpha * 20.0 / (1.0 - nu);
        let mean: f64 =
            state.points[0].iter().map(|p| p.stress[0]).sum::<f64>() / state.points[0].len() as f64;
        assert!((mean / expected - 1.0).abs() < 1e-9, "{mean} {expected}");
    }
}

#[test]
fn an_orthotropic_material_turned_30_degrees_stretches_as_its_compliance_says() {
    // Tension along global X: ε = Rᵀ C R σ, by hand from the classic formulas.
    let (e, nu, g) = (
        [12e9, 0.8e9, 0.6e9],
        [0.3, 0.4, 0.02],
        [0.7e9, 0.08e9, 0.6e9],
    );
    let (s, c) = math::sin_cos(PI / 6.0);
    let wood = Orthotropic {
        e,
        nu,
        g,
        axis: [c, s, 0.0],
        in_plane: [-s, c, 0.0],
    };
    let material =
        SolidMaterial::new(Arc::new(Elastic::orthotropic(&wood).unwrap()), 0.0, 0.0).unwrap();
    let mesh = mesh(
        Domain::PlaneStress { thickness: 1.0 },
        grid(Cell::Quad4, [2, 2], |a, b| [a, b]),
    );
    let faces = [1.0, 0.0]
        .into_iter()
        .flat_map(|x| mesh.faces_where(move |p| p[0] == x))
        .map(|(c, f)| (c, f, FaceLoad::Pressure(vec![-1e6])))
        .collect();
    let corner = node_at(&mesh, [1.0, 0.0, 0.0]);
    let supports = [hold(0, 0, 0.0), hold(0, 1, 0.0), hold(corner, 1, 0.0)];
    let problem = SolidProblem::new(mesh, &[material], &supports).unwrap();
    let state = solve(
        &problem,
        &SolidLoads {
            faces,
            ..Default::default()
        },
    );
    let (c2, s2) = (c * c, s * s);
    let cross = 1.0 / g[0] - 2.0 * nu[0] / e[0];
    let xx = c2 * c2 / e[0] + s2 * s2 / e[1] + s2 * c2 * cross;
    let yy = s2 * c2 * (1.0 / e[0] + 1.0 / e[1] - 1.0 / g[0]) - nu[0] / e[0] * (c2 * c2 + s2 * s2);
    let xy = 2.0 * s * c * (c2 / e[0] - s2 / e[1]) - s * c * (c2 - s2) * cross;
    for p in state.points.iter().flatten() {
        for (found, exact) in [(p.strain[0], xx), (p.strain[1], yy), (p.strain[3], xy)] {
            assert!((found / 1e6 - exact).abs() < 1e-9 * xx, "{found} {exact}");
        }
    }
    // The third axis must be Z, and the Poisson ratios must store energy.
    let tilted = Orthotropic {
        axis: [1.0, 0.0, 1.0],
        in_plane: [0.0, 1.0, 0.0],
        ..wood
    };
    let tilted = SolidMaterial::new(Arc::new(Elastic::orthotropic(&tilted).unwrap()), 0.0, 0.0);
    let square = [[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
    let error = SolidElement::new(Cell::Quad4, STRAIN, &square, &tilted.unwrap()).unwrap_err();
    assert!(error.message.contains("must be Z"));
    let impossible = Orthotropic {
        nu: [4.0, 0.4, 0.02],
        ..wood
    };
    assert_eq!(
        Elastic::orthotropic(&impossible).unwrap_err().code,
        "ENG-E-0010"
    );
}

#[test]
fn soil_under_still_water_and_initial_stress_does_not_move() {
    // Column with K0 stress in equilibrium with its submerged weight: nothing happens.
    let (gamma, water, depth) = (20e3, 1e4, 5.0);
    let soil = SolidMaterial::new(
        Arc::new(Elastic::isotropic(20e6, 0.3).unwrap()),
        gamma / 10.0,
        0.0,
    )
    .unwrap();
    for cell in CELLS {
        let mesh = mesh(
            STRAIN,
            grid(cell, [2, 4], |a, b| {
                [3.0 * a, depth * b + 0.4 * a * b * (1.0 - b)]
            }),
        );
        let supports: Vec<_> = mesh
            .nodes()
            .iter()
            .enumerate()
            .flat_map(|(n, x)| {
                let side = x[0] == 0.0 || near(x[0], 3.0);
                let mut s = Vec::new();
                if side {
                    s.push(hold(n, 0, 0.0));
                }
                if x[1] == 0.0 {
                    s.push(hold(n, 1, 0.0));
                }
                s
            })
            .collect();
        let z = |x: &[f64; 3]| depth - x[1];
        let loads = SolidLoads {
            acceleration: [0.0, -10.0, 0.0],
            pore_pressure: Some(mesh.nodes().iter().map(|x| water * z(x)).collect()),
            initial_stress: Some(
                mesh.nodes()
                    .iter()
                    .map(|x| {
                        let v = -(gamma - water) * z(x);
                        [0.6 * v, v, 0.5 * v, 0.0, 0.0, 0.0]
                    })
                    .collect(),
            ),
            ..Default::default()
        };
        let problem = SolidProblem::new(mesh, std::slice::from_ref(&soil), &supports).unwrap();
        let state = solve(&problem, &loads);
        let moved = state
            .displacements
            .iter()
            .fold(0.0, |m: f64, u| m.max(u.abs()));
        // Settlement of the same column loaded by its weight: about 1e-2 m.
        assert!(moved < 1e-4, "{cell:?} {moved}");
    }
}

#[test]
fn wrong_data_say_what_to_change() {
    let concrete = || elastic(30e9, 0.2);
    let square = vec![[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
    let quad = |nodes: Vec<usize>| {
        vec![MeshCell {
            cell: Cell::Quad4,
            nodes,
            material: 0,
        }]
    };
    for (nodes, message) in [
        (vec![0, 3, 2, 1], "counterclockwise"),
        (vec![0, 1, 2, 4], "Node 4 does not exist"),
        (vec![0, 1, 2, 2], "repeated"),
        (vec![0, 1, 2], "needs 4 nodes"),
    ] {
        let e = Mesh::new(STRAIN, square.clone(), quad(nodes)).unwrap_err();
        assert!(e.code == "ENG-E-0010" && e.message.contains(message), "{e}");
    }
    let mut left = square.clone();
    left[0][0] = -1.0;
    assert!(Mesh::new(Domain::Axisymmetric, left, quad(vec![0, 1, 2, 3])).is_err());
    let good = Mesh::new(STRAIN, square, quad(vec![0, 1, 2, 3])).unwrap();
    let error = SolidProblem::new(
        good.clone(),
        &[concrete()],
        &[hold(0, 0, 0.0), hold(0, 1, 0.0)],
    )
    .err()
    .unwrap();
    assert!(
        error.code == "ENG-E-0006" && error.message.contains("add supports"),
        "{error}"
    );
    let held = [hold(0, 0, 0.0), hold(0, 1, 0.0), hold(1, 1, 0.0)];
    let problem = SolidProblem::new(good, &[concrete()], &held).unwrap();
    let bad = SolidLoads {
        faces: vec![(0, 4, FaceLoad::Pressure(vec![1.0]))],
        ..Default::default()
    };
    let e = problem
        .advance(&problem.initial_state(), &bad, &Default::default())
        .unwrap_err();
    assert!(e.message.contains("faces 0 to 3"), "{e}");
    for nu in [0.5, -1.0] {
        assert_eq!(Elastic::isotropic(1.0, nu).unwrap_err().code, "ENG-E-0010");
    }
    assert_eq!(
        Elastic::isotropic(f64::NAN, 0.0).unwrap_err().code,
        "ENG-E-0008"
    );
}
