//! Patch tests, closed forms, and comparison with the four-node shell, alone and mixed.
use engine_contracts::{Element, ElementCtx, ElementParams, MassKind, MemberLoad, SurfaceElement};
use engine_core::math;
use engine_core::Dim;
use engine_elements_shell::{Shell, Triangle};
use engine_linalg::{LinAlgBackend, ReferenceBackend, SparseMatrix, SymMatrix, Triplet};
use std::f64::consts::PI;

type Point = [f64; 3];

#[derive(Clone, Copy, Debug)]
struct Plate {
    e: f64,
    nu: f64,
    t: f64,
}

impl Plate {
    fn triangle(self, axis: Option<Point>) -> Triangle {
        Triangle::new(self.e, self.nu, self.t, 2400.0, axis).unwrap()
    }
    fn quad(self, axis: Option<Point>) -> Shell {
        Shell::new(self.e, self.nu, self.t, 2400.0, axis).unwrap()
    }
    /// E t/(1 − ν²).
    fn membrane(self) -> f64 {
        self.e * self.t / (1.0 - self.nu * self.nu)
    }
    fn bending(self) -> f64 {
        self.membrane() * self.t * self.t / 12.0
    }
    fn g(self) -> f64 {
        self.e / 2.0 / (1.0 + self.nu)
    }
    fn shear(self) -> f64 {
        5.0 / 6.0 * self.g() * self.t
    }
}

fn with<R>(coords: &[Point], f: impl FnOnce(&ElementCtx<'_>) -> R) -> R {
    f(&ElementCtx {
        dim: Dim::D3,
        coords,
        params: &ElementParams::default(),
    })
}
fn largest(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |m, v| m.max(v.abs()))
}
fn stiffness(s: &dyn Element, coords: &[Point]) -> Vec<f64> {
    let zero = vec![0.0; 6 * coords.len()];
    let k = with(coords, |c| s.respond(c, &zero, &[]).unwrap().tangent);
    k.values().to_vec()
}
/// Row vectors of an oblique orthonormal base: (2,1,2)/3, (1,2,-2)/3, and (-2,2,1)/3.
fn turn(v: Point) -> Point {
    let axes = [[2.0, 1.0, 2.0], [1.0, 2.0, -2.0], [-2.0, 2.0, 1.0]];
    std::array::from_fn(|i| (0..3).map(|k| v[k] * axes[k][i]).sum::<f64>() / 3.0)
}

/// How the cells of a grid are made.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cells {
    Quads,
    /// Two triangles each, with every diagonal in the same direction.
    Parallel,
    /// Two triangles each, with the diagonals in alternate directions.
    Alternate,
    /// Quads and pairs of triangles like a chessboard.
    Mixed,
}

struct Part {
    nodes: Vec<usize>,
    element: Box<dyn SurfaceElement>,
}

/// A small finite element model.
struct Model {
    nodes: Vec<Point>,
    parts: Vec<Part>,
    held: Vec<bool>,
    load: Vec<f64>,
}

impl Model {
    /// Shells over lists of three or four nodes.
    fn new(plate: Plate, nodes: Vec<Point>, lists: &[Vec<usize>], axis: Option<Point>) -> Self {
        let quads: Vec<_> = lists.iter().filter(|l| l.len() == 4).collect();
        let part = |list: &Vec<usize>| {
            let element: Box<dyn SurfaceElement> = if list.len() == 4 {
                Box::new(plate.quad(axis))
            } else {
                let beside = std::array::from_fn(|k| {
                    let side = [list[k], list[(k + 1) % 3]];
                    quads.iter().any(|q| side.iter().all(|n| q.contains(n)))
                });
                Box::new(plate.triangle(axis).beside_quads(beside))
            };
            Part {
                nodes: list.clone(),
                element,
            }
        };
        Self {
            parts: lists.iter().map(part).collect(),
            held: vec![false; 6 * nodes.len()],
            load: vec![0.0; 6 * nodes.len()],
            nodes,
        }
    }

    /// Grid of `n`×`m` cells whose nodes are at `place(i, j)`.
    fn grid(
        plate: Plate,
        [n, m]: [usize; 2],
        cells: Cells,
        axis: Option<Point>,
        place: impl Fn(usize, usize) -> Point,
    ) -> Self {
        let nodes = (0..=m).flat_map(|j| (0..=n).map(move |i| (i, j)));
        let nodes = nodes.map(|(i, j)| place(i, j)).collect();
        let mut lists = Vec::new();
        for j in 0..m {
            for i in 0..n {
                let a = j * (n + 1) + i;
                let [b, d, c] = [a + 1, a + n + 1, a + n + 2];
                let odd = (i + j) % 2 == 1;
                if cells == Cells::Quads || cells == Cells::Mixed && odd {
                    lists.push(vec![a, b, c, d]);
                } else if cells == Cells::Alternate && odd {
                    lists.extend([vec![a, b, d], vec![b, c, d]]);
                } else {
                    lists.extend([vec![a, b, c], vec![a, c, d]]);
                }
            }
        }
        Self::new(plate, nodes, &lists, axis)
    }

