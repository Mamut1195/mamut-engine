//! Hexahedra and tetrahedra against exact solutions and a published target.
mod common;
use common::*;
use engine_core::math;
use engine_elements_solid::seepage::{unconfined, SeepageBoundary};
use engine_elements_solid::*;
use engine_linalg::{DMat, LinAlgBackend, ReferenceBackend, SymMatrix};
use std::collections::BTreeMap;
use std::sync::Arc;

const CELLS: [Cell; 2] = [Cell::Hex8, Cell::Tet10];

/// `n` blocks of the unit cube taken to space by `map`; six tetrahedra per block.
fn block(cell: Cell, n: [usize; 3], map: impl Fn([f64; 3]) -> [f64; 3]) -> Mesh {
    let mut nodes = Vec::new();
    let mut found = BTreeMap::new();
    let mut cells = Vec::new();
    for at in 0..n[0] * n[1] * n[2] {
        let origin = [at % n[0], at / n[0] % n[1], at / n[0] / n[1]];
        // Local positions in half blocks.
        let mut add = |local: Vec<[usize; 3]>| {
            let ids = local
                .iter()
                .map(|p| {
                    let key: [usize; 3] = std::array::from_fn(|k| 2 * origin[k] + p[k]);
                    *found.entry([key[2], key[1], key[0]]).or_insert_with(|| {
                        nodes.push(map(std::array::from_fn(|k| {
                            key[k] as f64 / (2 * n[k]) as f64
                        })));
                        nodes.len() - 1
                    })
                })
                .collect();
            cells.push(MeshCell {
                cell,
                nodes: ids,
                material: 0,
            });
        };
        if cell == Cell::Hex8 {
            let plan = [[0, 0], [2, 0], [2, 2], [0, 2]];
            add([0, 2]
                .iter()
                .flat_map(|&z| plan.map(|[x, y]| [x, y, z]))
                .collect());
            continue;
        }
        // One tetrahedron per path along the edges between opposite corners.
        for (i, j, even) in [
            (0, 1, true),
            (1, 2, true),
            (2, 0, true),
            (1, 0, false),
            (2, 1, false),
            (0, 2, false),
        ] {
            let mut a = [0; 3];
            a[i] = 2;
            let mut b = a;
            b[j] = 2;
            if !even {
                (a, b) = (b, a);
            }
            let corners = [[0; 3], a, b, [2; 3]];
            let middle =
                |i: usize, j: usize| std::array::from_fn(|k| (corners[i][k] + corners[j][k]) / 2);
            let mut local = corners.to_vec();
            local.extend(
                [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)].map(|(i, j)| middle(i, j)),
            );
            add(local);
        }
    }
    Mesh::new(Domain::Solid, nodes, cells).unwrap()
}
/// Crooked but with straight edges inside each block of a mesh of `n` blocks.
fn crooked([a, b, c]: [f64; 3]) -> [f64; 3] {
    let s = 0.1 * math::sin(PI * a) * math::sin(PI * b) * math::sin(PI * c);
    [
        2.0 * a + 2.0 * s + 0.2 * b * c,
        1.3 * b - s + 0.1 * a,
        1.1 * c + 1.5 * s - 0.2 * a * b,
    ]
}
fn boundary_nodes(mesh: &Mesh) -> Vec<usize> {
    let mut nodes: Vec<usize> = mesh
        .boundary_faces()
        .into_iter()
        .flat_map(|(c, f)| mesh.face_nodes(c, f).unwrap())
        .collect();
    nodes.sort_unstable();
    nodes.dedup();
    nodes
}
fn hold_all(node: usize, u: [f64; 3]) -> [Support; 3] {
    std::array::from_fn(|axis| hold(node, axis, u[axis]))
}

