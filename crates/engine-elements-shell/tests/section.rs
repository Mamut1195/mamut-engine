//! Orthotropic, layered, and ribbed sections, and temperature.
mod support;

use engine_contracts::{MassKind, MemberLoad};
use engine_core::math;
use engine_elements_shell::section::*;
use engine_elements_shell::ShellElement;
use std::f64::consts::PI;
use support::*;

const TIMBER: Orthotropic = Orthotropic {
    modulus: [11e9, 0.4e9],
    poisson: 0.35,
    shear: 0.69e9,
    transverse_shear: [0.69e9, 0.05e9],
    density: 420.0,
    expansion: [4e-6, 30e-6],
};

fn ply(material: Orthotropic, thickness: f64, degrees: f64) -> Ply {
    Ply {
        material,
        thickness,
        angle: degrees * PI / 180.0,
    }
}

/// Simply supported rectangle under a uniform pressure: `[w, Mx, My]` at the center by
/// Navier's series with shear strain, for a section without coupling along its own axes.
fn navier(s: &Stiffness, [a, b]: [f64; 2]) -> [f64; 3] {
    let d = s.bending;
    let mut sum = [0.0; 3];
    for m in (1..200).step_by(2) {
        for n in (1..200).step_by(2) {
            let (x, y) = (m as f64 * PI / a, n as f64 * PI / b);
            let load = 16.0 / (PI * PI * (m * n) as f64);
            // Rotations bx cos·sin and by sin·cos, w sin·sin; Mx = −D11 x bx − D12 y by.
            let (sx, sy) = (s.shear[0][0], s.shear[1][1]);
            let k = [
                [
                    d[0][0] * x * x + d[2][2] * y * y + sx,
                    (d[0][1] + d[2][2]) * x * y,
                    sx * x,
                ],
                [
                    (d[0][1] + d[2][2]) * x * y,
                    d[1][1] * y * y + d[2][2] * x * x + sy,
                    sy * y,
                ],
                [sx * x, sy * y, sx * x * x + sy * y * y],
            ];
            // Cramer with the load in the last equation.
            let minor = |i: usize, j: usize| k[0][i] * k[1][j] - k[0][j] * k[1][i];
            let (c0, c1, c2) = (minor(1, 2), -minor(0, 2), minor(0, 1));
            let det = k[2][0] * c0 + k[2][1] * c1 + k[2][2] * c2;
            let [bx, by, w] = [c0, c1, c2].map(|c| c * load / det);
            let sign = if (m + n) / 2 % 2 == 1 { 1.0 } else { -1.0 };
            sum[0] += sign * w;
            sum[1] -= sign * (d[0][0] * x * bx + d[0][1] * y * by);
            sum[2] -= sign * (d[0][1] * x * bx + d[1][1] * y * by);
        }
    }
    sum
}

/// The same with elements, over the series, with `n`×`n` cells and displaced nodes.
fn plate(section: Section, [a, b]: [f64; 2], n: usize, cells: Cells, jump: f64) -> [f64; 3] {
    let (h, k) = (a / n as f64, b / n as f64);
    let mesh = Mesh::grid([n, n], cells, |i, j| {
        let inside = i % n != 0 && j % n != 0 && (i, j) != (n / 2, n / 2);
        let by = if inside {
            jump * (((3 * i + 5 * j) % 4) as f64 - 1.5)
        } else {
            0.0
        };
        [(i as f64 + by) * h, (j as f64 - by) * k, 0.0]
    });
    let shells = mesh.shells(section, Some([1.0, 0.0, 0.0]));
    let mut system = System::new(mesh.nodes.len());
    system.add_shells(&mesh, &shells);
    for (list, shell) in mesh.lists.iter().zip(&shells) {
        let load = MemberLoad::Surface {
            force_per_area: [0.0, 0.0, 1.0],
        };
        let f = with(&mesh.coords(list), |c| shell.load_vector(c, &load)).unwrap();
        system.push(list, &f);
    }
    for (node, [x, y, _]) in mesh.nodes.iter().enumerate() {
        if *x < 1e-9 || *x > a - 1e-9 {
            system.hold(node, &[1, 2, 3]);
        }
        if *y < 1e-9 || *y > b - 1e-9 {
            system.hold(node, &[0, 2, 4]);
        }
    }
    let u = system.solve();
    let center = (n / 2) * (n + 1) + n / 2;
    let (mut sum, mut count) = ([0.0; 8], 0.0);
    for (list, shell) in mesh.lists.iter().zip(&shells) {
        if let Some(i) = list.iter().position(|node| *node == center) {
            let r = with(&mesh.coords(list), |c| {
                shell.recover_surface(c, &part(&u, list))
            })
            .unwrap();
            count += 1.0;
            for (sum, v) in sum.iter_mut().zip(r[i + 1].resultants) {
                *sum += v;
            }
        }
    }
    [u[6 * center + 2], sum[3] / count, sum[4] / count]
}