    fn coords(&self, part: &Part) -> Vec<Point> {
        part.nodes.iter().map(|n| self.nodes[*n]).collect()
    }
    fn hold(&mut self, node: usize, dofs: &[usize]) {
        for dof in dofs {
            self.held[6 * node + dof] = true;
        }
    }
    fn press(&mut self, force_per_area: Point) {
        let load = MemberLoad::Surface { force_per_area };
        let mut total = std::mem::take(&mut self.load);
        for part in &self.parts {
            let f = with(&self.coords(part), |c| part.element.load_vector(c, &load)).unwrap();
            for (at, f) in dofs(part).zip(f) {
                total[at] += f;
            }
        }
        self.load = total;
    }
    fn factor(&self) -> impl Fn(&[f64]) -> Vec<f64> + '_ {
        let mut free = vec![usize::MAX; self.held.len()];
        let mut count = 0;
        for (place, _) in free.iter_mut().zip(&self.held).filter(|(_, held)| !**held) {
            *place = count;
            count += 1;
        }
        let mut entries = Vec::new();
        for part in &self.parts {
            let k = stiffness(part.element.as_ref(), &self.coords(part));
            let size = 6 * part.nodes.len();
            for (i, row) in dofs(part).enumerate() {
                for (j, col) in dofs(part).enumerate() {
                    let (row, col, value) = (free[row], free[col], k[size * i + j]);
                    if row < count && col <= row {
                        entries.push(Triplet { row, col, value });
                    }
                }
            }
        }
        let lower = SparseMatrix::from_triplets(count, count, &entries).unwrap();
        let k = SymMatrix::from_lower(lower).unwrap();
        let factor = ReferenceBackend.factorize(&k).unwrap();
        move |f| {
            let f: Vec<f64> = (0..f.len())
                .filter(|i| !self.held[*i])
                .map(|i| f[i])
                .collect();
            let mut b = engine_linalg::DMat::new(count, 1, f).unwrap();
            factor.solve_in_place(&mut b).unwrap();
            let at = |i: &usize| b.values().get(*i).copied().unwrap_or(0.0);
            free.iter().map(at).collect()
        }
    }
    fn solve(&self) -> Vec<f64> {
        self.factor()(&self.load)
    }
    /// Nodal forces that the elements need for these displacements.
    fn residual(&self, u: &[f64]) -> Vec<f64> {
        let mut out = vec![0.0; u.len()];
        for part in &self.parts {
            let own: Vec<f64> = dofs(part).map(|i| u[i]).collect();
            let f = with(&self.coords(part), |c| part.element.respond(c, &own, &[])).unwrap();
            for (at, f) in dofs(part).zip(f.internal_force) {
                out[at] += f;
            }
        }
        out
    }
    /// Center and corners of a part.
    fn resultants(&self, part: &Part, u: &[f64]) -> Vec<[f64; 8]> {
        let own: Vec<f64> = dofs(part).map(|i| u[i]).collect();
        let points = with(&self.coords(part), |c| {
            part.element.recover_surface(c, &own)
        });
        points.unwrap().iter().map(|p| p.resultants).collect()
    }
    /// Mean of the parts around a node.
    fn at_node(&self, node: usize, u: &[f64]) -> [f64; 8] {
        let mut sum = [0.0; 8];
        let mut count = 0.0;
        for part in &self.parts {
            if let Some(i) = part.nodes.iter().position(|n| *n == node) {
                count += 1.0;
                for (sum, v) in sum.iter_mut().zip(self.resultants(part, u)[i + 1]) {
                    *sum += v;
                }
            }
        }
        sum.map(|v| v / count)
    }
}

fn dofs(part: &Part) -> impl Iterator<Item = usize> + '_ {
    part.nodes.iter().flat_map(|n| 6 * n..6 * n + 6)
}

/// The distorted patch of the four-node shell: a rectangle with four nodes inside.
const PATCH: [[f64; 2]; 8] = [
    [0.0, 0.0],
    [0.24, 0.0],
    [0.24, 0.12],
    [0.0, 0.12],
    [0.04, 0.02],
    [0.18, 0.03],
    [0.16, 0.08],
    [0.08, 0.08],
];
const RING: [[usize; 4]; 5] = [
    [0, 1, 5, 4],
    [1, 2, 6, 5],
    [2, 3, 7, 6],
    [3, 0, 4, 7],
    [4, 5, 6, 7],
];

/// The patch in the oblique plane, with some of its cells made of two triangles.
fn patch(plate: Plate, split: [bool; 5]) -> Model {
    let mut lists = Vec::new();
    for (i, ([a, b, c, d], split)) in RING.into_iter().zip(split).enumerate() {
        if !split {
            lists.push(vec![a, b, c, d]);
        } else if i % 2 == 0 {
            lists.extend([vec![a, b, c], vec![d, a, c]]);
        } else {
            lists.extend([vec![b, d, a], vec![c, d, b]]);
        }
    }
    let nodes = PATCH.map(|[x, y]| turn([x, y, 0.0])).to_vec();
    Model::new(plate, nodes, &lists, Some(turn([1.0, 0.0, 0.0])))
}
const PATCHES: [[bool; 5]; 4] = [
    [true; 5],
    [true, false, true, false, false],
    [false, false, false, false, true],
    [true, true, true, true, false],
];

/// Displacements of the patch from local `[u, v, w, θx, θy, θz]`.
fn field(f: impl Fn(f64, f64) -> [f64; 6]) -> Vec<f64> {
    let node = |[x, y]: [f64; 2]| {
        let [u, v, w, rx, ry, rz] = f(x, y);
        [turn([u, v, w]), turn([rx, ry, rz])].concat()
    };
    PATCH.into_iter().flat_map(node).collect()
}

#[test]
fn distorted_patches_keep_constant_strain_and_curvature_beside_quads_too() {
    let a = 1e-3;
    for (nu, t) in [(0.25, 0.01), (0.4, 0.1), (0.0, 1e-4)] {
        let plate = Plate { e: 1e6, nu, t };
        let shape = [1.0 + 2.0 * nu, 2.0 + nu, 1.5 * (1.0 - nu)];
        let (n, m) = (a * plate.membrane(), a * plate.bending());
        // Strains (a, 2a, 3a), and curvatures from w = a(x²+xy+2y²)/2, θx = w,y, θy = −w,x.
        let stretch = field(|x, y| {
            let s = a * (x + y);
            [s, 2.0 * s, 0.0, 0.0, 0.0, a / 2.0]
        });
        let bend = field(|x, y| {
            let w = a * (x * x + x * y + 2.0 * y * y) / 2.0;
            [
                0.0,
                0.0,
                w,
                a * (x / 2.0 + 2.0 * y),
                -a * (x + y / 2.0),
                0.0,
            ]
        });
        let twist = -m * (1.0 - nu) / 2.0;
        let cases = [
            (
                [n * shape[0], n * shape[1], n * shape[2], 0.0, 0.0, 0.0],
                stretch,
            ),
            ([0.0, 0.0, 0.0, -m * shape[0], -m * shape[1], twist], bend),
        ];
        for split in PATCHES {
            let model = patch(plate, split);
            for (expected, u) in &cases {
                // The two groups of resultants have different sizes.
                let size = largest(expected).max(1e-3 * a * plate.membrane() * t);
                for part in &model.parts {
                    for point in model.resultants(part, u) {
                        for (value, expected) in point.iter().zip(expected) {
                            assert!((value - expected).abs() < 1e-8 * size, "{split:?}");
                        }
                        assert!(largest(&point[6..]) < 1e-7 * size / 0.04, "{point:?}");
                    }
                }
                // The four nodes inside are free: no force is left on them.
                let left = largest(&model.residual(u)[24..]);
                assert!(
                    left < 1e-8 * size.max(size / 0.04 * 0.1),
                    "{split:?} {left}"
                );
            }
        }
    }
}