#[test]
fn a_distorted_patch_keeps_a_uniform_stress() {
    let (e, nu) = (30e9, 0.3);
    let slope = [
        [1e-3, 2e-3, -4e-4],
        [5e-4, -7e-4, 3e-4],
        [6e-4, -2e-4, 9e-4],
    ];
    let field = |x: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|i| (0..3).map(|j| slope[i][j] * x[j]).sum())
    };
    let shear = e / 2.0 / (1.0 + nu);
    let volume = e * nu / (1.0 + nu) / (1.0 - 2.0 * nu) * (slope[0][0] + slope[1][1] + slope[2][2]);
    let pair = |i: usize, j: usize| shear * (slope[i][j] + slope[j][i]);
    let expected = [
        volume + pair(0, 0),
        volume + pair(1, 1),
        volume + pair(2, 2),
        pair(0, 1),
        pair(1, 2),
        pair(2, 0),
    ];
    for cell in CELLS {
        let mesh = block(cell, [3, 3, 3], crooked);
        // The faces of the blocks are not flat; middle nodes go halfway along their edges.
        let (mut nodes, cells) = (mesh.nodes().to_vec(), mesh.cells().to_vec());
        if cell == Cell::Tet10 {
            for c in &cells {
                let ends = [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)];
                for (k, (i, j)) in ends.into_iter().enumerate() {
                    let (a, b) = (nodes[c.nodes[i]], nodes[c.nodes[j]]);
                    nodes[c.nodes[4 + k]] = std::array::from_fn(|k| 0.5 * (a[k] + b[k]));
                }
            }
        }
        let mesh = Mesh::new(Domain::Solid, nodes, cells).unwrap();
        let supports: Vec<_> = boundary_nodes(&mesh)
            .into_iter()
            .flat_map(|n| hold_all(n, field(mesh.nodes()[n])))
            .collect();
        assert!(supports.len() < 3 * mesh.nodes().len());
        let problem = SolidProblem::new(mesh, &[elastic(e, nu)], &supports).unwrap();
        let state = solve(&problem, &Default::default());
        for p in state.points.iter().flatten() {
            for (s, x) in p.stress.iter().zip(expected) {
                assert!((s - x).abs() < 1e-11 * e * 1e-3, "{cell:?} {s} {x}");
            }
        }
        assert!(problem.smooth(&state).relative_error < 1e-12);
    }
}

#[test]
fn only_the_six_rigid_motions_have_no_stiffness() {
    for cell in CELLS {
        let mesh = block(cell, [1, 1, 1], crooked);
        let coords: Vec<_> = mesh.cells()[0]
            .nodes
            .iter()
            .map(|&n| mesh.nodes()[n])
            .collect();
        let steel = SolidMaterial::new(Arc::new(Elastic::isotropic(1.0, 0.3).unwrap()), 7.0, 0.0);
        let element = SolidElement::new(cell, Domain::Solid, &coords, &steel.unwrap()).unwrap();
        let n = element.n_dofs();
        let identity = (0..n * n).map(|i| f64::from(i % (n + 1) == 0)).collect();
        let spectrum = ReferenceBackend
            .generalized_eigen(
                &SymMatrix::new(element.stiffness().unwrap()).unwrap(),
                &SymMatrix::new(DMat::new(n, n, identity).unwrap()).unwrap(),
            )
            .unwrap()
            .eigenvalues;
        assert!(spectrum[5].abs() < 1e-13 * spectrum[n - 1], "{cell:?}");
        assert!(
            spectrum[6] > 1e-4 * spectrum[n - 1],
            "{cell:?} {spectrum:?}"
        );
        // Moved as a rigid body along Y, the whole mass answers.
        for kind in [MassKind::Consistent, MassKind::Lumped] {
            let m = element.mass(kind).unwrap();
            let total: f64 = (0..n * n)
                .filter(|i| i / n % 3 == 1 && i % n % 3 == 1)
                .map(|i| m.values()[i])
                .sum();
            assert!((total / (7.0 * element.volume()) - 1.0).abs() < 1e-12);
            assert!((0..n).all(|i| m.values()[i * n + i] > 0.0));
        }
    }
}