/// Plies that couple everything: an angle, unequal layers, and nodes off their middle.
fn unsymmetric() -> Laminate {
    let mortar = Orthotropic::isotropic(25e9, 0.2, 2300.0, 1e-5);
    let plies = vec![
        ply(TIMBER, 0.05, 0.0),
        ply(TIMBER, 0.03, 35.0),
        ply(mortar, 0.06, 0.0),
    ];
    Laminate::new(plies, -0.03).unwrap()
}

#[test]
fn shear_stiffness_is_that_of_the_stresses_in_equilibrium_with_the_bending() {
    // A homogeneous plate has 5/6 of its thickness, wherever its nodes are.
    let concrete = Orthotropic::isotropic(3e10, 0.2, 2400.0, 1e-5);
    let solid = Laminate::new(vec![ply(concrete, 0.2, 20.0)], 0.05).unwrap();
    let s = solid.section().stiffness().shear;
    let exact = 5.0 / 6.0 * concrete.shear * 0.2;
    for (value, expected) in s.as_flattened().iter().zip([exact, 0.0, 0.0, exact]) {
        assert!((value - expected).abs() < 1e-12 * exact, "{s:?}");
    }
    // Crossed plies as a beam along x: τ = ∫E z dz / EI per unit of V, by slices from the
    // free face. Without Poisson's effect the plate is that beam.
    let board = Orthotropic {
        poisson: 0.0,
        ..TIMBER
    };
    let layers = [(0.04, 0.0), (0.02, 90.0), (0.03, 0.0), (0.05, 90.0)];
    let plies = layers.map(|(t, angle)| ply(board, t, angle)).to_vec();
    let panel = Laminate::centered(plies).unwrap();
    for (axis, turned) in [(0, 0.0), (1, 90.0)] {
        let slices = 7000;
        let step = 0.14 / slices as f64;
        let mut z = -0.07;
        let at = |z: f64| {
            let mut top = -0.07;
            for (t, angle) in layers {
                top += t;
                if z < top {
                    return if angle == turned {
                        (11e9, 0.69e9)
                    } else {
                        (0.4e9, 0.05e9)
                    };
                }
            }
            unreachable!()
        };
        let column: Vec<_> = (0..slices)
            .map(|i| at(-0.07 + (i as f64 + 0.5) * step))
            .collect();
        let (mut ea, mut es, mut ei) = (0.0, 0.0, 0.0);
        for (i, (e, _)) in column.iter().enumerate() {
            let z = -0.07 + (i as f64 + 0.5) * step;
            ea += e * step;
            es += e * z * step;
            ei += e * z * z * step;
        }
        let neutral = es / ea;
        ei -= ea * neutral * neutral;
        let (mut flow, mut flexibility) = (0.0, 0.0);
        for (e, g) in column {
            let slice = e * (z + step / 2.0 - neutral) * step / ei;
            let middle: f64 = flow - slice / 2.0;
            flexibility += middle * middle / g * step;
            flow -= slice;
            z += step;
        }
        let s = panel.section().stiffness().shear[axis][axis];
        assert!(
            (s * flexibility - 1.0).abs() < 1e-5,
            "{axis} {}",
            s * flexibility
        );
        // The soft plies carry shear: far from 5/6 of the mean modulus.
        assert!(s < 0.7 * 5.0 / 6.0 * 0.14 * 0.37e9);
    }
}

#[test]
fn ply_stresses_add_up_to_the_resultants() {
    let panel = unsymmetric();
    let resultants = [2e5, -1e5, 4e4, 3e3, -5e3, 2e3, 7e3, -4e3];
    let rises = [5.0, 20.0, 10.0, -8.0];
    for rises in [&[][..], &rises] {
        let stresses = panel.stresses(&resultants, rises).unwrap();
        assert_eq!(stresses.len(), 9);
        let mut sum = [0.0; 8];
        for (points, (thickness, degrees)) in
            stresses
                .chunks_exact(3)
                .zip([(0.05, 0.0), (0.03, 35.0), (0.06, 0.0)])
        {
            let (s, c) = math::sin_cos(degrees * PI / 180.0);
            // Simpson is exact: the stresses are linear and the shear quadratic.
            for (p, weight) in points.iter().zip([1.0 / 6.0, 2.0 / 3.0, 1.0 / 6.0]) {
                let ([a, b], t) = (p.normal, p.shear);
                let [q, r] = p.transverse_shear;
                let stress = [
                    c * c * a + s * s * b - 2.0 * c * s * t,
                    s * s * a + c * c * b + 2.0 * c * s * t,
                    c * s * (a - b) + (c * c - s * s) * t,
                ];
                for i in 0..3 {
                    sum[i] += stress[i] * weight * thickness;
                    sum[3 + i] += stress[i] * p.height * weight * thickness;
                }
                sum[6] += (c * q - s * r) * weight * thickness;
                sum[7] += (s * q + c * r) * weight * thickness;
            }
        }
        for (sum, expected) in sum.iter().zip(resultants) {
            assert!((sum - expected).abs() < 1e-9 * 2e5, "{sum} {expected}");
        }
        // Nothing on the free faces.
        for face in [stresses[0], stresses[8]] {
            assert!(largest(&face.transverse_shear) < 1e-6, "{face:?}");
        }
    }
}