#[test]
fn a_side_that_is_not_marked_beside_a_quad_leaves_a_moment_at_its_ends() {
    // Unit square of N = 1 along x: a quad on the left and two triangles on the right.
    let plate = Plate {
        e: 1.0,
        nu: 0.0,
        t: 1.0,
    };
    let nodes: Vec<Point> = [
        [0.0, 0.0],
        [1.0, 0.0],
        [2.0, 0.0],
        [0.0, 2.0],
        [1.0, 2.0],
        [2.0, 2.0],
    ]
    .map(|[x, y]| [x, y, 0.0])
    .to_vec();
    let lists = [vec![0, 1, 4, 3], vec![1, 2, 4], vec![2, 5, 4]];
    let mut model = Model::new(plate, nodes.clone(), &lists, None);
    let u: Vec<f64> = nodes
        .iter()
        .flat_map(|p| [p[0], 0.0, 0.0, 0.0, 0.0, 0.0])
        .collect();
    let moments = |f: Vec<f64>| [f[6 + 5], f[24 + 5]];
    assert!(largest(&moments(model.residual(&u))) < 1e-14);
    model.parts[1].element = Box::new(plate.triangle(None));
    // N·side²/8 with a side of 2 m.
    let [low, high] = moments(model.residual(&u));
    assert!(
        (low.abs() - 0.5).abs() < 1e-14 && (low + high).abs() < 1e-14,
        "{low} {high}"
    );
}

#[test]
fn a_wall_half_of_quads_and_half_of_triangles_stretches_evenly() {
    // 6×2 m in the plane xz with 1 N/m along x, free across.
    let plate = Plate {
        e: 3e10,
        nu: 0.2,
        t: 0.2,
    };
    let ([n, m], side) = ([6, 2], 1.0);
    let nodes = (0..=m).flat_map(|j| (0..=n).map(move |i| [i as f64, 0.0, j as f64]));
    let mut lists = Vec::new();
    for a in (0..m).flat_map(|j| (0..n).map(move |i| j * (n + 1) + i)) {
        let [b, d, c] = [a + 1, a + n + 1, a + n + 2];
        if a % (n + 1) < n / 2 {
            lists.push(vec![a, b, c, d]);
        } else {
            lists.extend([vec![a, b, c], vec![a, c, d]]);
        }
    }
    let mut model = Model::new(plate, nodes.collect(), &lists, Some([1.0, 0.0, 0.0]));
    model.hold(0, &[2]);
    for j in 0..=m {
        model.hold(j * (n + 1), &[0, 1, 3, 4, 5]);
        let end = 6 * (j * (n + 1) + n);
        model.load[end] = if j % m == 0 { side / 2.0 } else { side };
        // The loaded sides of the triangles bend: moments of side²/8 at the two ends.
        if j % m == 0 {
            model.load[end + 4] = if j == 0 {
                side * side / 8.0
            } else {
                -side * side / 8.0
            };
        }
    }
    let u = model.solve();
    for part in &model.parts {
        for r in model.resultants(part, &u) {
            assert!(
                (r[0] - 1.0).abs() < 1e-9 && largest(&r[1..]) < 1e-9,
                "{r:?}"
            );
        }
    }
    let stretch = u[6 * n] * plate.e * plate.t / 6.0;
    assert!((stretch - 1.0).abs() < 1e-9, "{stretch}");
}

#[test]
fn constant_shear_is_reached_as_the_elements_get_smaller_than_the_thickness() {
    // w = x + 2y without rotations. It is not a state of equilibrium, because the shear
    // needs moments that change, so the internal modes relax it by (side/thickness)².
    let error = |t: f64, split| {
        let plate = Plate {
            e: 1.0,
            nu: 0.25,
            t,
        };
        let model = patch(plate, split);
        let u = field(|x, y| [0.0, 0.0, x + 2.0 * y, 0.0, 0.0, 0.0]);
        let s = plate.shear();
        let part = |p| model.resultants(p, &u)[0];
        let errors = model.parts.iter().map(part);
        errors.fold(0.0, |m: f64, r| {
            m.max((r[6] / s - 1.0).abs()).max((r[7] / s - 2.0).abs())
        })
    };
    for split in PATCHES {
        let [thick, thicker] = [error(1.0, split), error(4.0, split)];
        assert!(thick < 0.05, "{thick}");
        assert!((thick / thicker - 16.0).abs() < 0.5, "{thick} {thicker}");
    }
}

/// Cantilever strip of 10×2 m, ν = 0, with 1 N/m across its end and irregular elements:
/// deflection of the end and mean shear over those of a beam.
fn strip(t: f64, cells: Cells) -> [f64; 2] {
    let plate = Plate { e: 1e9, nu: 0.0, t };
    let [n, m] = [20, 4];
    let mut model = Model::grid(plate, [n, m], cells, Some([1.0, 0.0, 0.0]), |i, j| {
        let inside = i % n != 0 && j % m != 0;
        let jump = if inside {
            0.12 * ((3 * i + 5 * j) % 4) as f64 - 0.18
        } else {
            0.0
        };
        [0.5 * i as f64 + jump, 0.5 * j as f64 - jump / 2.0, 0.0]
    });
    for j in 0..=m {
        model.hold(j * (n + 1), &[0, 1, 2, 3, 4, 5]);
        let share = if j % m == 0 { 0.25 } else { 0.5 };
        model.load[6 * (j * (n + 1) + n) + 2] = share;
    }
    let u = model.solve();
    let tip = u[6 * (2 * (n + 1) + n) + 2];
    let (mut shear, mut area) = (0.0, 0.0);
    for part in &model.parts {
        let load = MemberLoad::Surface {
            force_per_area: [0.0, 0.0, 1.0],
        };
        let f = with(&model.coords(part), |c| part.element.load_vector(c, &load));
        let own: f64 = f.unwrap().iter().sum();
        shear += own * model.resultants(part, &u)[0][6];
        area += own;
    }
    [
        tip / (1000.0 / 3.0 / plate.bending() + 10.0 / plate.shear()),
        shear / area,
    ]
}

#[test]
fn a_bent_strip_has_the_deflection_and_the_shear_of_a_beam() {
    for t in [2.0, 0.2, 0.01] {
        for cells in [Cells::Parallel, Cells::Alternate, Cells::Mixed] {
            let [tip, shear] = strip(t, cells);
            assert!((tip - 1.0).abs() < 3e-3, "{t} {cells:?} {tip}");
            // The center of a distorted quad does not give its mean shear.
            assert!(
                cells == Cells::Mixed || (shear - 1.0).abs() < 1e-8,
                "{t} {cells:?} {shear}"
            );
        }
    }
}