#[test]
fn one_hexahedron_of_depth_bends_exactly_also_if_nearly_incompressible() {
    // Beam of 10 × 1 × 0.8 bent about both axes: σxx = p z + q y, all the rest zero.
    let (e, p, q) = (10e9, 3e6, -2e6);
    for nu in [0.3, 0.4999] {
        let mesh = block(Cell::Hex8, [5, 1, 1], |[a, b, c]| {
            [10.0 * a, b - 0.5, 0.8 * c - 0.4]
        });
        let field = |[x, y, z]: [f64; 3]| {
            [
                (p * x * z + q * x * y) / e,
                (-p * nu * y * z - 0.5 * q * (x * x + nu * (y * y - z * z))) / e,
                (-q * nu * y * z - 0.5 * p * (x * x + nu * (z * z - y * y))) / e,
            ]
        };
        let start = mesh.nodes_where(|x| x[0] == 0.0);
        let supports: Vec<_> = start
            .iter()
            .flat_map(|&n| hold_all(n, field(mesh.nodes()[n])))
            .collect();
        let faces = mesh
            .faces_where(|x| x[0] == 10.0)
            .into_iter()
            .map(|(c, f)| {
                let values = mesh.face_nodes(c, f).unwrap();
                let stress = values.iter().map(|&n| {
                    let x = mesh.nodes()[n];
                    [p * x[2] + q * x[1], 0.0, 0.0]
                });
                (c, f, FaceLoad::Traction(stress.collect()))
            })
            .collect();
        let end = node_at(&mesh, [10.0, 0.5, 0.4]);
        let exact = field(mesh.nodes()[end]);
        let problem = SolidProblem::new(mesh, &[elastic(e, nu)], &supports).unwrap();
        let loads = SolidLoads {
            faces,
            ..Default::default()
        };
        let state = solve(&problem, &loads);
        for (axis, exact) in exact.iter().enumerate() {
            let found = state.displacements[3 * end + axis];
            assert!(
                (found / exact - 1.0).abs() < 1e-7,
                "{nu} {axis} {found} {exact}"
            );
        }
    }
}

/// Piece of a thick sphere under inner pressure, its cut sides moved as the exact solution:
/// error of the stresses, and of the radial displacement inside.
fn sphere(cell: Cell, n: usize, nu: f64) -> [f64; 2] {
    let (a, b, q, e) = (1.0, 2.0, 1e6, 10e9);
    let mesh = block(cell, [n, n, n], |[s, t, r]| {
        let (x, y) = (math::tan(0.7 * s - 0.2), math::tan(0.6 * t - 0.4));
        let r = a + (b - a) * r;
        let size = r / math::sqrt(1.0 + x * x + y * y);
        [x * size, y * size, size]
    });
    let radius = |x: [f64; 3]| math::hypot(math::hypot(x[0], x[1]), x[2]);
    let mean = q * a * a * a / (b * b * b - a * a * a);
    let decay = |r: f64| mean * b * b * b / (r * r * r);
    let stretch = |r: f64| ((1.0 - 2.0 * nu) * mean + 0.5 * (1.0 + nu) * decay(r)) / e;
    let inner = mesh.faces_where(|x| near(radius(x), a));
    let free: Vec<usize> = mesh.nodes_where(|x| near(radius(x), a) || near(radius(x), b));
    let cut: Vec<usize> = mesh
        .faces_where(|_| true)
        .into_iter()
        .map(|(c, f)| mesh.face_nodes(c, f).unwrap())
        .filter(|nodes| !nodes.iter().all(|n| free.contains(n)))
        .flatten()
        .collect();
    let supports: Vec<_> = cut
        .iter()
        .flat_map(|&n| {
            let x = mesh.nodes()[n];
            hold_all(n, x.map(|x_k| x_k * stretch(radius(x))))
        })
        .collect();
    let faces = inner
        .iter()
        .map(|&(c, f)| (c, f, FaceLoad::Pressure(vec![q])))
        .collect();
    let probe = mesh
        .nodes_where(|x| near(radius(x), a))
        .into_iter()
        .find(|n| !cut.contains(n))
        .unwrap();
    let problem = SolidProblem::new(mesh, &[elastic(e, nu)], &supports).unwrap();
    let loads = SolidLoads {
        faces,
        ..Default::default()
    };
    let state = solve(&problem, &loads);
    let x = problem.mesh().nodes()[probe];
    let moved: f64 = (0..3)
        .map(|k| state.displacements[3 * probe + k] * x[k])
        .sum();
    let stress = stress_error(&problem, &state, |x| {
        let r = radius(x);
        let hoop = mean + 0.5 * decay(r);
        let radial = mean - decay(r);
        let pair = |i: usize, j: usize| (radial - hoop) * x[i] * x[j] / (r * r);
        [
            hoop + pair(0, 0),
            hoop + pair(1, 1),
            hoop + pair(2, 2),
            pair(0, 1),
            pair(1, 2),
            pair(2, 0),
        ]
    });
    [stress, (moved / stretch(a) - 1.0).abs()]
}