/// The distorted patch of `ENG-ELM-008` in an oblique plane, with some cells split.
fn patch(split: [bool; 5]) -> Mesh {
    let nodes = [
        [0.0, 0.0],
        [0.24, 0.0],
        [0.24, 0.12],
        [0.0, 0.12],
        [0.04, 0.02],
        [0.18, 0.03],
        [0.16, 0.08],
        [0.08, 0.08],
    ];
    let ring = [
        [0, 1, 5, 4],
        [1, 2, 6, 5],
        [2, 3, 7, 6],
        [3, 0, 4, 7],
        [4, 5, 6, 7],
    ];
    let mut lists = Vec::new();
    for ([a, b, c, d], split) in ring.into_iter().zip(split) {
        if split {
            lists.extend([vec![b, d, a], vec![c, d, b]]);
        } else {
            lists.push(vec![a, b, c, d]);
        }
    }
    Mesh {
        nodes: nodes.map(|[x, y]| turn([x, y, 0.0])).to_vec(),
        lists,
    }
}
fn turn(v: Point) -> Point {
    let axes = [[2.0, 1.0, 2.0], [1.0, 2.0, -2.0], [-2.0, 2.0, 1.0]];
    std::array::from_fn(|i| (0..3).map(|k| v[k] * axes[k][i]).sum::<f64>() / 3.0)
}
/// Displacements for constant strains and curvatures `[εx, εy, γxy, κx, κy, κxy]`.
fn constant(nodes: &[Point], e: [f64; 6]) -> Vec<f64> {
    let node = |p: &Point| {
        let axis = |k: f64, l: f64, m: f64| p[0] * k / 3.0 + p[1] * l / 3.0 + p[2] * m / 3.0;
        let (x, y) = (axis(2.0, 1.0, 2.0), axis(1.0, 2.0, -2.0));
        let w = -(e[3] * x * x + e[5] * x * y + e[4] * y * y) / 2.0;
        let (wx, wy) = (-e[3] * x - e[5] * y / 2.0, -e[5] * x / 2.0 - e[4] * y);
        let plane = [e[0] * x + e[2] * y / 2.0, e[1] * y + e[2] * x / 2.0, w];
        [turn(plane), turn([wy, -wx, 0.0])].concat()
    };
    nodes.iter().flat_map(node).collect()
}

#[test]
fn distorted_patches_of_a_coupled_section_keep_constant_strains_and_curvatures() {
    let panel = unsymmetric();
    let e = [1e-4, -2e-4, 3e-4, 4e-3, -2e-3, 5e-3];
    let Stiffness {
        membrane: a,
        coupling: b,
        bending: d,
        ..
    } = panel.section().stiffness();
    let row =
        |m: [f64; 3], n: [f64; 3]| -> f64 { (0..3).map(|j| m[j] * e[j] + n[j] * e[3 + j]).sum() };
    let expected: Vec<f64> = (0..3)
        .map(|i| row(a[i], b[i]))
        .chain((0..3).map(|i| row(b[i], d[i])))
        .collect();
    let expected_all = expected.clone();
    assert!(largest(b.as_flattened()) > 0.1 * 0.03 * a[0][0]);
    let free = FreeStrain {
        membrane: [e[0], e[1], e[2]],
        curvature: [e[3], e[4], e[5]],
    };
    for split in [[false; 5], [true; 5], [true, false, true, false, false]] {
        let mesh = patch(split);
        let shells = mesh.shells(*panel.section(), Some(turn([1.0, 0.0, 0.0])));
        let u = constant(&mesh.nodes, e);
        let mut thermal = vec![0.0; u.len()];
        for (list, shell) in mesh.lists.iter().zip(&shells) {
            with(&mesh.coords(list), |c| {
                for point in shell.recover_surface(c, &part(&u, list)).unwrap() {
                    for (i, (value, expected)) in point.resultants.iter().zip(&expected).enumerate()
                    {
                        let size = largest(if i < 3 {
                            &expected_all[..3]
                        } else {
                            &expected_all[3..]
                        });
                        assert!((value - expected).abs() < 1e-9 * size, "{split:?} {i}");
                    }
                    // Shear strains that rounding leaves in thin plates.
                    assert!(largest(&point.resultants[6..]) < 1e-3, "{point:?}");
                }
                // As a free strain, the same motion causes no force.
                for point in shell.recover_with(c, &part(&u, list), &free).unwrap() {
                    assert!(largest(&point.resultants[..6]) < 1e-9 * largest(&expected));
                }
                let f = shell.free_strain_load(c, &free).unwrap();
                for (at, f) in dofs(list).zip(f) {
                    thermal[at] += f;
                }
            });
        }
        let f = residual(&mesh, &shells, &u);
        let size = largest(&f);
        assert!(largest(&f[24..]) < 1e-9 * size, "{split:?} {:?}", &f[24..]);
        let difference: Vec<_> = f.iter().zip(&thermal).map(|(a, b)| a - b).collect();
        assert!(largest(&difference) < 1e-9 * size, "{split:?}");
    }
}