const SHAPES: [[Point; 3]; 5] = [
    [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.4, 0.9, 0.0]],
    [[0.1, 0.0, 0.3], [2.1, 0.2, -0.1], [0.3, 1.6, 0.7]],
    // Slender: a needle, a flat one, and one of 100:1.
    [[0.0, 0.0, 0.0], [10.0, 0.0, 1.0], [10.0, 0.3, 1.0]],
    [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [5.0, 0.5, 0.0]],
    [[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [2.0, 0.05, 0.0]],
];

/// Rank of a symmetric matrix after scaling its diagonal to one, by elimination.
fn rank(size: usize, k: &[f64]) -> usize {
    let d: Vec<f64> = (0..size).map(|i| math::sqrt(k[size * i + i])).collect();
    let mut a = k.to_vec();
    for i in 0..size {
        for j in 0..size {
            a[size * i + j] /= d[i] * d[j];
        }
    }
    let mut left: Vec<usize> = (0..size).collect();
    while let Some(&p) = left
        .iter()
        .max_by(|&&i, &&j| a[size * i + i].total_cmp(&a[size * j + j]))
    {
        let pivot = a[size * p + p];
        if pivot < 1e-11 {
            break;
        }
        left.retain(|&i| i != p);
        for &i in &left {
            let factor = a[size * i + p] / pivot;
            for &j in &left {
                a[size * i + j] -= factor * a[size * p + j];
            }
        }
    }
    size - left.len()
}

/// Unit rigid motions of some nodes, three translations and three rotations.
fn rigid(nodes: &[Point]) -> [Vec<f64>; 6] {
    std::array::from_fn(|axis| {
        let node = |p: &Point| {
            let mut v = [0.0; 6];
            v[axis] = 1.0;
            if axis >= 3 {
                let (j, k) = ((axis + 1) % 3, (axis + 2) % 3);
                v[j] = -p[k];
                v[k] = p[j];
            }
            v
        };
        nodes.iter().flat_map(node).collect()
    })
}

#[test]
fn there_are_six_rigid_motions_and_only_those() {
    for shape in SHAPES {
        for t in [0.5, 0.05, 1e-3] {
            for nu in [-0.9, 0.0, 0.3, 0.499] {
                for beside in [[false; 3], [false, true, false], [true; 3]] {
                    let plate = Plate { e: 3e10, nu, t };
                    let s = plate.triangle(None).beside_quads(beside);
                    let k = stiffness(&s, &shape);
                    assert_eq!(rank(18, &k), 12, "{shape:?} {plate:?} {beside:?}");
                    for u in rigid(&shape) {
                        let f = with(&shape, |c| s.respond(c, &u, &[])).unwrap();
                        assert!(largest(&f.internal_force) < 1e-12 * largest(&k));
                    }
                    for i in 0..18 {
                        for j in 0..18 {
                            assert_eq!(k[18 * i + j], k[18 * j + i]);
                        }
                    }
                }
            }
        }
    }
    // Free meshes, flat and folded.
    for fold in [0.0, 0.4] {
        for cells in [Cells::Parallel, Cells::Alternate, Cells::Mixed] {
            let plate = Plate {
                e: 3e10,
                nu: 0.2,
                t: 0.1,
            };
            let model = Model::grid(plate, [3, 2], cells, None, |i, j| {
                [i as f64, 1.2 * j as f64, fold * (i % 2) as f64]
            });
            let size = model.held.len();
            let mut k = vec![0.0; size * size];
            for part in &model.parts {
                let own = stiffness(part.element.as_ref(), &model.coords(part));
                let values = &mut own.into_iter();
                for row in dofs(part) {
                    for (col, v) in dofs(part).zip(&mut *values) {
                        k[size * row + col] += v;
                    }
                }
            }
            assert_eq!(rank(size, &k), size - 6, "{cells:?} {fold}");
        }
    }
}

#[test]
fn the_order_of_the_nodes_and_the_place_in_space_do_not_matter() {
    let plate = Plate {
        e: 3e10,
        nu: 0.2,
        t: 0.3,
    };
    let sides = [true, false, false];
    for shape in SHAPES {
        let k = stiffness(&plate.triangle(None).beside_quads(sides), &shape);
        let scale = largest(&k);
        let orders = [[1, 2, 0], [2, 0, 1], [1, 0, 2], [0, 2, 1], [2, 1, 0]];
        for order in orders {
            // The marked side is still the one of the nodes 0 and 1.
            let marked = std::array::from_fn(|i| order[i] < 2 && order[(i + 1) % 3] < 2);
            let s = plate.triangle(None).beside_quads(marked);
            let other = stiffness(&s, &order.map(|i| shape[i]));
            for i in 0..18 {
                for j in 0..18 {
                    let [row, col] = [i, j].map(|i| 6 * order[i / 6] + i % 6);
                    let difference = other[18 * i + j] - k[18 * row + col];
                    assert!(difference.abs() < 1e-13 * scale, "{order:?}");
                }
            }
        }
        // The same displacements, turned in space, give the same forces, turned.
        let u: [Point; 6] = std::array::from_fn(|i| {
            let i = i as f64;
            [1.0 - 0.3 * i * i, 0.7 * i - 1.0, 0.2 + i * (1.5 - 0.4 * i)]
        });
        let s = plate.triangle(None);
        let forces = |coords: [Point; 3], u: [Point; 6]| {
            let u = u.concat();
            with(&coords, |c| {
                let f = s.respond(c, &u, &[]).unwrap().internal_force;
                let points = s.recover_surface(c, &u).unwrap();
                (f, points)
            })
        };
        let (f, points) = forces(shape, u);
        let moved = shape.map(|p| turn([p[0] + 3.0, p[1] - 2.0, p[2] + 1.0]));
        let (turned, same) = forces(moved, u.map(turn));
        for (a, b) in f.chunks_exact(3).zip(turned.chunks_exact(3)) {
            let a = turn([a[0], a[1], a[2]]);
            assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-11 * largest(&f)));
        }
        for (a, b) in points.iter().zip(&same) {
            assert_eq!(a.natural, b.natural);
            for (x, y) in
                [(0, 3), (3, 6), (6, 8)].map(|(i, j)| (&a.resultants[i..j], &b.resultants[i..j]))
            {
                assert!(x
                    .iter()
                    .zip(y)
                    .all(|(a, b)| (a - b).abs() < 1e-9 * largest(x)));
            }
        }
    }
}