#[test]
fn a_thick_sphere_converges_to_lame_also_if_nearly_incompressible() {
    // Limits: ratio of the stress errors when the elements are halved, and the error of the
    // displacement. Nearly incompressible tetrahedra have useless stresses at their points,
    // as their documentation says; only their displacement converges.
    for (cell, nu, ratio, moved) in [
        (Cell::Hex8, 0.3, 0.55, 0.012),
        (Cell::Hex8, 0.4999, 0.55, 0.012),
        (Cell::Tet10, 0.3, 0.3, 0.002),
        (Cell::Tet10, 0.4999, f64::INFINITY, 0.06),
    ] {
        let coarse = sphere(cell, 2, nu);
        let fine = sphere(cell, 4, nu);
        assert!(fine[0] < ratio * coarse[0], "{cell:?} {coarse:?} {fine:?}");
        assert!(
            fine[1] < moved && fine[1] < 0.3 * coarse[1],
            "{cell:?} {coarse:?} {fine:?}"
        );
    }
}

#[test]
fn water_against_an_irregular_face_pushes_with_its_exact_force() {
    // Face x = 1 between y = z/4 and y = 2 − z/6, 3 m high at one end: width 2 − 5z/12.
    let shape = |[a, b, c]: [f64; 3]| {
        let z = 3.0 * c;
        [a, z / 4.0 + b * (2.0 - 5.0 * z / 12.0), z]
    };
    let (weight, level) = (1e4, 1.7);
    // ∫ (level − z) width dz, and the same with z and with 2y at mid-width.
    let l = level;
    let force = weight * (2.0 * l * l / 2.0 - 5.0 / 12.0 * l * l * l / 6.0);
    let lever = weight * (2.0 * l * l * l / 6.0 - 5.0 / 12.0 * l * l * l * l / 12.0);
    for cell in CELLS {
        for n in [[1, 1, 1], [1, 2, 3]] {
            let mesh = block(cell, n, shape);
            let (mut total, mut moment) = ([0.0; 3], 0.0);
            let load = FaceLoad::Hydrostatic {
                level,
                unit_weight: weight,
            };
            for (c, f) in mesh.faces_where(|x| x[0] == 1.0) {
                let nodes = &mesh.cells()[c].nodes;
                let coords: Vec<_> = nodes.iter().map(|&n| mesh.nodes()[n]).collect();
                let element =
                    SolidElement::new(cell, Domain::Solid, &coords, &elastic(1.0, 0.0)).unwrap();
                let nodal = element.face_load(f, &load).unwrap();
                for (f, x) in nodal.chunks_exact(3).zip(&coords) {
                    total.iter_mut().zip(f).for_each(|(t, f)| *t += f);
                    moment += f[0] * x[2];
                }
            }
            assert!(
                (total[0] / -force - 1.0).abs() < 1e-12,
                "{cell:?} {total:?} {force}"
            );
            assert!(
                (moment / -lever - 1.0).abs() < 1e-12,
                "{cell:?} {moment} {lever}"
            );
            assert!(total[1].abs() + total[2].abs() < 1e-9 * force);
        }
    }
}