/// Mid deflection of a strip of 6×0.8 m on two supports under 1 N/m², over `expected`.
fn strip(section: Section, [n, m]: [usize; 2], cells: Cells) -> f64 {
    let mesh = Mesh::grid([n, m], cells, |i, j| {
        [6.0 * i as f64 / n as f64, 0.8 * j as f64 / m as f64, 0.0]
    });
    let shells = mesh.shells(section, Some([1.0, 0.0, 0.0]));
    let mut system = System::new(mesh.nodes.len());
    system.add_shells(&mesh, &shells);
    for (list, shell) in mesh.lists.iter().zip(&shells) {
        let f = with(&mesh.coords(list), |c| {
            shell.varying_pressure(c, &vec![1.0; list.len()])
        });
        system.push(list, &f.unwrap());
    }
    for j in 0..=m {
        system.hold(j * (n + 1), &[0, 1, 2]);
        system.hold(j * (n + 1) + n, &[2]);
    }
    system.solve()[6 * (m / 2 * (n + 1) + n / 2) + 2]
}

#[test]
fn a_ribbed_strip_bends_as_a_t_beam() {
    let concrete = Orthotropic {
        poisson: 0.0,
        ..Orthotropic::isotropic(25e9, 0.0, 2400.0, 1e-5)
    };
    let (g, t) = (12.5e9, 0.05);
    let rib = Rib {
        width: 0.12,
        depth: 0.25,
        spacing: 0.8,
        modulus: 25e9,
        shear: g,
        density: 2400.0,
        expansion: 1e-5,
    };
    let mut floor = RibbedSlab {
        slab: ply(concrete, t, 0.0),
        ribs: [Some(rib), None],
        deck: None,
        middle: 0.0,
        ribs_above: false,
    };
    // By hand, for a width of 0.8 m, from the bottom of the rib.
    let (flange, web): (f64, f64) = (0.8 * 0.05, 0.12 * 0.25);
    let neutral = (flange * 0.275 + web * 0.125) / (flange + web);
    let inertia = 0.8 * math::powi(0.05, 3) / 12.0
        + flange * (0.275 - neutral) * (0.275 - neutral)
        + 0.12 * math::powi(0.25, 3) / 12.0
        + web * (neutral - 0.125) * (neutral - 0.125);
    // ∫(S/I)²/(G b) dz of Jourawski, by slices.
    let mut flexibility = 0.0;
    let (slices, mut first) = (6000, 0.0);
    let step = 0.3 / slices as f64;
    for i in 0..slices {
        let z = (i as f64 + 0.5) * step;
        let width = if z < 0.25 { 0.12 } else { 0.8 };
        let slice = width * (z - neutral) * step;
        let middle: f64 = first + slice / 2.0;
        flexibility += middle * middle / (inertia * inertia * g * width) * step;
        first += slice;
    }
    let exact = 5.0 * 0.8 * 1296.0 / (384.0 * 25e9 * inertia) + 0.8 * 36.0 / 8.0 * flexibility;
    for (above, middle) in [(false, 0.0), (true, 0.0), (false, -0.2)] {
        floor.ribs_above = above;
        floor.middle = middle;
        let section = floor.section().unwrap();
        for cells in CELLS {
            let e = [[16, 4], [32, 8]].map(|n| strip(section, n, cells) / exact - 1.0);
            assert!(
                largest(&e) < 7e-3 && e[1].abs() < 2e-3,
                "{above} {middle} {cells:?} {e:?}"
            );
        }
        assert!((section.mass_per_area() - 2400.0 * (flange + web) / 0.8).abs() < 1e-9);
    }
    let two = RibbedSlab {
        ribs: [
            Some(rib),
            Some(Rib {
                spacing: 0.6,
                depth: 0.2,
                ..rib
            }),
        ],
        ..floor
    };
    let solid = 0.05 + 0.25 * 0.15 + 0.2 * 0.2 - 0.2 * 0.15 * 0.2;
    assert!((two.section().unwrap().mass_per_area() - 2400.0 * solid).abs() < 1e-9);
}

