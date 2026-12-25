//! A small finite element model over any elements with six DOFs per node.
#![allow(dead_code)]
use engine_contracts::{Element, ElementCtx, ElementParams};
use engine_core::Dim;
use engine_elements_shell::{section::Section, Shell, ShellElement, Triangle};
use engine_linalg::{
    DMat, LinAlgBackend, ReferenceBackend, SparseMatrix, SymFactorization, SymMatrix, Triplet,
};

pub type Point = [f64; 3];

pub fn with<R>(coords: &[Point], f: impl FnOnce(&ElementCtx<'_>) -> R) -> R {
    f(&ElementCtx {
        dim: Dim::D3,
        coords,
        params: &ElementParams::default(),
    })
}
pub fn largest(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// How the cells of a grid are made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cells {
    Quads,
    /// Two triangles each.
    Triangles,
    /// Quads and pairs of triangles like a chessboard.
    Mixed,
}
pub const CELLS: [Cells; 3] = [Cells::Quads, Cells::Triangles, Cells::Mixed];

pub struct Mesh {
    pub nodes: Vec<Point>,
    pub lists: Vec<Vec<usize>>,
}

impl Mesh {
    /// `n`×`m` cells with the nodes at `place(i, j)`, row by row.
    pub fn grid([n, m]: [usize; 2], cells: Cells, place: impl Fn(usize, usize) -> Point) -> Self {
        let nodes = (0..=m).flat_map(|j| (0..=n).map(move |i| (i, j)));
        let mut lists = Vec::new();
        for (j, i) in (0..m).flat_map(|j| (0..n).map(move |i| (j, i))) {
            let a = j * (n + 1) + i;
            let [b, d, c] = [a + 1, a + n + 1, a + n + 2];
            if cells == Cells::Quads || cells == Cells::Mixed && (i + j) % 2 == 1 {
                lists.push(vec![a, b, c, d]);
            } else {
                lists.extend([vec![a, b, c], vec![a, c, d]]);
            }
        }
        Self {
            nodes: nodes.map(|(i, j)| place(i, j)).collect(),
            lists,
        }
    }
    pub fn coords(&self, list: &[usize]) -> Vec<Point> {
        list.iter().map(|n| self.nodes[*n]).collect()
    }
    /// One shell per list, with the sides of the triangles beside quadrilaterals marked.
    pub fn shells(&self, section: Section, axis: Option<Point>) -> Vec<Box<dyn ShellElement>> {
        let quads: Vec<_> = self.lists.iter().filter(|l| l.len() == 4).collect();
        let shell = |list: &Vec<usize>| -> Box<dyn ShellElement> {
            if list.len() == 4 {
                return Box::new(Shell::with_section(section, axis).unwrap());
            }
            let beside = std::array::from_fn(|k| {
                let side = [list[k], list[(k + 1) % 3]];
                quads.iter().any(|q| side.iter().all(|n| q.contains(n)))
            });
            let triangle = Triangle::with_section(section, axis).unwrap();
            Box::new(triangle.beside_quads(beside))
        };
        self.lists.iter().map(shell).collect()
    }
}

pub fn dofs(list: &[usize]) -> impl Iterator<Item = usize> + '_ {
    list.iter().flat_map(|n| 6 * n..6 * n + 6)
}

/// Lower triangle of the stiffness of the free DOFs, and the loads.
pub struct System {
    entries: Vec<Triplet>,
    pub held: Vec<bool>,
    pub load: Vec<f64>,
}

impl System {
    pub fn new(nodes: usize) -> Self {
        Self {
            entries: vec![],
            held: vec![false; 6 * nodes],
            load: vec![0.0; 6 * nodes],
        }
    }
    pub fn hold(&mut self, node: usize, dofs: &[usize]) {
        for dof in dofs {
            self.held[6 * node + dof] = true;
        }
    }
    pub fn add_matrix(&mut self, list: &[usize], k: &DMat) {
        for (row, i) in dofs(list).enumerate() {
            for (col, j) in dofs(list).enumerate().filter(|(_, j)| *j <= i) {
                let value = k.get(row, col).unwrap();
                self.entries.push(Triplet {
                    row: i,
                    col: j,
                    value,
                });
            }
        }
    }
    pub fn add(&mut self, element: &(impl Element + ?Sized), list: &[usize], coords: &[Point]) {
        let zero = vec![0.0; 6 * list.len()];
        let k = with(coords, |c| element.respond(c, &zero, &[]).unwrap().tangent);
        self.add_matrix(list, &k);
    }
    pub fn add_shells(&mut self, mesh: &Mesh, shells: &[Box<dyn ShellElement>]) {
        for (list, shell) in mesh.lists.iter().zip(shells) {
            self.add(shell.as_ref(), list, &mesh.coords(list));
        }
    }
    pub fn push(&mut self, list: &[usize], f: &[f64]) {
        for (at, f) in dofs(list).zip(f) {
            self.load[at] += f;
        }
    }
    pub fn factor(&self) -> Factor {
        let mut free = vec![usize::MAX; self.held.len()];
        let mut count = 0;
        for (place, _) in free.iter_mut().zip(&self.held).filter(|(_, held)| !**held) {
            *place = count;
            count += 1;
        }
        let entries = self.entries.iter().filter_map(|t| {
            let (row, col) = (free[t.row], free[t.col]);
            (row < count && col < count).then_some(Triplet { row, col, ..*t })
        });
        let entries: Vec<_> = entries.collect();
        let lower = SparseMatrix::from_triplets(count, count, &entries).unwrap();
        let k = SymMatrix::from_lower(lower).unwrap();
        Factor {
            free,
            count,
            factor: ReferenceBackend.factorize(&k).unwrap(),
        }
    }
    pub fn solve(&self) -> Vec<f64> {
        self.factor().solve(&self.load)
    }
}

pub struct Factor {
    free: Vec<usize>,
    count: usize,
    factor: Box<dyn SymFactorization>,
}

impl Factor {
    /// Negative pivots of the stiffness.
    pub fn negative(&self) -> usize {
        self.factor.info().inertia.unwrap().1
    }
    pub fn solve(&self, load: &[f64]) -> Vec<f64> {
        let mut b = vec![0.0; self.count];
        for (at, f) in self
            .free
            .iter()
            .zip(load)
            .filter(|(at, _)| **at < self.count)
        {
            b[*at] = *f;
        }
        let mut b = DMat::new(self.count, 1, b).unwrap();
        self.factor.solve_in_place(&mut b).unwrap();
        let at = |i: &usize| b.values().get(*i).copied().unwrap_or(0.0);
        self.free.iter().map(at).collect()
    }
}

pub fn part(u: &[f64], list: &[usize]) -> Vec<f64> {
    dofs(list).map(|i| u[i]).collect()
}

/// Forces that the shells need for some displacements.
pub fn residual(mesh: &Mesh, shells: &[Box<dyn ShellElement>], u: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; u.len()];
    for (list, shell) in mesh.lists.iter().zip(shells) {
        let f = with(&mesh.coords(list), |c| {
            shell.respond(c, &part(u, list), &[])
        });
        for (at, f) in dofs(list).zip(f.unwrap().internal_force) {
            out[at] += f;
        }
    }
    out
}
pub fn length(a: Point, b: Point) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|i| b[i] - a[i]);
    engine_core::math::sqrt(x * x + y * y + z * z)
}
