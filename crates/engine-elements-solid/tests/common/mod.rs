//! Meshes and small helpers shared by the tests.
#![allow(dead_code)]
use engine_core::math;
use engine_elements_solid::*;
use std::collections::BTreeMap;
use std::sync::Arc;

pub const PI: f64 = std::f64::consts::PI;

/// `nx × ny` cells of the unit square taken to space by `map`. Middle nodes also go through
/// `map`, so curved sides are curved. Cells left out by `keep` (by their center) are holes.
pub fn grid_where(
    cell: Cell,
    [nx, ny]: [usize; 2],
    map: impl Fn(f64, f64) -> [f64; 2],
    keep: impl Fn(f64, f64) -> Option<usize>,
) -> (Vec<[f64; 3]>, Vec<MeshCell>) {
    let mut nodes = Vec::new();
    let mut found = BTreeMap::new();
    let mut cells = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let center = map((i as f64 + 0.5) / nx as f64, (j as f64 + 0.5) / ny as f64);
            let Some(material) = keep(center[0], center[1]) else {
                continue;
            };
            let mut add = |local: &[[usize; 2]]| {
                let ids = local
                    .iter()
                    .map(|&[a, b]| {
                        let (p, q) = (2 * i + a, 2 * j + b);
                        *found.entry((q, p)).or_insert_with(|| {
                            let [x, y] =
                                map(p as f64 / (2 * nx) as f64, q as f64 / (2 * ny) as f64);
                            nodes.push([x, y, 0.0]);
                            nodes.len() - 1
                        })
                    })
                    .collect();
                cells.push(MeshCell {
                    cell,
                    nodes: ids,
                    material,
                });
            };
            match cell {
                Cell::Quad4 => add(&[[0, 0], [2, 0], [2, 2], [0, 2]]),
                Cell::Quad8 | Cell::Quad8Reduced => add(&[
                    [0, 0],
                    [2, 0],
                    [2, 2],
                    [0, 2],
                    [1, 0],
                    [2, 1],
                    [1, 2],
                    [0, 1],
                ]),
                _ if (i + j) % 2 == 0 => {
                    add(&[[0, 0], [2, 0], [2, 2], [1, 0], [2, 1], [1, 1]]);
                    add(&[[0, 0], [2, 2], [0, 2], [1, 1], [1, 2], [0, 1]]);
                }
                _ => {
                    add(&[[0, 0], [2, 0], [0, 2], [1, 0], [1, 1], [0, 1]]);
                    add(&[[2, 0], [2, 2], [0, 2], [2, 1], [1, 2], [1, 1]]);
                }
            }
        }
    }
    (nodes, cells)
}
pub fn grid(
    cell: Cell,
    n: [usize; 2],
    map: impl Fn(f64, f64) -> [f64; 2],
) -> (Vec<[f64; 3]>, Vec<MeshCell>) {
    grid_where(cell, n, map, |_, _| Some(0))
}
pub fn mesh(domain: Domain, (nodes, cells): (Vec<[f64; 3]>, Vec<MeshCell>)) -> Mesh {
    Mesh::new(domain, nodes, cells).unwrap()
}
/// Puts every middle node halfway between its corners.
pub fn straighten(nodes: &mut [[f64; 3]], cells: &[MeshCell]) {
    for c in cells {
        for face in c.cell.faces() {
            if let [a, b, m] = **face {
                let (a, b) = (nodes[c.nodes[a]], nodes[c.nodes[b]]);
                nodes[c.nodes[m]] = std::array::from_fn(|k| 0.5 * (a[k] + b[k]));
            }
        }
    }
}
pub fn elastic(e: f64, nu: f64) -> SolidMaterial {
    SolidMaterial::new(Arc::new(Elastic::isotropic(e, nu).unwrap()), 0.0, 0.0).unwrap()
}
pub fn hold(node: usize, axis: usize, displacement: f64) -> Support {
    Support {
        node,
        axis,
        displacement,
    }
}
pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}
pub fn solve(problem: &SolidProblem, loads: &SolidLoads) -> SolidState {
    let done = problem
        .advance(&problem.initial_state(), loads, &Default::default())
        .unwrap();
    assert!(done.is_complete());
    done.state
}
/// Smooth stress at the node closest to a position.
pub fn stress_at(problem: &SolidProblem, state: &SolidState, at: [f64; 3]) -> Voigt {
    let smooth = problem.smooth(state);
    let node = node_at(problem.mesh(), at);
    for (c, s) in problem.mesh().cells().iter().zip(&smooth.nodal) {
        if let Some(k) = c.nodes.iter().position(|&n| n == node) {
            return s[k];
        }
    }
    panic!("no node at {at:?}")
}
pub fn node_at(mesh: &Mesh, at: [f64; 3]) -> usize {
    let distance =
        |x: &[f64; 3]| math::hypot(math::hypot(x[0] - at[0], x[1] - at[1]), x[2] - at[2]);
    (0..mesh.nodes().len())
        .min_by(|&a, &b| distance(&mesh.nodes()[a]).total_cmp(&distance(&mesh.nodes()[b])))
        .unwrap()
}
/// Relative error of the stresses in the L2 norm over the integration points.
pub fn stress_error(
    problem: &SolidProblem,
    state: &SolidState,
    exact: impl Fn([f64; 3]) -> Voigt,
) -> f64 {
    let (mut error, mut size) = (0.0, 0.0);
    for (e, points) in problem.elements().iter().zip(&state.points) {
        for ((x, v), p) in e.points().zip(points) {
            let s = exact(x);
            for (found, s) in p.stress.iter().zip(s) {
                error += (found - s) * (found - s) * v;
                size += s * s * v;
            }
        }
    }
    math::sqrt(error / size)
}
