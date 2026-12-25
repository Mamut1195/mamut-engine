//! Loads that change inside an element or act on its sides.
mod support;

use engine_contracts::MemberLoad;
use engine_elements_shell::{Shell, ShellElement, Triangle};
use support::*;

const E: f64 = 3e10;
const T: f64 = 0.2;

fn elements() -> [(Box<dyn ShellElement>, Vec<Point>); 4] {
    let quad = || Box::new(Shell::new(E, 0.2, T, 0.0, None).unwrap());
    let triangle = || Triangle::new(E, 0.2, T, 0.0, None).unwrap();
    let nodes = [
        [0.1, 0.0, 0.3],
        [2.1, 0.2, -0.1],
        [1.9, 1.6, 0.5],
        [0.3, 1.4, 0.7],
    ];
    // The first one is warped.
    let flat = [
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 1.0],
        [1.8, 1.5, 0.9],
        [-0.2, 1.1, -0.1],
    ];
    [
        (quad(), nodes.to_vec()),
        (quad(), flat.to_vec()),
        (Box::new(triangle()), nodes[..3].to_vec()),
        (
            Box::new(triangle().beside_quads([true, false, false])),
            nodes[1..].to_vec(),
        ),
    ]
}

/// Force and moment about the origin of nodal loads.
fn resultant(f: &[f64], coords: &[Point]) -> [f64; 6] {
    let mut out = [0.0; 6];
    for (f, x) in f.chunks_exact(6).zip(coords) {
        for k in 0..3 {
            let (a, b) = ((k + 1) % 3, (k + 2) % 3);
            out[k] += f[k];
            out[3 + k] += f[3 + k] + x[a] * f[b] - x[b] * f[a];
        }
    }
    out
}

#[test]
fn varying_loads_keep_their_resultant_and_become_the_constant_ones() {
    for (element, coords) in elements() {
        with(&coords, |c| {
            let even = [3.0, -5.0, 7.0];
            let same = element.varying_load(c, &vec![even; coords.len()]).unwrap();
            let load = MemberLoad::Surface {
                force_per_area: even,
            };
            let known = element.load_vector(c, &load).unwrap();
            let size = largest(&known);
            assert!(same
                .iter()
                .zip(&known)
                .all(|(a, b)| (a - b).abs() < 1e-14 * size));
            // Water with its surface over the element: the pressure of `Pressure`, which is
            // linear, given at the nodes.
            let depth: Vec<f64> = coords.iter().map(|p| 1e4 * (2.0 - p[2])).collect();
            let found = element.varying_pressure(c, &depth).unwrap();
            let water = MemberLoad::Pressure {
                level: 2.0,
                at_level: 0.0,
                gradient: 1e4,
            };
            let known = element.load_vector(c, &water).unwrap();
            // A warped element is flat for the water, but its nodes are not on that plane.
            let limit = if coords.len() == 4 { 0.05 } else { 1e-13 };
            let size = largest(&known);
            assert!(found
                .iter()
                .zip(&known)
                .all(|(a, b)| (a - b).abs() < limit * size));
            // The matrix ∫NᵢNⱼ is symmetric and positive.
            let n = coords.len();
            let unit = |j: usize| {
                let mut p = vec![0.0; n];
                p[j] = 1.0;
                let f = element.varying_pressure(c, &p).unwrap();
                let z = element.axes(c).unwrap()[2];
                (0..n)
                    .map(|i| (0..3).map(|k| f[6 * i + k] * z[k]).sum())
                    .collect::<Vec<f64>>()
            };
            let rows: Vec<_> = (0..n).map(unit).collect();
            for (i, row) in rows.iter().enumerate() {
                for (value, other) in row.iter().zip(&rows) {
                    assert!((value - other[i]).abs() < 1e-14 && *value > 0.0);
                }
            }
        });
    }
}