#[test]
fn nafems_le10_thick_plate() {
    // Between ellipses of 2 × 1 and 3.25 × 2.75 m, 0.6 m thick, 1 MPa on top.
    // Target: σyy = −5.38 MPa at (2, 0, top), approached from above as the mesh is refined.
    for (cell, n, allowed) in [
        (Cell::Hex8, [12, 8, 4], 0.06),
        (Cell::Tet10, [6, 4, 6], 0.06),
    ] {
        let mesh = block(cell, n, |[a, b, c]| {
            // From the Y axis to the X axis, with smaller elements towards the point.
            let turn = 0.5 * (1.0 - a) * (2.0 - a);
            let (sin, cos) = math::sin_cos(0.5 * PI * turn);
            let cos = if a == 0.0 { 0.0 } else { cos };
            let t = b * (0.4 + 0.6 * b);
            [(2.0 + 1.25 * t) * cos, (1.0 + 1.75 * t) * sin, 0.6 * c]
        });
        let outer =
            |x: [f64; 3]| near(math::powi(x[0] / 3.25, 2) + math::powi(x[1] / 2.75, 2), 1.0);
        let mut supports = Vec::new();
        for (n, &x) in mesh.nodes().iter().enumerate() {
            if x[0] == 0.0 || outer(x) {
                supports.push(hold(n, 0, 0.0));
            }
            if x[1] == 0.0 || outer(x) {
                supports.push(hold(n, 1, 0.0));
            }
            if outer(x) && near(x[2], 0.3) {
                supports.push(hold(n, 2, 0.0));
            }
        }
        let faces = mesh
            .faces_where(|x| near(x[2], 0.6))
            .into_iter()
            .map(|(c, f)| (c, f, FaceLoad::Pressure(vec![1e6])))
            .collect();
        let problem = SolidProblem::new(mesh, &[elastic(210e9, 0.3)], &supports).unwrap();
        let loads = SolidLoads {
            faces,
            ..Default::default()
        };
        let state = solve(&problem, &loads);
        let s = stress_at(&problem, &state, [2.0, 0.0, 0.6])[1];
        assert!((s / -5.38e6 - 1.0).abs() < allowed, "{cell:?} {s}");
    }
}

#[test]
fn a_triaxial_test_fails_at_the_strength_of_mohr_coulomb() {
    let (c, phi, confining) = (10e3, 30.0 * PI / 180.0, 50e3);
    let k = (1.0 + math::sin(phi)) / (1.0 - math::sin(phi));
    let failure = k * confining + 2.0 * c * math::sqrt(k);
    let strength = Strength {
        cohesion: c,
        friction: phi,
        dilatancy: 10.0 * PI / 180.0,
    };
    let law = MohrCoulomb::new(20e6, 0.3, strength).unwrap();
    let soil = SolidMaterial::new(Arc::new(law), 0.0, 0.0).unwrap();
    for cell in CELLS {
        let mesh = block(cell, [1, 1, 2], |x| x);
        let faces = |axis: usize| mesh.faces_where(move |x| x[axis] == 1.0);
        let faces: Vec<_> = [0, 1, 2]
            .into_iter()
            .flat_map(faces)
            .map(|(c, f)| (c, f, FaceLoad::Pressure(vec![confining])))
            .collect();
        let supports = |top: f64| {
            let mut s = Vec::new();
            for (n, x) in mesh.nodes().iter().enumerate() {
                s.extend((0..3).filter(|&k| x[k] == 0.0).map(|k| hold(n, k, 0.0)));
                if x[2] == 1.0 {
                    s.push(hold(n, 2, top));
                }
            }
            s
        };
        let problem =
            SolidProblem::new(mesh.clone(), std::slice::from_ref(&soil), &supports(-0.02)).unwrap();
        let loads = SolidLoads {
            faces,
            ..Default::default()
        };
        let state = solve(&problem, &loads);
        for p in state.points.iter().flatten() {
            assert!(
                (p.stress[2] / -failure - 1.0).abs() < 1e-7,
                "{cell:?} {p:?}"
            );
            assert!((p.stress[0] / -confining - 1.0).abs() < 1e-7);
        }
    }
}