#[test]
fn a_deck_joins_its_section_to_the_concrete() {
    // Steel at one height under a slab with ribs: transformed section by hand, per meter.
    let concrete = Orthotropic::isotropic(20e9, 0.0, 2400.0, 1e-5);
    let rib = Rib {
        width: 0.1,
        depth: 0.06,
        spacing: 0.2,
        modulus: 20e9,
        shear: 10e9,
        density: 2400.0,
        expansion: 1e-5,
    };
    let deck = Deck {
        area: 1.2e-3,
        inertia: 6e-7,
        depth: 0.035,
        modulus: 200e9,
        density: 7850.0,
        expansion: 1.2e-5,
    };
    let floor = RibbedSlab {
        slab: ply(concrete, 0.07, 0.0),
        ribs: [Some(rib), None],
        deck: Some(deck),
        middle: 0.0,
        ribs_above: false,
    };
    let d = floor.section().unwrap().stiffness();
    let parts: [(f64, f64, f64); 3] = [
        (20e9 * 0.07, 0.0, 20e9 * math::powi(0.07, 3) / 12.0),
        (10e9 * 0.06, -0.065, 10e9 * math::powi(0.06, 3) / 12.0),
        (200e9 * 1.2e-3, -0.07, 200e9 * 6e-7),
    ];
    let ea: f64 = parts.iter().map(|p| p.0).sum();
    let es: f64 = parts.iter().map(|p| p.0 * p.1).sum();
    let ei: f64 = parts.iter().map(|p| p.0 * p.1 * p.1 + p.2).sum();
    assert!((d.membrane[0][0] / ea - 1.0).abs() < 1e-12);
    assert!((d.coupling[0][0] / es - 1.0).abs() < 1e-12);
    assert!((d.bending[0][0] / ei - 1.0).abs() < 1e-12);
    // Ribs twist as bars: G J/(4 s), with J = 0.2086 a b³ for sides 1:0.6.
    let twist = 10e9 * math::powi(0.07, 3) / 12.0;
    let j = (d.bending[2][2] - twist) * 4.0 * 0.2 / 10e9;
    assert!((j / (0.1 * math::powi(0.06, 3)) - 0.2086).abs() < 1e-4);
    // Only the deck gets warm: free strain and curvature of the transformed section.
    let free = floor.free_strain([0.0, 0.0], 60.0).unwrap();
    // Linear from 0 at the slab to 60 K at the end of the ribs.
    let (n, m) = (10e9 * 0.06 * 1e-5 * 30.0, 240e6 * 1.2e-5 * 35.0);
    let first = -10e9 * 1e-5 * 1000.0 * (0.035 * 0.06 * 0.06 / 2.0 + math::powi(0.06, 3) / 3.0);
    let (n, m) = (n + m, first - m * 0.07);
    let det = ea * ei - es * es;
    let expected = [(ei * n - es * m) / det, (ea * m - es * n) / det];
    assert!((free.membrane[0] / expected[0] - 1.0).abs() < 1e-12);
    assert!((free.curvature[0] / expected[1] - 1.0).abs() < 1e-12);
}

#[test]
fn triangles_bend_an_orthotropic_rectangle_in_its_plane_exactly() {
    for (along, [e, nu]) in [(0.0, [11e9, 0.35]), (90.0, [0.4e9, 0.35 * 0.4 / 11.0])] {
        let section = *Laminate::centered(vec![ply(TIMBER, 0.1, along)])
            .unwrap()
            .section();
        for (a, b) in [(1.0, 1.0), (6.0, 1.0), (1.0, 5.0)] {
            let mesh = Mesh::grid([1, 1], Cells::Triangles, |i, j| {
                [a * i as f64, b * (j as f64 - 0.5), 0.0]
            });
            let shells = mesh.shells(section, Some([1.0, 0.0, 0.0]));
            // Pure bending in the plane: u = −xy, v = (x² + ν y²)/2, θ = x.
            let u: Vec<f64> = mesh
                .nodes
                .iter()
                .flat_map(|[x, y, _]| [-x * y, (x * x + nu * y * y) / 2.0, 0.0, 0.0, 0.0, *x])
                .collect();
            let f = residual(&mesh, &shells, &u);
            let energy: f64 = f.iter().zip(&u).map(|(f, u)| f * u / 2.0).sum();
            let ratio = energy / (e * 0.1 * b * b * b / 12.0 * a / 2.0);
            assert!((ratio - 1.0).abs() < 1e-9, "{along} {a} {b} {ratio}");
        }
    }
}