#[test]
fn side_loads_keep_their_force_and_moment_on_any_side() {
    let (a, b) = ([2e3, -1e3, 4e3], [-5e3, 3e3, 1e3]);
    for (element, coords) in elements() {
        for side in 0..coords.len() {
            let (from, to) = (coords[side], coords[(side + 1) % coords.len()]);
            let f = with(&coords, |c| element.edge_load(c, side, [a, b])).unwrap();
            let length = support::length(from, to);
            // Three Gauss points are exact for the moment of a linear load.
            let mut point = vec![0.0; 6];
            for (x, weight) in [
                (0.112_701_665_379_258_3, 5.0 / 18.0),
                (0.5, 8.0 / 18.0),
                (0.887_298_334_620_741_7, 5.0 / 18.0),
            ] {
                let at = |p: Point, q: Point, k: usize| (1.0 - x) * p[k] + x * q[k];
                let force: Vec<f64> = (0..3)
                    .map(|k| weight * length * at(a, b, k))
                    .chain([0.0; 3])
                    .collect();
                let here = [at(from, to, 0), at(from, to, 1), at(from, to, 2)];
                for (sum, v) in point.iter_mut().zip(resultant(&force, &[here])) {
                    *sum += v;
                }
            }
            let found = resultant(&f, &coords);
            assert!(
                found
                    .iter()
                    .zip(&point)
                    .all(|(a, b)| (a - b).abs() < 1e-11 * 1e4),
                "{found:?} {point:?}"
            );
        }
        let missing = with(&coords, |c| element.edge_load(c, coords.len(), [a, b]));
        assert_eq!(missing.unwrap_err().code, "ENG-E-0010");
        let few = with(&coords, |c| element.varying_pressure(c, &[1.0; 2]));
        assert_eq!(few.unwrap_err().code, "ENG-E-0010");
        let bad = with(&coords, |c| {
            element.varying_pressure(c, &vec![f64::NAN; coords.len()])
        });
        assert_eq!(bad.unwrap_err().code, "ENG-E-0008");
    }
}

/// Panel of 4×2 m in the plane xz, pulled along x at its right side by a load that goes from
/// `low` to `high`; the left side takes the opposite. Largest error of Nx along the middle line
/// of the elements next to the load, over the mean.
fn pulled(cells: Cells, n: usize, [low, high]: [f64; 2]) -> f64 {
    let mesh = Mesh::grid([2 * n, n], cells, |i, j| {
        [2.0 * i as f64 / n as f64, 0.0, 2.0 * j as f64 / n as f64]
    });
    let shells = mesh.shells(
        *Shell::new(E, 0.0, T, 0.0, None).unwrap().section(),
        Some([1.0, 0.0, 0.0]),
    );
    let mut system = System::new(mesh.nodes.len());
    system.add_shells(&mesh, &shells);
    for (list, shell) in mesh.lists.iter().zip(&shells) {
        for side in 0..list.len() {
            let ends = [list[side], list[(side + 1) % list.len()]].map(|n| mesh.nodes[n]);
            for (x, sign) in [(0.0, -1.0), (4.0, 1.0)] {
                if ends.iter().all(|p| p[0] == x) {
                    let q = ends.map(|p| [sign * (low + (high - low) * p[2] / 2.0), 0.0, 0.0]);
                    system.push(
                        list,
                        &with(&mesh.coords(list), |c| shell.edge_load(c, side, q)).unwrap(),
                    );
                }
            }
        }
    }
    system.hold(0, &[0, 1, 2]);
    system.hold(2 * n, &[1, 2]);
    system.hold(n * (2 * n + 1), &[1]);
    let u = system.solve();
    let mut worst: f64 = 0.0;
    for (list, shell) in mesh.lists.iter().zip(&shells) {
        let coords = mesh.coords(list);
        let r = with(&coords, |c| shell.recover_surface(c, &part(&u, list))).unwrap();
        let z = coords.iter().map(|p| p[2]).sum::<f64>() / list.len() as f64;
        // Linear Nx along z is the exact solution, a beam in tension and pure bending.
        let exact = low + (high - low) * z / 2.0;
        worst = worst.max((r[0].resultants[0] - exact).abs() / (low + high) * 2.0);
    }
    worst
}

#[test]
fn loads_across_a_side_leave_the_exact_stress_next_to_it() {
    for cells in CELLS {
        let even = pulled(cells, 4, [1e5, 1e5]);
        assert!(even < 1e-9, "{cells:?} {even}");
        let bent = [2, 4, 8].map(|n| pulled(cells, n, [-1e5, 3e5]));
        if cells == Cells::Quads {
            assert!(largest(&bent) < 1e-9, "{bent:?}");
        } else {
            // Triangles only have a mean force: it nears a linear one with the mesh.
            assert!(bent[0] < 0.2 && bent[1] < 0.55 * bent[0] && bent[2] < 0.55 * bent[1]);
        }
    }
}