#[test]
fn a_plastic_hexahedron_answers_the_same_at_any_size() {
    let strength = Strength {
        cohesion: 20e3,
        friction: 0.5,
        dilatancy: 0.1,
    };
    let law = MohrCoulomb::new(50e6, 0.3, strength).unwrap();
    let soil = SolidMaterial::new(Arc::new(law), 0.0, 0.0).unwrap();
    let mesh = block(Cell::Hex8, [1, 1, 1], crooked);
    let coords: Vec<_> = mesh.cells()[0]
        .nodes
        .iter()
        .map(|&n| mesh.nodes()[n])
        .collect();
    // The same strains in all of them, with shear, bending, and change of volume.
    let answer = |size: f64| {
        let scaled: Vec<_> = coords.iter().map(|x| x.map(|v| size * v)).collect();
        let element = SolidElement::new(Cell::Hex8, Domain::Solid, &scaled, &soil).unwrap();
        let u: Vec<f64> = coords
            .iter()
            .flat_map(|[x, y, z]| [2e-2 * z + 1e-2 * x * y, -1e-2 * y * z, 5e-3 * z * x])
            .map(|v| size * v)
            .collect();
        element
            .respond(&u, &element.initial_state(), &Fields::default())
            .unwrap()
    };
    let one = answer(1.0);
    assert!(one.points.iter().any(|p| p.plastic_strain > 0.0));
    for size in [1e-4, 1e-3, 1e3, 1e4] {
        let other = answer(size);
        for (a, b) in one.points.iter().zip(&other.points) {
            for (a, b) in a.stress.iter().zip(&b.stress) {
                assert!((a - b).abs() < 1e-3, "{size} m: {b} Pa and not {a}");
            }
        }
    }
}

#[test]
fn the_dam_of_dupuit_drains_the_same_in_three_dimensions() {
    // 4 m along the flow (Y), 1.5 m wide, water at 3 and 1 m: Q = k B (h1² − h2²) / 2L.
    let (length, width, k) = (4.0, 1.5, 1e-5);
    for cell in CELLS {
        let mesh = block(cell, [1, 4, 6], |[a, b, c]| {
            [width * a, length * b, 3.0 * c]
        });
        let mut heads = Vec::new();
        let mut seepage_nodes = Vec::new();
        for (n, x) in mesh.nodes().iter().enumerate() {
            if x[1] == 0.0 {
                heads.push((n, 3.0));
            } else if x[1] == length && x[2] <= 1.0 {
                heads.push((n, 1.0));
            } else if x[1] == length {
                seepage_nodes.push(n);
            }
        }
        let ground = [Conductivity::isotropic(k).unwrap()];
        let boundary = SeepageBoundary {
            heads,
            seepage_nodes,
            ..Default::default()
        };
        let flow = unconfined(&mesh, &ground, &boundary).unwrap();
        let out = flow
            .discharge(&mesh.nodes_where(|x| x[1] == length))
            .unwrap();
        let exact = k * width * (9.0 - 1.0) / (2.0 * length);
        assert!((out / -exact - 1.0).abs() < 1e-8, "{cell:?} {out} {exact}");
        let surface = flow.free_surface(&mesh);
        assert!(!surface.is_empty());
        assert!(surface.iter().all(|x| x[2] > 0.9 && x[2] < 3.5));
    }
}