/// Solves for the free strains alone, with the given supports; gives the displacements.
fn heat(
    mesh: &Mesh,
    shells: &[Box<dyn ShellElement>],
    free: &FreeStrain,
    hold: impl Fn(usize, &Point) -> Vec<usize>,
) -> Vec<f64> {
    let mut system = System::new(mesh.nodes.len());
    system.add_shells(mesh, shells);
    for (list, shell) in mesh.lists.iter().zip(shells) {
        system.push(
            list,
            &with(&mesh.coords(list), |c| shell.free_strain_load(c, free)).unwrap(),
        );
    }
    for (node, p) in mesh.nodes.iter().enumerate() {
        system.hold(node, &hold(node, p));
    }
    system.solve()
}
/// Largest membrane force and moment or shear anywhere.
fn stressed(
    mesh: &Mesh,
    shells: &[Box<dyn ShellElement>],
    free: &FreeStrain,
    u: &[f64],
) -> [f64; 2] {
    let mut out = [0.0; 2];
    for (list, shell) in mesh.lists.iter().zip(shells) {
        for p in with(&mesh.coords(list), |c| {
            shell.recover_with(c, &part(u, list), free)
        })
        .unwrap()
        {
            out[0] = f64::max(out[0], largest(&p.resultants[..3]));
            out[1] = f64::max(out[1], largest(&p.resultants[3..]));
        }
    }
    out
}

#[test]
fn a_free_shell_changes_with_temperature_without_stress() {
    let panel = unsymmetric();
    let stiffness = panel.section().stiffness();
    for cells in CELLS {
        // Flat, distorted, with a temperature that changes from ply to ply.
        let mesh = Mesh::grid([5, 4], cells, |i, j| {
            let jump = 0.08 * ((3 * i + 5 * j) % 4) as f64;
            [i as f64 + jump, 0.9 * j as f64 - jump, 0.0]
        });
        let shells = mesh.shells(*panel.section(), Some([1.0, 0.0, 0.0]));
        let free = panel.free_strain(&[5.0, 20.0, 10.0, -8.0]).unwrap();
        let hold = |node: usize, _: &Point| if node == 0 { (0..6).collect() } else { vec![] };
        let u = heat(&mesh, &shells, &free, hold);
        let [n, m] = stressed(&mesh, &shells, &free, &u);
        let size = [
            stiffness.membrane[0][0] * 1e-4,
            stiffness.membrane[0][0] * 1e-4 * 0.14,
        ];
        assert!(n < 1e-8 * size[0] && m < 1e-8 * size[1], "{cells:?}");
        // Warped and heated evenly: it only gets larger.
        let mesh = Mesh::grid([5, 4], cells, |i, j| {
            [i as f64, 0.9 * j as f64, 0.2 * ((i * j) % 3) as f64]
        });
        let solid = Laminate::centered(vec![ply(
            Orthotropic::isotropic(3e10, 0.2, 0.0, 1e-5),
            0.2,
            0.0,
        )])
        .unwrap();
        let shells = mesh.shells(*solid.section(), Some([1.0, 0.0, 0.0]));
        let free = FreeStrain::homogeneous(1e-5, 0.2, [30.0, 30.0]).unwrap();
        let u = heat(&mesh, &shells, &free, hold);
        let [n, m] = stressed(&mesh, &shells, &free, &u);
        let size = 6e9 * 3e-4;
        assert!(n < 1e-9 * size && m < 1e-9 * size, "{cells:?} {n} {m}");
        for (node, p) in mesh.nodes.iter().enumerate() {
            for axis in 0..3 {
                let moved = 3e-4 * (p[axis] - mesh.nodes[0][axis]);
                assert!((u[6 * node + axis] - moved).abs() < 1e-12);
            }
        }
    }
}

#[test]
fn two_metals_bend_with_the_curvature_of_timoshenko() {
    // S. Timoshenko (1925): 6 (α2 − α1) ΔT (1 + m)² / {h [3 (1 + m)² + (1 + m n)(m² + 1/(m n))]}
    // with m = t1/t2 and n = E1/E2, for a narrow strip.
    let metal = |e, expansion| Orthotropic::isotropic(e, 0.0, 0.0, expansion);
    let (t1, t2, e1, e2) = (0.002, 0.003, 200e9, 100e9);
    let strip = Laminate::centered(vec![
        ply(metal(e1, 1.1e-5), t1, 0.0),
        ply(metal(e2, 1.9e-5), t2, 0.0),
    ])
    .unwrap();
    let free = strip.free_strain(&[50.0; 3]).unwrap();
    let (m, n) = (t1 / t2, e1 / e2);
    let one = (1.0 + m) * (1.0 + m);
    let exact = 6.0 * 0.8e-5 * 50.0 * one
        / ((t1 + t2) * (3.0 * one + (1.0 + m * n) * (m * m + 1.0 / (m * n))));
    assert!(
        (free.curvature[0] / exact - 1.0).abs() < 1e-12,
        "{free:?} {exact}"
    );
    // The stresses of the free strip have no resultant, but they are not zero.
    let stresses = strip.stresses(&[0.0; 8], &[50.0; 3]).unwrap();
    assert!(largest(&stresses[2].normal) > 1e6);
}

