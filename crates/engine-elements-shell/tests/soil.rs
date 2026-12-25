//! Slabs on elastic ground.
mod support;

use engine_contracts::Element;
use engine_core::math;
use engine_elements_shell::section::*;
use engine_elements_shell::soil::*;
use std::f64::consts::PI;
use support::*;

const K: f64 = 2e7;
const E: f64 = 3e10;

fn slab(e: f64, nu: f64, t: f64) -> Section {
    let material = Orthotropic::isotropic(e, nu, 0.0, 1e-5);
    let plies = vec![Ply {
        material,
        thickness: t,
        angle: 0.0,
    }];
    *Laminate::centered(plies).unwrap().section()
}
fn beds(mesh: &Mesh, soil: impl Fn(usize) -> Soil) -> Vec<SoilBed> {
    mesh.lists
        .iter()
        .map(|l| SoilBed::new(soil(l.len())).unwrap())
        .collect()
}
fn add_beds(system: &mut System, mesh: &Mesh, beds: &[SoilBed]) {
    for (list, bed) in mesh.lists.iter().zip(beds) {
        system.add(bed, list, &mesh.coords(list));
    }
}

/// `kei` and `ker` of order zero by their series.
fn kelvin(x: f64) -> [f64; 2] {
    let gamma = 0.577_215_664_901_532_9;
    let (mut ber, mut bei, mut ker, mut kei) = (0.0, 0.0, 0.0, 0.0);
    let (mut term, mut harmonic) = (1.0, 0.0);
    for n in 0..60 {
        if n > 0 {
            term *= x * x / 4.0 / (n * n) as f64;
            harmonic += 1.0 / n as f64;
        }
        let sign = if n / 2 % 2 == 0 { 1.0 } else { -1.0 };
        if n % 2 == 0 {
            ber += sign * term;
            ker += sign * term * harmonic;
        } else {
            bei += sign * term;
            kei += sign * term * harmonic;
        }
    }
    let log = math::ln(x / 2.0) + gamma;
    [
        ker - log * ber + PI / 4.0 * bei,
        kei - log * bei - PI / 4.0 * ber,
    ]
}

#[test]
fn a_point_load_on_a_wide_plate_gives_the_function_kei() {
    // w = −P l²/(2πD) kei(r/l), with P/(8√(kD)) under the load. Without shear strain.
    let d = 2e7;
    let mut stiffness = slab(E, 0.0, 0.2).stiffness();
    stiffness.bending = [[d, 0.2 * d, 0.0], [0.2 * d, d, 0.0], [0.0, 0.0, 0.4 * d]];
    stiffness.shear = [[1e4 * d, 0.0], [0.0, 1e4 * d]];
    let section = Section::from_stiffness(&stiffness, AreaMass::default()).unwrap();
    for cells in CELLS {
        let errors = [8, 16, 32].map(|n| {
            // A quarter, 8 m wide (l = 1 m), finer next to the load.
            let at = |i: usize| {
                let x = i as f64 / n as f64;
                8.0 * x * (0.25 + 0.75 * x)
            };
            let mesh = Mesh::grid([n, n], cells, |i, j| [at(i), at(j), 0.0]);
            let mut system = System::new(mesh.nodes.len());
            system.add_shells(&mesh, &mesh.shells(section, None));
            let beds = beds(&mesh, |n| Soil::winkler(vec![d; n]));
            add_beds(&mut system, &mesh, &beds);
            for (node, p) in mesh.nodes.iter().enumerate() {
                if p[0] == 0.0 {
                    system.hold(node, &[0, 4, 5]);
                }
                if p[1] == 0.0 {
                    system.hold(node, &[1, 3, 5]);
                }
            }
            system.load[2] = -0.25;
            let u = system.solve();
            // x = 2.5 m is a node of every mesh along the axis of symmetry.
            let far = (0..=n)
                .find(|i| (at(*i) - 2.5).abs() < 1e-9)
                .map_or(0.0, |i| {
                    u[6 * i + 2] / (kelvin(2.5)[1] / (2.0 * PI * d)) - 1.0
                });
            let ground: f64 = mesh
                .lists
                .iter()
                .zip(&beds)
                .map(|(list, bed)| {
                    with(&mesh.coords(list), |c| bed.reaction(c, &part(&u, list)))
                        .unwrap()
                        .force[2]
                })
                .sum();
            assert!((ground - 0.25).abs() < 1e-9, "{ground}");
            [-u[2] * 8.0 * d - 1.0, far]
        });
        let [_, medium, fine] = errors.map(|e| largest(&e));
        assert!(medium < 1.6e-2 && fine < 4.5e-3, "{cells:?} {errors:?}");
    }
}