#[test]
fn a_rectangle_of_two_triangles_bends_in_its_plane_with_the_exact_energy() {
    // u = −κxy, v = κ(x² + νy²)/2, θ = κx: energy E t b³/12 κ² a/2 of a beam.
    let kappa = 1e-3;
    for (a, b) in [(1.0, 1.0), (4.0, 1.0), (1.0, 7.0), (30.0, 1.0)] {
        for nu in [0.0, 0.2, 0.45] {
            let plate = Plate { e: 2e7, nu, t: 0.2 };
            let model = Model::grid(plate, [1, 1], Cells::Parallel, None, |i, j| {
                [a * i as f64, b * (j as f64 - 0.5), 0.0]
            });
            let at = |p: &Point| {
                let [x, y, _] = *p;
                [
                    -kappa * x * y,
                    kappa * (x * x + nu * y * y) / 2.0,
                    0.0,
                    0.0,
                    0.0,
                    kappa * x,
                ]
            };
            let u: Vec<f64> = model.nodes.iter().flat_map(at).collect();
            let energy: f64 = model
                .residual(&u)
                .iter()
                .zip(&u)
                .map(|(f, u)| f * u / 2.0)
                .sum();
            let exact = plate.e * plate.t * b * b * b / 12.0 * kappa * kappa * a / 2.0;
            assert!(
                (energy / exact - 1.0).abs() < 1e-9,
                "{a} {b} {nu}: {}",
                energy / exact
            );
        }
    }
}

/// In-plane cantilever of 9×3 m with an end load, over beam theory with shear.
fn cantilever([n, m]: [usize; 2], cells: Cells, slant: f64) -> f64 {
    let plate = Plate {
        e: 3e10,
        nu: 0.2,
        t: 0.2,
    };
    let [length, height] = [9.0, 3.0];
    let mut model = Model::grid(plate, [n, m], cells, None, |i, j| {
        let sign = if i % n == 0 {
            0.0
        } else {
            1.0 - 2.0 * (i % 2) as f64
        };
        let y = j as f64 / m as f64;
        let x = i as f64 + sign * slant * (2.0 * y - 1.0);
        [length * x / n as f64, 0.0, height * y]
    });
    for j in 0..=m {
        model.hold(j * (n + 1), &[0, 1, 2, 3, 4, 5]);
        let share = if j % m == 0 { 0.5 } else { 1.0 };
        model.load[6 * (j * (n + 1) + n) + 2] = share / m as f64;
    }
    let u = model.solve();
    let tip = (0..=m).map(|j| u[6 * (j * (n + 1) + n) + 2]).sum::<f64>() / (m + 1) as f64;
    let inertia = plate.t * height * height * height / 12.0;
    let bending = length * length * length / 3.0 / plate.e / inertia;
    tip / (bending + length / (5.0 / 6.0 * plate.g() * plate.t * height))
}

#[test]
fn a_wall_bends_in_its_plane_as_a_beam_with_shear() {
    for (cells, coarse, fine) in [
        (Cells::Quads, 0.03, 0.011),
        (Cells::Parallel, 0.03, 0.01),
        (Cells::Alternate, 0.03, 0.01),
        (Cells::Mixed, 0.05, 0.02),
    ] {
        for slant in [0.0, 0.25] {
            let [a, b] = [[6, 2], [12, 4]].map(|mesh| cantilever(mesh, cells, slant));
            assert!(
                (a - 1.0).abs() < coarse + 0.12 * slant,
                "{cells:?} {slant} {a}"
            );
            assert!(
                (b - 1.0).abs() < fine + 0.02 * slant,
                "{cells:?} {slant} {b}"
            );
        }
    }
}

const SIDES: [f64; 2] = [6.0, 4.0];

/// Rectangular plate under a unit pressure, on N×N cells, and its center node.
fn slab(plate: Plate, n: usize, cells: Cells, jitter: f64, clamped: bool) -> (Model, usize) {
    let mut model = Model::grid(plate, [n, n], cells, Some([1.0, 0.0, 0.0]), |i, j| {
        let inside = i % n != 0 && j % n != 0 && (2 * i, 2 * j) != (n, n);
        let move_ = |k: usize| {
            if inside {
                jitter * ((k % 5) as f64 / 2.0 - 1.0)
            } else {
                0.0
            }
        };
        let x = (i as f64 + move_(3 * i + 4 * j)) / n as f64;
        let y = (j as f64 + move_(4 * i + 2 * j + 1)) / n as f64;
        [SIDES[0] * x, SIDES[1] * y, 0.0]
    });
    for node in 0..model.nodes.len() {
        let (i, j) = (node % (n + 1), node / (n + 1));
        model.hold(node, &[0, 1, 5]);
        if i % n == 0 || j % n == 0 {
            model.hold(node, &[2]);
        }
        // A point of the edge cannot turn about the normal to the edge.
        if i % n == 0 {
            model.hold(node, if clamped { &[3, 4] } else { &[3] });
        }
        if j % n == 0 {
            model.hold(node, if clamped { &[3, 4] } else { &[4] });
        }
    }
    model.press([0.0, 0.0, 1.0]);
    (model, n / 2 * (n + 1) + n / 2)
}

/// Double sine series of a supported plate with shear strain: `[w, Mx, My]` at the center.
fn series(plate: Plate) -> [f64; 3] {
    let (d, s) = (plate.bending(), plate.shear());
    let mut sum = [0.0; 3];
    for m in 0..200 {
        for n in 0..200 {
            let (i, j) = ((2 * m + 1) as f64, (2 * n + 1) as f64);
            let (a, b) = (i * PI / SIDES[0], j * PI / SIDES[1]);
            let k = a * a + b * b;
            let sign = if (m + n) % 2 == 0 { 1.0 } else { -1.0 };
            let p = sign * 16.0 / (PI * PI * i * j);
            sum[0] += p / (d * k * k) * (1.0 + d * k / s);
            sum[1] += p * (a * a + plate.nu * b * b) / (k * k);
            sum[2] += p * (b * b + plate.nu * a * a) / (k * k);
        }
    }
    sum
}

/// `[w, Mx, My]` at the center over the series.
fn supported(t: f64, n: usize, cells: Cells, jitter: f64) -> [f64; 3] {
    let plate = Plate {
        e: 3e10,
        nu: 0.2,
        t,
    };
    let (model, center) = slab(plate, n, cells, jitter, false);
    let u = model.solve();
    let r = model.at_node(center, &u);
    let exact = series(plate);
    // A pressure along +z stretches the face of +z: positive moments.
    [
        u[6 * center + 2] / exact[0],
        r[3] / exact[1],
        r[4] / exact[2],
    ]
}