#[test]
fn a_held_plate_takes_the_moments_of_the_gradient_and_buckles_when_heated() {
    let (e, nu, t) = (3e10, 0.2, 0.1);
    let concrete = Orthotropic::isotropic(e, nu, 0.0, 1e-5);
    let section = *Laminate::centered(vec![ply(concrete, t, 0.0)])
        .unwrap()
        .section();
    let d = e * t * t * t / 12.0 / (1.0 - nu * nu);
    for cells in CELLS {
        let mesh = Mesh::grid([8, 8], cells, |i, j| [0.5 * i as f64, 0.5 * j as f64, 0.0]);
        let shells = mesh.shells(section, Some([1.0, 0.0, 0.0]));
        let border = |p: &Point| p[..2].iter().any(|x| *x == 0.0 || *x == 4.0);
        let free = FreeStrain::homogeneous(1e-5, t, [-10.0, 10.0]).unwrap();
        let u = heat(&mesh, &shells, &free, |_, p| {
            if border(p) {
                (0..6).collect()
            } else {
                vec![]
            }
        });
        assert!(largest(&u) < 1e-15);
        let moment = -d * (1.0 + nu) * 1e-5 * 20.0 / t;
        for (list, shell) in mesh.lists.iter().zip(&shells) {
            for p in with(&mesh.coords(list), |c| {
                shell.recover_with(c, &part(&u, list), &free)
            })
            .unwrap()
            {
                assert!(
                    (p.resultants[3] / moment - 1.0).abs() < 1e-9
                        && (p.resultants[4] / moment - 1.0).abs() < 1e-9
                );
            }
        }
        // Edges that turn but do not move: N = −E t α ΔT/(1 − ν) both ways, and it buckles at
        // 2 D π²/b² less the effect of shear.
        let k = 2.0 * PI * PI / 16.0;
        let shear = 5.0 / 6.0 * e / 2.4 * t;
        let rise = d * k / (1.0 + d * k / shear) * (1.0 - nu) / (e * t * 1e-5);
        let modes = |factor: f64| {
            let free = FreeStrain::homogeneous(1e-5, t, [factor * rise; 2]).unwrap();
            let mut system = System::new(mesh.nodes.len());
            system.add_shells(&mesh, &shells);
            for (list, shell) in mesh.lists.iter().zip(&shells) {
                let zero = vec![0.0; 6 * list.len()];
                let kg = with(&mesh.coords(list), |c| {
                    shell.geometric_stiffness_with(c, &zero, &free)
                })
                .unwrap();
                system.add_matrix(list, &kg);
            }
            for (node, p) in mesh.nodes.iter().enumerate() {
                system.hold(node, &[0, 1, 5]);
                if border(p) {
                    system.hold(node, &[2]);
                }
                if p[0] == 0.0 || p[0] == 4.0 {
                    system.hold(node, &[3]);
                }
                if p[1] == 0.0 || p[1] == 4.0 {
                    system.hold(node, &[4]);
                }
            }
            system.factor().negative()
        };
        assert_eq!(modes(0.97), 0, "{cells:?}");
        assert_eq!(modes(1.05), 1, "{cells:?}");
    }
}

#[test]
fn orthotropic_plates_converge_to_the_series_of_navier() {
    let crossed = Laminate::centered(vec![
        ply(TIMBER, 0.04, 0.0),
        ply(TIMBER, 0.03, 90.0),
        ply(TIMBER, 0.04, 0.0),
    ])
    .unwrap();
    let thin = Laminate::centered(vec![ply(TIMBER, 0.01, 0.0)]).unwrap();
    for panel in [&crossed, &thin] {
        let size = [4.0, 3.0];
        let exact = navier(&panel.section().stiffness(), size);
        for cells in CELLS {
            for jump in [0.0, 0.15] {
                let errors = [8, 16].map(|n| {
                    let found = plate(*panel.section(), size, n, cells, jump);
                    [0, 1, 2].map(|i| found[i] / exact[i] - 1.0)
                });
                assert!(largest(&errors[0]) < 0.036, "{cells:?} {jump} {errors:?}");
                assert!(largest(&errors[1]) < 0.015, "{cells:?} {jump} {errors:?}");
            }
        }
    }
}