#[test]
fn a_free_beam_on_the_ground_follows_hetenyi() {
    // w = P λ/(2 k b) (2 + cosh λL + cos λL)/(sinh λL + sin λL) under a load at the middle.
    let (length, b, t) = (10.0, 1.0, 0.4);
    let lambda = math::sqrt(math::sqrt(K * b / (4.0 * E * b * t * t * t / 12.0)));
    let x = lambda * length;
    let exact = lambda / (2.0 * K * b) * (2.0 + math::cosh(x) + math::cos(x))
        / (math::sinh(x) + math::sin(x));
    let mut stiffness = slab(E, 0.0, t).stiffness();
    for i in 0..2 {
        stiffness.shear[i][i] *= 1e3;
    }
    let section = Section::from_stiffness(&stiffness, AreaMass::default()).unwrap();
    for cells in CELLS {
        let errors = [8, 16, 32].map(|n| {
            let mesh = Mesh::grid([n, 2], cells, |i, j| {
                [length * i as f64 / n as f64, b / 2.0 * j as f64, 0.0]
            });
            let mut system = System::new(mesh.nodes.len());
            system.add_shells(&mesh, &mesh.shells(section, None));
            // Friction holds it in its plane, at the plane of the nodes.
            let soil = |n| Soil {
                tangential: vec![K; n],
                ..Soil::winkler(vec![K; n])
            };
            add_beds(&mut system, &mesh, &beds(&mesh, soil));
            for (j, share) in [0.25, 0.5, 0.25].into_iter().enumerate() {
                system.load[6 * (j * (n + 1) + n / 2) + 2] = -share;
            }
            let u = system.solve();
            -(0..3)
                .map(|j| u[6 * (j * (n + 1) + n / 2) + 2] * [0.25, 0.5, 0.25][j])
                .sum::<f64>()
                / exact
                - 1.0
        });
        let limit = if cells == Cells::Quads { 2e-4 } else { 4e-3 };
        assert!(errors[2].abs() < limit && errors[2].abs() < 0.35 * errors[1].abs());
    }
}

/// `∫∫ g(x, y) dA` over a polygon by a fan of triangles cut in `n`² parts.
fn fan(polygon: &[Point], n: usize, g: impl Fn(f64, f64) -> f64) -> f64 {
    let mut sum = 0.0;
    for pair in polygon.windows(2).skip(1) {
        let (a, b, c) = (polygon[0], pair[0], pair[1]);
        let double = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        for i in 0..n {
            for j in 0..n - i {
                for (shift, last) in [(1.0 / 3.0, false), (2.0 / 3.0, true)] {
                    if last && i + j + 1 >= n {
                        continue;
                    }
                    let (r, s) = ((i as f64 + shift) / n as f64, (j as f64 + shift) / n as f64);
                    let at = |k: usize| a[k] + r * (b[k] - a[k]) + s * (c[k] - a[k]);
                    sum += g(at(0), at(1)) * double / 2.0 / (n * n) as f64;
                }
            }
        }
    }
    sum
}

const SHAPES: [&[Point]; 3] = [
    &[
        [0.3, 0.1, 0.0],
        [2.2, 0.0, 0.0],
        [2.0, 1.7, 0.0],
        [0.0, 1.2, 0.0],
    ],
    &[[0.3, 0.1, 0.0], [2.2, 0.0, 0.0], [1.4, 1.7, 0.0]],
    &[
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
    ],
];

#[test]
fn rigid_motions_find_the_moduli_the_friction_and_its_depth() {
    // k = k₀ + 2x − 3y is linear, so nodal values give it exactly in these elements.
    let modulus = |x: f64, y: f64| 1e6 * (10.0 + 2.0 * x - 3.0 * y);
    for shape in SHAPES {
        let normal: Vec<f64> = shape.iter().map(|p| modulus(p[0], p[1])).collect();
        let soil = Soil {
            tangential: normal.iter().map(|k| k / 2.0).collect(),
            depth: 0.3,
            ..Soil::winkler(normal.clone())
        };
        let bed = SoilBed::new(soil).unwrap();
        // u = −1 + 0.4(y) ..., a small rigid motion with every component.
        let (move_, spin) = ([0.4, -0.7, -1.0], [0.3, 0.2, -0.5]);
        let u: Vec<f64> = shape
            .iter()
            .flat_map(|p| {
                [
                    move_[0] + spin[1] * p[2] - spin[2] * p[1],
                    move_[1] + spin[2] * p[0] - spin[0] * p[2],
                    move_[2] + spin[0] * p[1] - spin[1] * p[0],
                    spin[0],
                    spin[1],
                    spin[2],
                ]
            })
            .collect();
        let r = with(shape, |c| bed.reaction(c, &u)).unwrap();
        // The base, 0.3 m under the nodes.
        let at = |x: f64, y: f64| {
            let k = modulus(x, y);
            [
                -k / 2.0 * (move_[0] - spin[1] * 0.3 - spin[2] * y),
                -k / 2.0 * (move_[1] + spin[2] * x + spin[0] * 0.3),
                -k * (move_[2] + spin[0] * y - spin[1] * x),
            ]
        };
        let sum = |f: &dyn Fn(f64, f64, [f64; 3]) -> f64| fan(shape, 300, |x, y| f(x, y, at(x, y)));
        let expected = [
            sum(&|_, _, p| p[0]),
            sum(&|_, _, p| p[1]),
            sum(&|_, _, p| p[2]),
            sum(&|_, y, p| y * p[2] + 0.3 * p[1]),
            sum(&|x, _, p| -0.3 * p[0] - x * p[2]),
            sum(&|x, y, p| x * p[1] - y * p[0]),
        ];
        let found = [r.force, r.moment].concat();
        for (value, expected) in found.iter().zip(expected) {
            assert!(
                (value - expected).abs() < 2e-6 * largest(&found),
                "{value} {expected}"
            );
        }
    }
}