#[test]
fn a_supported_plate_does_not_lock_from_thick_to_thin() {
    for cells in [Cells::Parallel, Cells::Alternate, Cells::Mixed] {
        for jitter in [0.0, 0.2] {
            // Span over thickness of 10, 100, and 1000.
            for t in [0.4, 0.04, 0.004] {
                let [w, mx, my] = supported(t, 8, cells, jitter);
                assert!((w - 1.0).abs() < 0.02, "{cells:?} {jitter} {t}: {w}");
                assert!((mx - 1.0).abs() < 0.12, "{cells:?} {jitter} {t}: {mx}");
                assert!((my - 1.0).abs() < 0.07, "{cells:?} {jitter} {t}: {my}");
            }
        }
    }
}

/// Clamped circular plate: a quarter of n rings, `[w, M]` at the center over the closed
/// form, for a ratio of thickness to radius.
fn circle(t: f64, n: usize) -> [f64; 2] {
    let plate = Plate { e: 1e7, nu: 0.3, t };
    let mut nodes = vec![[0.0; 3]];
    let first = |ring: usize| ring * (ring + 1) / 2;
    let mut lists = Vec::new();
    for ring in 1..=n {
        for k in 0..=ring {
            let (sin, cos) = math::sin_cos(PI / 2.0 * k as f64 / ring as f64);
            let r = ring as f64 / n as f64;
            nodes.push([r * cos, r * sin, 0.0]);
        }
        for k in 0..ring {
            let (inner, outer) = (first(ring - 1) + k, first(ring) + k);
            lists.push(vec![inner, outer, outer + 1]);
            if k + 1 < ring {
                lists.push(vec![inner, outer + 1, inner + 1]);
            }
        }
    }
    let mut model = Model::new(plate, nodes, &lists, Some([1.0, 0.0, 0.0]));
    for node in 0..model.nodes.len() {
        model.hold(node, &[0, 1, 5]);
        if node >= first(n) {
            model.hold(node, &[2, 3, 4]);
        }
    }
    // Symmetry: the edge x = 0 does not turn about y, nor y = 0 about x.
    for ring in 0..=n {
        model.hold(first(ring), &[3]);
        model.hold(first(ring) + ring, &[4]);
    }
    model.press([0.0, 0.0, 1.0]);
    let u = model.solve();
    let w = 1.0 / 64.0 / plate.bending() + 1.0 / 4.0 / plate.shear();
    [u[2] / w, model.at_node(0, &u)[3] / (1.3 / 16.0)]
}

#[test]
fn a_clamped_circular_plate_converges_to_the_closed_form() {
    for t in [0.2, 0.02, 0.002] {
        let [[a, _], [b, m]] = [4, 8].map(|n| circle(t, n));
        assert!((a - 1.0).abs() < 0.05, "{t}: {a}");
        assert!((b - 1.0).abs() < 0.4 * (a - 1.0).abs(), "{t}: {a} {b}");
        assert!((m - 1.0).abs() < 0.05, "{t}: {m}");
    }
}

/// Cylindrical roof on end diaphragms under its weight: deflection of the middle of the
/// free edge. 0.3024 is the value used in the literature for this shell.
fn roof(n: usize, cells: Cells) -> f64 {
    let plate = Plate {
        e: 4.32e8,
        nu: 0.0,
        t: 0.25,
    };
    let mut model = Model::grid(plate, [n, n], cells, None, |i, j| {
        let (sin, cos) = math::sin_cos(PI * 2.0 / 9.0 * i as f64 / n as f64);
        [25.0 * sin, 25.0 * j as f64 / n as f64, 25.0 * cos]
    });
    for k in 0..=n {
        // The crown and the middle are planes of symmetry; the diaphragm is at y = 25.
        model.hold(k * (n + 1), &[0, 4, 5]);
        model.hold(k, &[1, 3, 5]);
        model.hold(n * (n + 1) + k, &[0, 2, 4]);
    }
    model.press([0.0, 0.0, -90.0]);
    -model.solve()[6 * n + 2] / 0.3024
}

#[test]
fn a_cylindrical_roof_approaches_the_reference_value() {
    for cells in [Cells::Parallel, Cells::Alternate, Cells::Mixed] {
        let [a, b] = [4, 8].map(|n| roof(n, cells));
        assert!((a - 1.0).abs() < 0.12, "{cells:?} {a}");
        assert!((b - 1.0).abs() < 0.04, "{cells:?} {b}");
    }
}

/// Load of buckling of a supported square plate compressed along x, over 4π²D/b² with the
/// loss from shear, by inverse iteration.
fn buckling(n: usize, cells: Cells) -> f64 {
    let plate = Plate {
        e: 3e10,
        nu: 0.2,
        t: 0.02,
    };
    let mut model = Model::grid(plate, [n, n], cells, None, |i, j| {
        [i as f64 / n as f64, j as f64 / n as f64, 0.0]
    });
    // Unit compression without the forces across: u = −x/(E t), v = νy/(E t).
    let unit =
        |p: &Point| [-p[0], plate.nu * p[1], 0.0, 0.0, 0.0, 0.0].map(|v| v / plate.e / plate.t);
    let reference: Vec<f64> = model.nodes.iter().flat_map(unit).collect();
    for node in 0..model.nodes.len() {
        let (i, j) = (node % (n + 1), node / (n + 1));
        model.hold(node, &[0, 1, 5]);
        if i % n == 0 {
            model.hold(node, &[2, 3]);
        }
        if j % n == 0 {
            model.hold(node, &[2, 4]);
        }
    }
    let solve = model.factor();
    let mut x: Vec<f64> = (0..model.held.len())
        .map(|i| 1.0 / (1 + i % 11) as f64)
        .collect();
    let mut value = 0.0;
    for _ in 0..40 {
        let mut f = vec![0.0; x.len()];
        for part in &model.parts {
            let own: Vec<f64> = dofs(part).map(|i| reference[i]).collect();
            let kg = with(&model.coords(part), |c| {
                part.element.geometric_stiffness(c, &own, &[])
            });
            let kg = kg.unwrap().unwrap();
            let size = 6 * part.nodes.len();
            for (row, at) in kg.values().chunks_exact(size).zip(dofs(part)) {
                f[at] -= row
                    .iter()
                    .zip(dofs(part))
                    .map(|(k, j)| k * x[j])
                    .sum::<f64>();
            }
        }
        x = solve(&f);
        value = largest(&x);
        x.iter_mut().for_each(|v| *v /= value);
    }
    let k = 2.0 * PI * PI;
    let exact = plate.bending() * k * k / (PI * PI) / (1.0 + plate.bending() * k / plate.shear());
    1.0 / value / exact
}