#[test]
fn the_mass_of_an_eccentric_section_moves_with_it() {
    // Kinetic energy of a rigid motion, by hand from ρ of each ply and its height.
    let panel = unsymmetric();
    let [timber, mortar] = [420.0, 2300.0];
    let layers = [(timber, -0.03, 0.05), (mortar, 0.05, 0.11)];
    let sum = |g: &dyn Fn(f64) -> f64| -> f64 {
        layers
            .iter()
            .map(|(rho, from, to)| rho * (g(*to) - g(*from)))
            .sum()
    };
    let total = sum(&|z| z);
    let first = sum(&|z| z * z / 2.0);
    let second = sum(&|z| z * z * z / 3.0);
    for shape in [
        vec![
            [-1.0, -1.0, 0.0],
            [1.0, -1.0, 0.0],
            [1.0, 1.0, 0.0],
            [-1.0, 1.0, 0.0],
        ],
        vec![[-1.0, -1.0, 0.0], [2.0, -1.0, 0.0], [-1.0, 2.0, 0.0]],
    ] {
        let mesh = Mesh {
            lists: vec![(0..shape.len()).collect()],
            nodes: shape,
        };
        let shell = &mesh.shells(*panel.section(), Some([1.0, 0.0, 0.0]))[0];
        let mass = with(&mesh.nodes, |c| shell.mass(c, MassKind::Consistent));
        let mass = mass.unwrap().unwrap();
        // It moves along x at 2 m/s and turns about y at 3 rad/s: x speed 2 + 3z, z speed −3x.
        let v: Vec<f64> = mesh
            .nodes
            .iter()
            .flat_map(|p| [2.0, 0.0, -3.0 * p[0], 0.0, 3.0, 0.0])
            .collect();
        let rows = mass.values().chunks_exact(v.len());
        let twice: f64 = rows
            .zip(&v)
            .map(|(row, v_i)| v_i * row.iter().zip(&v).map(|(m, v)| m * v).sum::<f64>())
            .sum();
        // ∫x² dA is 4/3 in the square of 4 m² and 9/4 in the triangle of 4.5 m².
        let (area, moment) = if mesh.nodes.len() == 4 {
            (4.0, 4.0 / 3.0)
        } else {
            (4.5, 2.25)
        };
        let exact = area * (4.0 * total + 12.0 * first + 9.0 * second) + 9.0 * total * moment;
        assert!((twice / exact - 1.0).abs() < 1e-12, "{twice} {exact}");
    }
}

#[test]
fn bad_sections_are_rejected() {
    let good = unsymmetric().section().stiffness();
    let code = |change: &dyn Fn(&mut Stiffness), mass: AreaMass| {
        let mut s = good;
        change(&mut s);
        Section::from_stiffness(&s, mass).map_or_else(|e| e.code, |_| "")
    };
    let light = AreaMass::default();
    assert_eq!(code(&|_| {}, light), "");
    assert_eq!(code(&|s| s.membrane[0][1] *= 1.1, light), "ENG-E-0010");
    assert_eq!(code(&|s| s.coupling[0][1] += 1e6, light), "ENG-E-0010");
    // So far from the nodes that the bending about the centroid would be negative.
    assert_eq!(code(&|s| s.coupling[0][0] *= 5.0, light), "ENG-E-0010");
    assert_eq!(code(&|s| s.shear[1][1] = 0.0, light), "ENG-E-0010");
    assert_eq!(code(&|s| s.bending[2][2] = f64::NAN, light), "ENG-E-0008");
    let odd = AreaMass {
        total: 1.0,
        first_moment: 1.0,
        second_moment: 0.5,
    };
    assert_eq!(code(&|_| {}, odd), "ENG-E-0010");

    let one = |material, thickness| {
        Laminate::centered(vec![ply(material, thickness, 0.0)]).map_or_else(|e| e.code, |_| "")
    };
    assert_eq!(one(TIMBER, 0.1), "");
    assert_eq!(one(TIMBER, 0.0), "ENG-E-0010");
    assert_eq!(one(TIMBER, f64::INFINITY), "ENG-E-0008");
    // ν21 given as ν12: the material would create energy.
    assert_eq!(
        one(
            Orthotropic {
                modulus: [0.4e9, 11e9],
                ..TIMBER
            },
            0.1
        ),
        "ENG-E-0010"
    );
    assert_eq!(
        one(
            Orthotropic {
                transverse_shear: [0.69e9, 0.0],
                ..TIMBER
            },
            0.1
        ),
        "ENG-E-0010"
    );
    assert_eq!(Laminate::centered(vec![]).unwrap_err().code, "ENG-E-0010");
    let panel = unsymmetric();
    assert_eq!(panel.free_strain(&[1.0; 3]).unwrap_err().code, "ENG-E-0010");
    assert_eq!(
        panel.stresses(&[0.0; 8], &[1.0; 5]).unwrap_err().code,
        "ENG-E-0010"
    );
    let rib = Rib {
        width: 0.3,
        depth: 0.2,
        spacing: 0.2,
        modulus: 2e10,
        shear: 8e9,
        density: 0.0,
        expansion: 0.0,
    };
    let deck = Deck {
        area: 1e-3,
        inertia: 0.0,
        depth: 0.05,
        modulus: 2e11,
        density: 0.0,
        expansion: 0.0,
    };
    let slab = ply(Orthotropic::isotropic(2e10, 0.2, 0.0, 0.0), 0.1, 0.0);
    let floor = RibbedSlab {
        slab,
        ribs: [Some(rib), None],
        deck: None,
        middle: 0.0,
        ribs_above: false,
    };
    assert_eq!(floor.section().unwrap_err().code, "ENG-E-0010");
    // A deck without ribs hangs from nothing.
    let hanging = RibbedSlab {
        ribs: [None, None],
        deck: Some(deck),
        ..floor
    };
    assert_eq!(hanging.section().unwrap_err().code, "ENG-E-0010");
}