#[test]
fn the_ground_without_tension_is_cut_exactly() {
    for shape in SHAPES {
        let normal: Vec<f64> = shape
            .iter()
            .map(|p| 1e6 * (10.0 + 2.0 * p[0] - 3.0 * p[1]))
            .collect();
        let bed = SoilBed::new(Soil {
            contact: Contact::NoTension,
            ..Soil::winkler(normal)
        })
        .unwrap();
        // Tilts whose edge crosses the element in several ways, and some twisted ones.
        for (a, b, c, d) in [
            (1.0, -0.9, 0.2, 0.0),
            (0.5, 0.3, -1.1, 0.0),
            (-1.0, 0.8, 0.7, 0.0),
            (0.3, -1.0, -0.8, 0.9),
            (-0.8, 0.9, 1.1, -0.9),
            (0.1, 0.1, -0.9, 0.0),
        ] {
            let nodal: Vec<f64> = shape
                .iter()
                .enumerate()
                .map(|(i, p)| a + b * p[0] + c * p[1] + d * [0.0, 1.0, 0.0, 1.0][i])
                .collect();
            let u: Vec<f64> = nodal
                .iter()
                .flat_map(|w| [0.0, 0.0, -w, 0.0, 0.0, 0.0])
                .collect();
            let r = with(shape, |c| bed.respond(c, &u, &[])).unwrap();
            // Independent: the same field by many small cells of the natural square.
            let n = 200;
            let mut expected = vec![0.0; shape.len()];
            for i in 0..n {
                for j in 0..n {
                    let (p, q) = ((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
                    let (h, area): (Vec<f64>, f64) = if shape.len() == 4 {
                        let h = vec![(1.0 - p) * (1.0 - q), p * (1.0 - q), p * q, (1.0 - p) * q];
                        let dr = [q - 1.0, 1.0 - q, q, -q];
                        let ds = [p - 1.0, -p, p, 1.0 - p];
                        let j = |d: [f64; 4], k: usize| -> f64 {
                            d.iter().zip(shape).map(|(d, x)| d * x[k]).sum()
                        };
                        (h, j(dr, 0) * j(ds, 1) - j(dr, 1) * j(ds, 0))
                    } else {
                        // Collapsed square.
                        let (x, y) = (p, q * (1.0 - p));
                        let s = shape;
                        let double = (s[1][0] - s[0][0]) * (s[2][1] - s[0][1])
                            - (s[1][1] - s[0][1]) * (s[2][0] - s[0][0]);
                        (vec![1.0 - x - y, x, y], double * (1.0 - p))
                    };
                    let of = |v: &[f64]| -> f64 { h.iter().zip(v).map(|(h, v)| h * v).sum() };
                    let push = of(&bed.soil().normal) * of(&nodal).max(0.0) * area / (n * n) as f64;
                    for (sum, h) in expected.iter_mut().zip(&h) {
                        *sum += push * h;
                    }
                }
            }
            let found: Vec<f64> = r
                .internal_force
                .iter()
                .skip(2)
                .step_by(6)
                .map(|f| -f)
                .collect();
            let size = largest(&expected);
            let worst = found
                .iter()
                .zip(&expected)
                .map(|(a, b)| (a - b).abs() / size)
                .fold(0.0, f64::max);
            // Tangent by central differences.
            let mut slope: f64 = 0.0;
            let step = 1e-6;
            for dof in (2..u.len()).step_by(6) {
                let at = |s: f64| {
                    let mut v = u.clone();
                    v[dof] += s;
                    with(shape, |c| bed.respond(c, &v, &[]))
                        .unwrap()
                        .internal_force
                };
                let (up, down) = (at(step), at(-step));
                for (row, (up, down)) in up.iter().zip(&down).enumerate() {
                    let k = r.tangent.get(row, dof).unwrap();
                    slope = slope
                        .max(((up - down) / (2.0 * step) - k).abs() / largest(r.tangent.values()));
                }
            }
            assert!(
                worst < 1e-3 && slope < 2e-7,
                "{} {:?}: {worst} {slope}",
                shape.len(),
                (a, b, c, d)
            );
        }
    }
}

#[test]
fn a_rigid_slab_that_lifts_has_the_same_reaction_in_any_mesh() {
    // 3×2 m turned about a line oblique to its sides: w = 0.001 (1 − 0.5x − 0.3y).
    let field = |p: &Point| 1e-3 * (1.0 - 0.5 * p[0] - 0.3 * p[1]);
    // The pressed part is a quadrilateral: (0,0), (2,0), (0.8,2), (0,2).
    let pressed = [
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [0.8, 2.0, 0.0],
        [0.0, 2.0, 0.0],
    ];
    let sum =
        |g: &dyn Fn(f64, f64) -> f64| fan(&pressed, 400, |x, y| K * field(&[x, y, 0.0]) * g(x, y));
    let (force, about_x, about_y) = (sum(&|_, _| 1.0), sum(&|_, y| y), sum(&|x, _| -x));
    for cells in CELLS {
        for n in [[1, 1], [2, 3], [7, 5]] {
            let mesh = Mesh::grid(n, cells, |i, j| {
                let jump = if i % n[0] != 0 && j % n[1] != 0 {
                    0.1 * ((i + 2 * j) % 3) as f64
                } else {
                    0.0
                };
                [
                    3.0 * i as f64 / n[0] as f64 + jump,
                    2.0 * j as f64 / n[1] as f64 - jump,
                    0.0,
                ]
            });
            let mut total = [0.0; 4];
            for list in &mesh.lists {
                let coords = mesh.coords(list);
                let bed = SoilBed::new(Soil {
                    contact: Contact::NoTension,
                    ..Soil::winkler(vec![K; list.len()])
                })
                .unwrap();
                let u: Vec<f64> = coords
                    .iter()
                    .flat_map(|p| [0.0, 0.0, -field(p), 0.0, 0.0, 0.0])
                    .collect();
                let r = with(&coords, |c| bed.reaction(c, &u)).unwrap();
                for (sum, v) in
                    total
                        .iter_mut()
                        .zip([r.force[2], r.moment[0], r.moment[1], r.contact_area])
                {
                    *sum += v;
                }
            }
            for (found, expected) in total.iter().zip([force, about_x, about_y, 2.8]) {
                assert!(
                    (found / expected - 1.0).abs() < 3e-6,
                    "{cells:?} {n:?} {total:?}"
                );
            }
        }
    }
}

/// Reaction of ground with shear stiffness beyond a polygon that settles 1 m evenly: the ground
/// itself, meshed with its own elements around a square `[0, side]²`, or outside three
/// quarters of it when `concave`.
fn meshed_outside(n: usize, concave: bool) -> f64 {
    // λ = 1, k = G = 1. The far border is 5 m away.
    let side = 6.0;
    let far = 5.0;
    let whole = side + 2.0 * far;
    let cell = side / n as f64;
    let count = (whole / cell).round() as usize;
    let first = (far / cell).round() as usize;
    let mesh = Mesh::grid([count, count], Cells::Quads, |i, j| {
        [i as f64 * cell, j as f64 * cell, 0.0]
    });
    let inside = |i: usize, j: usize| {
        let (i, j) = (i as isize - first as isize, j as isize - first as isize);
        let n = n as isize;
        (0..=n).contains(&i) && (0..=n).contains(&j) && !(concave && i > n / 2 && j > n / 2)
    };
    let node = |i: usize, j: usize| j * (count + 1) + i;
    let mut system = System::new(mesh.nodes.len());
    let bed = SoilBed::new(Soil {
        shear: 1.0,
        ..Soil::winkler(vec![1.0; 4])
    })
    .unwrap();
    let lists: Vec<_> = (0..count * count)
        .filter(|c| {
            let (i, j) = (c % count, c / count);
            // Leave out the cells under the slab.
            ![(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)]
                .iter()
                .all(|(i, j)| inside(*i, *j))
        })
        .map(|c| mesh.lists[c].clone())
        .collect();
    for list in &lists {
        system.add(&bed, list, &mesh.coords(list));
    }
    let mut settled = vec![0.0; system.load.len()];
    for j in 0..=count {
        for i in 0..=count {
            system.hold(node(i, j), &[0, 1, 3, 4, 5]);
            if inside(i, j) {
                system.hold(node(i, j), &[2]);
                settled[6 * node(i, j) + 2] = 1.0;
            }
        }
    }
    // Forces of the settled nodes on the rest.
    let push = |system: &mut System, u: &[f64], sign: f64| {
        for list in &lists {
            let f = with(&mesh.coords(list), |c| bed.respond(c, &part(u, list), &[]))
                .unwrap()
                .internal_force;
            system.push(list, &f.iter().map(|f| sign * f).collect::<Vec<_>>());
        }
    };
    push(&mut system, &settled, -1.0);
    let u = system.solve();
    let all: Vec<f64> = u.iter().zip(&settled).map(|(a, b)| a + b).collect();
    // Energy: twice it is the reaction, as the settlement is one.
    lists
        .iter()
        .map(|list| {
            let own = part(&all, list);
            let f = with(&mesh.coords(list), |c| bed.respond(c, &own, &[]))
                .unwrap()
                .internal_force;
            f.iter().zip(&own).map(|(f, u)| f * u).sum::<f64>()
        })
        .sum()
}

#[test]
fn the_ground_outside_is_that_of_its_own_mesh() {
    let corner = |turn: f64| {
        let corner = SoilCorner::new(1.0, turn, [0.0, 0.0, 1.0]).unwrap();
        corner.factor()
    };
    assert!((corner(-PI / 2.0) + 4.0 / PI).abs() < 1e-14);
    assert!((corner(1e-4) / 1e-4 - 0.5).abs() < 1e-4);
    // Perimeter of 24 m, and corners. The error of the mesh falls with the square of the cell
    // and, because of the reentrant corners of the ground, with its power 4/3.
    for (concave, limit) in [(false, 2e-4), (true, 2e-3)] {
        let square = corner(PI / 2.0);
        let exact = 24.0
            + if concave {
                5.0 * square + corner(-PI / 2.0)
            } else {
                4.0 * square
            };
        let [a, b, c] = [6, 12, 24].map(|n| meshed_outside(n, concave));
        let part = 1.0 - math::powf(0.5, 4.0 / 3.0);
        let rest = math::powf(0.5, 4.0 / 3.0);
        // a = E + x + y, b = E + x/4 + y·rest, c = E + x/16 + y·rest².
        let y = ((b - c) - (a - b) / 4.0) / (part * rest - part / 4.0);
        let x = ((a - b) - part * y) / 0.75;
        let found = a - x - y;
        assert!((found / exact - 1.0).abs() < limit, "{found} {exact}");
        // The mesh gives an upper bound, below the 3/4 of Vlasov at the corners.
        assert!(concave || c < 24.0 + 4.0 * 0.75);
    }
}

#[test]
fn a_rigid_slab_carries_its_perimeter_besides_its_area() {
    // k A + √(kG) P + G ΣC, by hand, for a rectangle of 5×3 m in cells of three nodes.
    let (k, g) = (4e6, 9e6);
    let mesh = Mesh::grid([5, 3], Cells::Mixed, |i, j| {
        turned([i as f64, j as f64, 0.0])
    });
    let ring = border(&mesh.nodes, &mesh.lists).unwrap();
    assert_eq!((ring.sides.len(), ring.corners.len()), (16, 4));
    let normal = turned([0.0, 0.0, 1.0]);
    let settled = |x: f64, y: f64| 0.01 + 0.002 * x - 0.001 * y * x;
    let flat = |list: &[usize]| -> Vec<f64> {
        let node = [normal.map(|v| -0.01 * v), [0.0; 3]].concat();
        node.repeat(list.len())
    };
    let uneven = |list: &[usize]| -> Vec<f64> {
        list.iter()
            .flat_map(|n| {
                let w = settled((n % 6) as f64, (n / 6) as f64);
                [normal.map(|v| -w * v), [0.0; 3]].concat()
            })
            .collect()
    };
    let (mut total, mut energy, mut field) = (0.0, 0.0, [0.0; 2]);
    let mut add = |element: &dyn Element, list: &[usize], own: [f64; 2]| {
        with(&mesh.coords(list), |c| {
            let f = element.respond(c, &flat(list), &[]).unwrap().internal_force;
            total -= f
                .chunks_exact(6)
                .map(|f| f[0] * normal[0] + f[1] * normal[1] + f[2] * normal[2])
                .sum::<f64>();
            let u = uneven(list);
            let f = element.respond(c, &u, &[]).unwrap().internal_force;
            energy += f.iter().zip(&u).map(|(f, u)| f * u).sum::<f64>();
        });
        field[0] += own[0];
        field[1] += own[1];
    };
    for list in &mesh.lists {
        let bed = SoilBed::new(Soil {
            shear: g,
            ..Soil::winkler(vec![k; list.len()])
        })
        .unwrap();
        let own = with(&mesh.coords(list), |c| bed.field(c, &uneven(list))).unwrap();
        add(&bed, list, own);
    }
    for side in &ring.sides {
        let edge = SoilEdge::new([k; 2], g, normal).unwrap();
        let own = with(&mesh.coords(&side.nodes), |c| {
            edge.field(c, &uneven(&side.nodes))
        })
        .unwrap();
        add(&edge, &side.nodes, own);
    }
    for corner in &ring.corners {
        assert!((corner.turn - PI / 2.0).abs() < 1e-12);
        let ground = SoilCorner::new(g, corner.turn, corner.normal).unwrap();
        let own = ground.field(&uneven(&[corner.node])).unwrap();
        add(&ground, &[corner.node], own);
    }
    let exact = 0.01 * (k * 15.0 + 6e6 * 16.0 + g * 4.0 * 0.601_987_296_980_947);
    assert!((total / exact - 1.0).abs() < 1e-12, "{total} {exact}");
    // The integrals that Vlasov's decay needs are the two parts of the energy.
    let parts = k * field[0] + g * field[1];
    assert!((parts / energy - 1.0).abs() < 1e-12, "{parts} {energy}");
}
fn turned(v: Point) -> Point {
    let axes = [[2.0, 1.0, 2.0], [1.0, 2.0, -2.0], [-2.0, 2.0, 1.0]];
    std::array::from_fn(|i| (0..3).map(|k| v[k] * axes[k][i]).sum::<f64>() / 3.0)
}

#[test]
fn a_beam_that_lifts_keeps_a_contact_of_pi_over_lambda() {
    // Without weight, the free beam under a load at its middle touches the ground over π/λ,
    // whatever the load: there Hetényi's free beam has no settlement at its ends.
    let (length, t): (f64, f64) = (10.0, 0.4);
    let lambda = math::sqrt(math::sqrt(K / (4.0 * E * t * t * t / 12.0)));
    let exact = 1e5 * lambda / (2.0 * K) * (1.0 + math::cosh(PI)) / math::sinh(PI);
    assert!(lambda * length > 1.3 * PI);
    let mut stiffness = slab(E, 0.0, t).stiffness();
    for i in 0..2 {
        stiffness.shear[i][i] *= 1e3;
    }
    let section = Section::from_stiffness(&stiffness, AreaMass::default()).unwrap();
    for cells in CELLS {
        let errors = [10, 20, 40].map(|n| {
            let mesh = Mesh::grid([n, 2], cells, |i, j| {
                [length * i as f64 / n as f64, 0.5 * j as f64, 0.0]
            });
            let shells = mesh.shells(section, None);
            let beds = beds(&mesh, |n| Soil {
                contact: Contact::NoTension,
                ..Soil::winkler(vec![K; n])
            });
            let middle = |j: usize| j * (n + 1) + n / 2;
            let mut load = vec![0.0; 6 * mesh.nodes.len()];
            for (j, share) in [0.25, 0.5, 0.25].into_iter().enumerate() {
                load[6 * middle(j) + 2] = -1e5 * share;
            }
            // Newton from an even settlement.
            let mut u = vec![0.0; load.len()];
            for w in u.iter_mut().skip(2).step_by(6) {
                *w = -1e-3;
            }
            let mut steps = 0;
            loop {
                let mut system = System::new(mesh.nodes.len());
                system.add_shells(&mesh, &shells);
                system.load = load.clone();
                for (sum, f) in system.load.iter_mut().zip(residual(&mesh, &shells, &u)) {
                    *sum -= f;
                }
                for (list, bed) in mesh.lists.iter().zip(&beds) {
                    let r =
                        with(&mesh.coords(list), |c| bed.respond(c, &part(&u, list), &[])).unwrap();
                    system.add_matrix(list, &r.tangent);
                    system.push(
                        list,
                        &r.internal_force.iter().map(|f| -f).collect::<Vec<_>>(),
                    );
                }
                system.hold(middle(0), &[0, 1, 5]);
                system.hold(middle(2), &[0]);
                let left = largest(
                    &system
                        .load
                        .iter()
                        .zip(&system.held)
                        .map(|(f, held)| if *held { 0.0 } else { *f })
                        .collect::<Vec<_>>(),
                );
                if left < 1e-3 {
                    break;
                }
                steps += 1;
                assert!(steps < 15, "{cells:?} {n} {left}");
                for (u, d) in u.iter_mut().zip(system.solve()) {
                    *u += d;
                }
            }
            let (mut area, mut force) = (0.0, 0.0);
            for (list, bed) in mesh.lists.iter().zip(&beds) {
                let r = with(&mesh.coords(list), |c| bed.reaction(c, &part(&u, list))).unwrap();
                assert!(r.pressures.iter().all(|p| *p >= 0.0));
                area += r.contact_area;
                force += r.force[2];
            }
            assert!((force / 1e5 - 1.0).abs() < 1e-7);
            [
                -u[6 * middle(1) + 2] / exact - 1.0,
                area * lambda / PI - 1.0,
            ]
        });
        let [_, medium, fine] = errors.map(|e| largest(&e));
        assert!(fine < 3e-3 && fine < 0.35 * medium, "{cells:?} {errors:?}");
    }
}

/// Slab of 6×4 m in cells of 1 m on a layer of 9 m, with three columns: gives the coupled
/// ground and the moduli of its cells.
fn raft(thickness: f64, even: bool) -> (Vec<f64>, Vec<f64>) {
    use engine_geo::raft::{couple, Contact, SlabResponse};
    use engine_geo::settlement::{Elastic, Footing, Ground, SoilLayer};
    use engine_geo::{Layer, Parameter, Provenance, StratifiedProfile};
    let measured = |v| Some(Parameter::new(v, Provenance::Measured));
    let layer = Layer::new(20.0, measured(18.0), None);
    let profile = StratifiedProfile::new(vec![layer], measured(20.0), measured(9.81)).unwrap();
    let elastic = Elastic {
        modulus: 25e6,
        poisson: 0.3,
    };
    let layer = SoilLayer {
        thickness: 9.0,
        elastic,
        compressibility: None,
    };
    let ground = Ground::new(vec![layer], &profile, 1.0).unwrap();

    let mesh = Mesh::grid([6, 4], Cells::Quads, |i, j| [i as f64, j as f64, 0.0]);
    let count = mesh.lists.len();
    let shells = mesh.shells(slab(E, 0.2, thickness), None);
    // The slab on ground that presses each cell evenly, with the given moduli.
    let on = |moduli: &[f64]| {
        let mut system = System::new(mesh.nodes.len());
        system.add_shells(&mesh, &shells);
        for (list, k) in mesh.lists.iter().zip(moduli) {
            let soil = Soil {
                spread: Spread::Mean,
                ..Soil::winkler(vec![*k; 4])
            };
            system.add(&SoilBed::new(soil).unwrap(), list, &mesh.coords(list));
        }
        system.hold(0, &[0, 1]);
        system.hold(6, &[1]);
        system
    };
    let settled = |u: &[f64]| -> Vec<f64> {
        let mean = |l: &Vec<usize>| -l.iter().map(|n| u[6 * n + 2]).sum::<f64>() / 4.0;
        mesh.lists.iter().map(mean).collect()
    };
    let mut load = vec![0.0; 6 * mesh.nodes.len()];
    if even {
        for n in mesh.lists.iter().flatten() {
            load[6 * n + 2] -= 25e3 / 4.0 * 2.0;
        }
    } else {
        for (node, force) in [(8, 9e5), (11, 6e5), (24, 12e5)] {
            load[6 * node + 2] = -force;
        }
    }
    let whole = -load.iter().sum::<f64>();
    let reference = vec![4e6; count];
    let factor = on(&reference).factor();
    let loaded = factor.solve(&load);
    let mut flexibility = vec![0.0; count * count];
    for (j, list) in mesh.lists.iter().enumerate() {
        let mut unit = vec![0.0; load.len()];
        for n in list {
            unit[6 * n + 2] = -0.25;
        }
        for (i, w) in settled(&factor.solve(&unit)).into_iter().enumerate() {
            flexibility[count * i + j] = w;
        }
    }
    let cells: Vec<Footing> = (0..count)
        .map(|c| Footing {
            x: (c % 6) as f64 + 0.5,
            y: (c / 6) as f64 + 0.5,
            width_x: 1.0,
            width_y: 1.0,
            pressure: 0.0,
        })
        .collect();
    let slab = SlabResponse {
        moduli: &reference,
        settlements: &settled(&loaded),
        flexibility: &engine_linalg::DMat::new(count, count, flexibility).unwrap(),
    };
    let r = couple(&ground, &cells, &slab, Contact::NoTension).unwrap();
    assert!((r.pressures.iter().sum::<f64>() / whole - 1.0).abs() < 1e-10);

    // The slab on the moduli found, and on the first springs with the corrections, settles as
    // the ground does.
    let mut again = on(&r.moduli);
    again.load = load.clone();
    let on_moduli = settled(&again.solve());
    for (list, q) in mesh.lists.iter().zip(&r.corrections) {
        for n in list {
            load[6 * n + 2] -= q / 4.0;
        }
    }
    let corrected = settled(&factor.solve(&load));
    let size = largest(&r.settlements);
    for (i, w) in r.settlements.iter().enumerate() {
        assert!(
            (on_moduli[i] - w).abs() < 1e-9 * size,
            "{} {w}",
            on_moduli[i]
        );
        assert!((corrected[i] - w).abs() < 1e-9 * size);
        assert!((r.ground[i] - w).abs() < 1e-9 * size);
    }
    (r.pressures, r.moduli)
}

#[test]
fn a_slab_and_layered_ground_settle_the_same_with_the_moduli_found() {
    let (pressures, _) = raft(0.5, false);
    assert!(pressures.iter().all(|p| *p > 0.0));
    // A flexible slab passes an even load on as it comes, and its corners settle about half as
    // much as its middle; a stiff one presses more at the corners.
    let (pressures, moduli) = raft(0.02, true);
    assert!(pressures.iter().all(|p| (p / 50e3 - 1.0).abs() < 5e-3));
    assert!(moduli[0] > 1.5 * moduli[8], "{moduli:?}");
    let (pressures, moduli) = raft(3.0, true);
    assert!(pressures[0] > 3.0 * pressures[8], "{pressures:?}");
    assert!((moduli[0] / moduli[8] - pressures[0] / pressures[8]).abs() < 0.01);
}

#[test]
fn the_decay_of_vlasov_makes_the_energy_least() {
    // The energy of slab and ground is −f·u/2, least for the best decay: there the work of the
    // load has no slope. The cycle is that of the documentation of `vlasov::Layer::decay`.
    use engine_geo::{settlement::Elastic, vlasov::Layer};
    let soil = Elastic {
        modulus: 20e6,
        poisson: 0.25,
    };
    let layer = Layer {
        thickness: 8.0,
        soil,
    };
    let mesh = Mesh::grid([6, 4], Cells::Mixed, |i, j| [i as f64, j as f64, 0.0]);
    let shells = mesh.shells(slab(E, 0.2, 0.3), None);
    let ring = border(&mesh.nodes, &mesh.lists).unwrap();
    // Work of the load, and the decay that its settlement asks for.
    let cycle = |decay: f64| -> [f64; 2] {
        let p = layer.parameters(decay).unwrap();
        let beds = beds(&mesh, |n| Soil {
            shear: p.shear,
            ..Soil::winkler(vec![p.modulus; n])
        });
        let edges = ring.sides.iter().map(|side| {
            let edge = SoilEdge::new([p.modulus; 2], p.shear, [0.0, 0.0, 1.0]).unwrap();
            (edge, side.nodes)
        });
        let edges: Vec<_> = edges.collect();
        let corners = ring.corners.iter().map(|c| {
            let corner = SoilCorner::new(p.shear, c.turn, c.normal).unwrap();
            (corner, [c.node])
        });
        let corners: Vec<_> = corners.collect();
        let mut system = System::new(mesh.nodes.len());
        system.add_shells(&mesh, &shells);
        add_beds(&mut system, &mesh, &beds);
        for (edge, list) in &edges {
            system.add(edge, list, &mesh.coords(list));
        }
        for (corner, list) in &corners {
            system.add(corner, list, &mesh.coords(list));
        }
        system.hold(0, &[0, 1]);
        system.hold(6, &[1]);
        for (node, force) in [(8, 9e5), (11, 6e5), (27, 12e5)] {
            system.load[6 * node + 2] = -force;
        }
        let u = system.solve();
        let mut field = [0.0; 2];
        let mut add = |own: [f64; 2]| {
            field[0] += own[0];
            field[1] += own[1];
        };
        for (list, bed) in mesh.lists.iter().zip(&beds) {
            add(with(&mesh.coords(list), |c| bed.field(c, &part(&u, list))).unwrap());
        }
        for (edge, list) in &edges {
            add(with(&mesh.coords(list), |c| edge.field(c, &part(&u, list))).unwrap());
        }
        for (corner, list) in &corners {
            add(corner.field(&part(&u, list)).unwrap());
        }
        let work = system.load.iter().zip(&u).map(|(f, u)| f * u).sum();
        [work, layer.decay(field[1] / field[0]).unwrap()]
    };
    let mut decay = 1.0;
    let mut steps = 0;
    loop {
        let [_, next] = cycle(decay);
        let change = (next / decay - 1.0).abs();
        decay = next;
        steps += 1;
        if change < 1e-10 {
            break;
        }
        assert!(steps < 30, "{decay} {change}");
    }
    let work = |factor: f64| cycle(factor * decay)[0];
    let (best, up, down) = (work(1.0), work(1.01), work(0.99));
    assert!(best > up && best > down);
    // Slope over what a decay 1% off loses.
    let slope = (up - down).abs() / 2.0 / (best - (up + down) / 2.0);
    assert!(slope < 0.05, "{decay} {steps} {slope}");
}

#[test]
fn an_even_pressure_per_element_follows_the_mean_settlement() {
    let shape = SHAPES[0];
    let area = fan(shape, 1, |_, _| 1.0);
    for contact in [Contact::Bonded, Contact::NoTension] {
        let soil = Soil {
            spread: Spread::Mean,
            contact,
            face: Face::Positive,
            ..Soil::winkler(vec![K; 4])
        };
        let bed = SoilBed::new(soil).unwrap();
        let mean = fan(shape, 300, |x, y| 0.01 * (x - 0.5 * y));
        for sign in [1.0, -1.0] {
            // The +z face rests on the ground: positive displacements press.
            let u: Vec<f64> = shape
                .iter()
                .flat_map(|p| [0.0, 0.0, sign * 0.01 * (p[0] - 0.5 * p[1]), 0.0, 0.0, 0.0])
                .collect();
            let r = with(shape, |c| bed.reaction(c, &u)).unwrap();
            let pressed = sign > 0.0 || contact == Contact::Bonded;
            let force = if pressed { sign * K * mean } else { 0.0 };
            assert!((r.force[2] + force).abs() < 1e-6 * K * mean);
            assert!(r
                .pressures
                .iter()
                .all(|p| (p * area - force).abs() < 1e-6 * K * mean));
            assert_eq!(r.contact_area > 0.0, pressed);
            assert!((r.nodal_areas.iter().sum::<f64>() - area).abs() < 1e-12);
            assert!((r.nodal_forces.iter().sum::<f64>() - force).abs() < 1e-6 * K * mean);
        }
    }
}

#[test]
fn the_border_of_a_mesh_goes_around_it_and_around_its_openings() {
    // 3×3 cells without the one in the middle.
    let mut mesh = Mesh::grid([3, 3], Cells::Quads, |i, j| [i as f64, j as f64, 0.0]);
    mesh.lists.remove(4);
    let ring = border(&mesh.nodes, &mesh.lists).unwrap();
    assert_eq!(ring.sides.len(), 16);
    let turns: Vec<_> = ring
        .corners
        .iter()
        .map(|c| (c.node, (c.turn * 2.0 / PI).round()))
        .collect();
    let expected = [
        (0, 1.0),
        (3, 1.0),
        (5, -1.0),
        (6, -1.0),
        (9, -1.0),
        (10, -1.0),
        (12, 1.0),
        (15, 1.0),
    ];
    assert_eq!(turns, expected);
    assert_eq!(
        ring.sides[0],
        BorderSide {
            slab: 0,
            side: 0,
            nodes: [0, 1]
        }
    );
    // One slab listed the other way around, slabs that touch at one node, and bad lists.
    let mut turned = mesh.lists.clone();
    turned[1].reverse();
    let touching = vec![mesh.lists[0].clone(), vec![5, 6, 10, 9]];
    for lists in [turned, touching, vec![vec![0, 1]], vec![vec![0, 1, 99]]] {
        assert_eq!(border(&mesh.nodes, &lists).unwrap_err().code, "ENG-E-0010");
    }
}

#[test]
fn bad_ground_is_rejected() {
    let good = Soil::winkler(vec![K; 4]);
    for (soil, code) in [
        (Soil::winkler(vec![K; 2]), "ENG-E-0010"),
        (Soil::winkler(vec![K, K, K, -1.0]), "ENG-E-0010"),
        (Soil::winkler(vec![K, K, K, f64::NAN]), "ENG-E-0008"),
        (
            Soil {
                tangential: vec![K; 3],
                ..good.clone()
            },
            "ENG-E-0010",
        ),
        (
            Soil {
                depth: -0.1,
                ..good.clone()
            },
            "ENG-E-0010",
        ),
        (
            Soil {
                shear: 1e6,
                contact: Contact::NoTension,
                ..good.clone()
            },
            "ENG-E-0010",
        ),
    ] {
        assert_eq!(SoilBed::new(soil).unwrap_err().code, code);
    }
    let bed = SoilBed::new(good).unwrap();
    let wrong = with(SHAPES[1], |c| bed.reaction(c, &[0.0; 24]).unwrap_err().code);
    assert_eq!(wrong, "ENG-E-0010");
    let up = [0.0, 0.0, 1.0];
    assert_eq!(
        SoilEdge::new([K, 0.0], 1e6, up).unwrap_err().code,
        "ENG-E-0010"
    );
    assert_eq!(
        SoilEdge::new([K; 2], 1e6, [0.0; 3]).unwrap_err().code,
        "ENG-E-0010"
    );
    assert_eq!(
        SoilCorner::new(1e6, -3.0, up).unwrap_err().code,
        "ENG-E-0010"
    );
    let edge = SoilEdge::new([K; 2], 1e6, up).unwrap();
    let point = with(&[[1.0; 3]; 2], |c| {
        edge.respond(c, &[0.0; 12], &[]).unwrap_err().code
    });
    assert_eq!(point, "ENG-E-0005");
}