#[test]
fn a_compressed_plate_buckles_at_its_critical_load() {
    for cells in [Cells::Parallel, Cells::Alternate, Cells::Mixed] {
        let [a, b] = [4, 8].map(|n| buckling(n, cells) - 1.0);
        assert!(a.abs() < 0.12 && b.abs() < 0.03, "{cells:?} {a} {b}");
    }
}

#[test]
fn geometric_stiffness_is_the_work_of_the_membrane_forces_on_the_gradients() {
    let plate = Plate {
        e: 1e6,
        nu: 0.25,
        t: 0.01,
    };
    let nodes = [[0.0, 0.0], [2.0, 0.0], [0.5, 1.5]];
    let area = 1.5;
    let coords = nodes.map(|[x, y]| turn([x, y, 0.0]));
    let s = plate.triangle(Some(turn([1.0, 0.0, 0.0])));
    // Linear displacement: row c is the gradient of the component c, plus a translation.
    let linear = |g: [[f64; 2]; 3]| -> Vec<f64> {
        let spin = [g[2][1], -g[2][0], (g[1][0] - g[0][1]) / 2.0];
        let node = |[x, y]: [f64; 2]| {
            let u = g.map(|row| 0.7 + row[0] * x + row[1] * y);
            [turn(u), turn(spin)].concat()
        };
        nodes.into_iter().flat_map(node).collect()
    };
    let (ex, ey, gamma) = (-3e-3, 1e-3, 2e-3);
    let reference = linear([[ex, gamma], [0.0, ey], [0.0, 0.0]]);
    let nx = plate.membrane() * (ex + plate.nu * ey);
    let ny = plate.membrane() * (ey + plate.nu * ex);
    let nxy = plate.g() * plate.t * gamma;
    let load = MemberLoad::Surface {
        force_per_area: [1.0; 3],
    };
    let kg = with(&coords, |c| {
        let kg = s.geometric_stiffness(c, &reference, &[]).unwrap().unwrap();
        let loaded = s
            .loaded_geometric_stiffness(c, &reference, &[], &[load])
            .unwrap();
        assert_eq!(loaded.unwrap(), kg);
        kg
    });
    for gradient in [
        [[0.0, 0.0], [0.0, 0.0], [1.0, 2.0]],
        [[0.0, 3.0], [-3.0, 0.0], [0.0, 0.0]],
        [[1.0, -2.0], [0.5, 4.0], [0.3, -1.0]],
    ] {
        let u = linear(gradient);
        let row =
            |(row, v): (&[f64], &f64)| v * row.iter().zip(&u).map(|(k, u)| k * u).sum::<f64>();
        let work: f64 = kg.values().chunks_exact(18).zip(&u).map(row).sum();
        let term = |[a, b]: &[f64; 2]| area * (nx * a * a + 2.0 * nxy * a * b + ny * b * b);
        let expected: f64 = gradient.iter().map(term).sum();
        assert!(
            (work - expected).abs() < 1e-10 * expected.abs(),
            "{work} != {expected}"
        );
    }
}

#[test]
fn surface_load_weight_and_mass_keep_their_resultants() {
    // Sides (2, 0, 1) and (0, 1.5, 0), whose vector product is (−1.5, 0, 3).
    let coords = [[1.0, 0.0, 0.0], [3.0, 0.0, 1.0], [1.0, 1.5, 0.0]];
    let area = math::sqrt(1.5 * 1.5 + 3.0 * 3.0) / 2.0;
    let (t, rho) = (0.3, 2400.0);
    let plate = Plate {
        e: 3e10,
        nu: 0.2,
        t,
    };
    let s = plate.triangle(None);
    let p = [5.0, -7.0, 11.0];
    let load = MemberLoad::Surface { force_per_area: p };
    let f = with(&coords, |c| s.load_vector(c, &load)).unwrap();
    for node in f.chunks_exact(6) {
        for axis in 0..3 {
            assert!((node[axis] - area * p[axis] / 3.0).abs() < 1e-13);
            assert_eq!(node[3 + axis], 0.0);
        }
    }
    assert_eq!(
        s.self_weight([0.0, 0.0, -10.0]).unwrap(),
        MemberLoad::Surface {
            force_per_area: [0.0, 0.0, -rho * t * 10.0]
        }
    );
    // Kinetic energy of rigid motions against that of a plate, by hand: ½(m v² + ω·I·ω),
    // about the first node.
    let mass = rho * t * area;
    for kind in [MassKind::Lumped, MassKind::Consistent] {
        let m = with(&coords, |c| s.mass(c, kind)).unwrap().unwrap();
        let energy = |u: &[f64]| -> f64 {
            let row =
                |(row, v): (&[f64], &f64)| v * row.iter().zip(u).map(|(m, u)| m * u).sum::<f64>();
            m.values().chunks_exact(18).zip(u).map(row).sum()
        };
        let about = coords.map(|p| [p[0] - 1.0, p[1], p[2]]);
        let motions = rigid(&about);
        for u in &motions[..3] {
            assert!((energy(u) / mass - 1.0).abs() < 1e-14, "{kind:?}");
        }
        if kind == MassKind::Consistent {
            // About y: ∫(x² + z²) = m·(2² + 1²)/6 and the thickness, m t²/12.
            let expected = mass * (5.0 / 6.0 + t * t / 12.0);
            assert!((energy(&motions[4]) / expected - 1.0).abs() < 1e-14);
        }
    }
    let light = Triangle::new(1.0, 0.2, t, 0.0, None).unwrap();
    assert!(with(&coords, |c| light.mass(c, MassKind::Lumped))
        .unwrap()
        .is_none());
}

#[test]
fn pressure_keeps_its_force_and_center_where_the_surface_cuts_the_triangle() {
    // In the plane x = 1, with sides that go up, down, and level. Local z is +x.
    let shapes = [
        [[0.0, 0.0], [2.0, 0.0], [0.5, 3.0]],
        [[0.0, 3.0], [-1.0, 0.0], [2.0, 1.0]],
        [[0.0, 0.0], [2.0, 2.0], [0.0, 2.0]],
    ];
    let (at_level, gradient) = (700.0, 9000.0);
    for shape in shapes {
        for turn in 0..3 {
            let coords: [Point; 3] = std::array::from_fn(|i| {
                let [y, z] = shape[(i + turn) % 3];
                [1.0, y, z]
            });
            for level in [-2.0, 0.0, 0.3, 1.0, 1.9, 5.0] {
                // Horizontal strips, by hand, of the part below the level.
                let (mut force, mut height, mut side) = (0.0, 0.0, 0.0);
                let steps = 20_000;
                let top = shape.iter().fold(f64::MIN, |m, p| m.max(p[1])).min(level);
                let low = shape.iter().fold(f64::MAX, |m, p| m.min(p[1]));
                let step = (top - low).max(0.0) / f64::from(steps);
                for k in 0..if step > 0.0 { steps } else { 0 } {
                    let z = low + step * (f64::from(k) + 0.5);
                    let cut = |i: usize| {
                        let ([a, b], [c, d]) = (shape[i], shape[(i + 1) % 3]);
                        ((b < z) != (d < z)).then(|| a + (c - a) * (z - b) / (d - b))
                    };
                    let cuts: Vec<f64> = (0..3).filter_map(cut).collect();
                    let p = at_level + gradient * (level - z);
                    let part = p * (cuts[0] - cuts[1]).abs() * step;
                    force += part;
                    height += part * z;
                    side += part * (cuts[0] + cuts[1]) / 2.0;
                }
                let load = MemberLoad::Pressure {
                    level,
                    at_level,
                    gradient,
                };
                let s = Plate {
                    e: 1.0,
                    nu: 0.2,
                    t: 0.1,
                }
                .triangle(None);
                let f = with(&coords, |c| s.load_vector(c, &load)).unwrap();
                let sum = |g: &dyn Fn(usize) -> f64| (0..3).map(|i| g(i) * f[6 * i]).sum::<f64>();
                let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * force.max(1e-9);
                assert!(near(sum(&|_| 1.0), force), "{level}");
                assert!(near(sum(&|i| coords[i][2]), height), "{level}");
                assert!(near(sum(&|i| coords[i][1]), side), "{level}");
                assert!((0..3).all(|i| largest(&f[6 * i + 1..6 * i + 6]) == 0.0));
            }
        }
    }
}

#[test]
fn identity_axes_and_points_are_those_of_a_surface_of_three_nodes() {
    let plate = Plate {
        e: 1.0,
        nu: 0.2,
        t: 0.1,
    };
    let coords = [[1.0, 1.0, 0.0], [1.0, 3.0, 0.0], [1.0, 1.0, 5.0]];
    let s = plate.triangle(None);
    assert_eq!((s.kind(), s.n_nodes()), ("shell.triangle_elastic", 3));
    assert_eq!(s.dofs_per_node(), plate.quad(None).dofs_per_node());
    let axes = with(&coords, |c| s.axes(c)).unwrap();
    assert_eq!(axes, [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]);
    let up = plate.triangle(Some([4.0, 0.0, 2.0]));
    let axes = with(&coords, |c| up.axes(c)).unwrap();
    assert_eq!(axes, [[0.0, 0.0, 1.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]]);
    let points = with(&coords, |c| s.recover_surface(c, &[0.0; 18])).unwrap();
    let natural: Vec<_> = points.iter().map(|p| p.natural).collect();
    let third = 1.0 / 3.0;
    assert_eq!(
        natural,
        [[third, third], [0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]
    );
}

#[test]
fn bad_shapes_axes_loads_and_properties_are_rejected() {
    let plate = Plate {
        e: 1.0,
        nu: 0.2,
        t: 0.1,
    };
    let s = plate.triangle(None);
    let code = |coords: &[Point], s: Triangle| {
        with(coords, |c| s.respond(c, &[0.0; 18], &[]))
            .unwrap_err()
            .code
    };
    let [a, b, c] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    assert_eq!(code(&[a, b, b], s), "ENG-E-0005");
    assert_eq!(code(&[a, a, a], s), "ENG-E-0005");
    assert_eq!(code(&[a, b, [3.0, 0.0, 0.0]], s), "ENG-E-0005");
    assert_eq!(code(&[a, b], s), "ENG-E-0010");
    assert_eq!(code(&[a, b, c, [1.0; 3]], s), "ENG-E-0010");
    assert_eq!(code(&[a, b, [0.0, f64::NAN, 0.0]], s), "ENG-E-0008");
    assert_eq!(
        code(&[a, b, c], plate.triangle(Some([0.0, 0.0, 1.0]))),
        "ENG-E-0010"
    );
    let flat = ElementCtx {
        dim: Dim::D2,
        coords: &[a, b, c],
        params: &ElementParams::default(),
    };
    assert_eq!(s.axes(&flat).unwrap_err().code, "ENG-E-0010");
    with(&[a, b, c], |ctx| {
        assert_eq!(
            s.respond(ctx, &[0.0; 24], &[]).unwrap_err().code,
            "ENG-E-0010"
        );
        assert_eq!(
            s.respond(ctx, &[0.0; 18], &[0.0]).unwrap_err().code,
            "ENG-E-0010"
        );
        assert_eq!(
            s.recover_surface(ctx, &[f64::NAN; 18]).unwrap_err().code,
            "ENG-E-0008"
        );
        assert_eq!(
            s.recover(ctx, &[0.0; 18], &[], &[], &[]).unwrap_err().code,
            "ENG-E-0013"
        );
        let line = MemberLoad::Weight {
            force_per_length: [1.0; 3],
        };
        assert_eq!(s.load_vector(ctx, &line).unwrap_err().code, "ENG-E-0013");
        let loaded = s.loaded_geometric_stiffness(ctx, &[0.0; 18], &[], &[line]);
        assert_eq!(loaded.unwrap_err().code, "ENG-E-0013");
        let endless = MemberLoad::Surface {
            force_per_area: [f64::INFINITY, 0.0, 0.0],
        };
        assert_eq!(s.load_vector(ctx, &endless).unwrap_err().code, "ENG-E-0008");
    });
    for (e, nu, t, rho, code) in [
        (0.0, 0.2, 0.1, 0.0, "ENG-E-0010"),
        (1.0, 0.5, 0.1, 0.0, "ENG-E-0010"),
        (1.0, -1.0, 0.1, 0.0, "ENG-E-0010"),
        (1.0, 0.2, 0.0, 0.0, "ENG-E-0010"),
        (1.0, 0.2, 0.1, -1.0, "ENG-E-0010"),
        (f64::NAN, 0.2, 0.1, 0.0, "ENG-E-0008"),
    ] {
        assert_eq!(Triangle::new(e, nu, t, rho, None).unwrap_err().code, code);
    }
}
