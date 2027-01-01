//! Linearized equations of one bar, already scaled.
//!
//! The strains of the sections only meet each other in groups, and the rest of the bar through
//! the actions of its ends. Each group goes out first, and the actions and the joints stay.
//! Where a group has no stiffness of its own, all the equations go together.
use super::solve::{ACTIONS, JOINTS, MOST};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Least pivot of a group over its greatest stiffness.
const LEAST_PIVOT: Real = 1e-4;
/// Least stiffness of a strain that is alone, over the greatest of the bar.
const LEAST_ALONE: Real = 1e-9;

/// Strains that meet each other, and the actions that they meet.
pub(super) struct Group {
    strains: &'static [usize],
    actions: &'static [usize],
}

const fn group(strains: &'static [usize], actions: &'static [usize]) -> Group {
    Group { strains, actions }
}

const ALL: &[usize] = &[ACTIONS, ACTIONS + 1, ACTIONS + 2, ACTIONS + 3, ACTIONS + 4];
const AXIAL: &[usize] = &[ACTIONS];
const FIRST: &[usize] = &[ACTIONS, ACTIONS + 1, ACTIONS + 2];
const SECOND: &[usize] = &[ACTIONS, ACTIONS + 3, ACTIONS + 4];

/// Elastic sections, whose strains are all alone in the modes of the bar.
pub(super) static ELASTIC: [Group; ACTIONS] = [
    group(&[0], AXIAL),
    group(&[1], FIRST),
    group(&[2], SECOND),
    group(&[3], AXIAL),
    group(&[4], FIRST),
    group(&[5], SECOND),
    group(&[6], AXIAL),
    group(&[7], FIRST),
    group(&[8], SECOND),
    group(&[9], AXIAL),
    group(&[10], FIRST),
    group(&[11], SECOND),
    group(&[12], AXIAL),
    group(&[13], FIRST),
    group(&[14], SECOND),
    group(&[15], AXIAL),
    group(&[16], FIRST),
    group(&[17], SECOND),
    group(&[18], AXIAL),
    group(&[19], FIRST),
    group(&[20], SECOND),
];
/// Sections of fibers in first order.
pub(super) static APART: [Group; 7] = [
    group(&[0, 1, 2], ALL),
    group(&[3, 4, 5], ALL),
    group(&[6, 7, 8], ALL),
    group(&[9, 10, 11], ALL),
    group(&[12, 13, 14], ALL),
    group(&[15, 16, 17], ALL),
    group(&[18, 19, 20], ALL),
];
/// Sections of fibers that the deflection joins.
pub(super) static BENT: [Group; 3] = [
    group(&[0, 1, 2], ALL),
    group(&[3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17], ALL),
    group(&[18, 19, 20], ALL),
];

pub(super) struct Equations {
    n: usize,
    matrix: Vec<[Real; MOST]>,
    pub residual: [Real; MOST],
    groups: &'static [Group],
    /// Whether the groups went out, or all the equations are together.
    grouped: bool,
    /// Triangles of each group and then of the rest, or of all the equations.
    triangles: Vec<Real>,
    order: [usize; MOST],
    /// Strains that a unit of each action causes.
    caused: [[Real; JOINTS - ACTIONS]; ACTIONS],
}

pub(super) fn unbalanced() -> EngineError {
    EngineError::new(
        "ENG-E-0007",
        "Nonlinear spatial bar: its sections do not balance the actions of the bar.",
    )
}

impl Equations {
    /// `n` equations whose constant coefficients are those of `matrix`.
    pub fn new(matrix: &[[Real; MOST]], n: usize, groups: &'static [Group]) -> Self {
        Self {
            n,
            matrix: matrix.to_vec(),
            residual: [0.0; MOST],
            groups,
            grouped: false,
            triangles: Vec::new(),
            order: [0; MOST],
            caused: [[0.0; JOINTS - ACTIONS]; ACTIONS],
        }
    }

    pub fn at(&mut self, row: usize, column: usize) -> &mut Real {
        &mut self.matrix[row][column]
    }

    pub fn norm(&self) -> Real {
        math::sqrt(self.residual[..self.n].iter().map(|v| v * v).sum())
    }

    /// With `added` more stiffness in the strains and the joints.
    pub fn factorize(&mut self, added: Real) -> EResult<()> {
        self.grouped = self.without_strains(added);
        if self.grouped || self.factorize_from(0, 0, added) {
            return Ok(());
        }
        Err(unbalanced())
    }

    /// Factorizes the equations after `first`, and keeps them after `start`.
    fn factorize_from(&mut self, first: usize, start: usize, added: Real) -> bool {
        let size = self.n - first;
        self.triangles.resize(start + size * size, 0.0);
        let triangles = &mut self.triangles[start..start + size * size];
        for (i, row) in triangles.chunks_exact_mut(size).enumerate() {
            let from = first + i;
            if first == 0 {
                row.copy_from_slice(&self.matrix[from][..size]);
            }
            if !(ACTIONS..JOINTS).contains(&from) {
                row[i] += added;
            }
        }
        decompose(triangles, &mut self.order[first..self.n], 1e-14)
    }

    /// Takes each group out. False if one has almost no stiffness, or the rest has none.
    fn without_strains(&mut self, added: Real) -> bool {
        let (n, groups) = (self.n, self.groups);
        let rest = n - ACTIONS;
        let mut start: usize = groups.iter().map(|g| g.strains.len().pow(2)).sum();
        let own = start;
        self.triangles.resize(own + rest * rest, 0.0);
        for row in ACTIONS..n {
            self.triangles[start..start + rest].copy_from_slice(&self.matrix[row][ACTIONS..n]);
            start += rest;
        }
        let (mut at, mut first) = (0, 0);
        for group in groups {
            if let &[i] = group.strains {
                let pivot = self.matrix[i][i] + added;
                if !(pivot.is_finite() && pivot.abs() >= LEAST_ALONE) {
                    return false;
                }
                self.triangles[at] = pivot;
                for &action in group.actions {
                    let caused = self.matrix[i][action] / pivot;
                    self.caused[i][action - ACTIONS] = caused;
                    for &row in group.actions {
                        let met = self.matrix[row][i] * caused;
                        self.triangles[own + (row - ACTIONS) * rest + action - ACTIONS] -= met;
                    }
                }
                at += 1;
                first += 1;
                continue;
            }
            let size = group.strains.len();
            let (triangles, left) = self.triangles.split_at_mut(own);
            let block = &mut triangles[at..at + size * size];
            let mut most: Real = 0.0;
            for (row, &i) in block.chunks_exact_mut(size).zip(group.strains) {
                for (value, &j) in row.iter_mut().zip(group.strains) {
                    *value = self.matrix[i][j] + if i == j { added } else { 0.0 };
                    most = most.max(value.abs());
                }
            }
            let order = &mut self.order[first..first + size];
            if !decompose(block, order, LEAST_PIVOT * most) {
                return false;
            }
            for &action in group.actions {
                let mut strains = [0.0; ACTIONS];
                for (value, &i) in strains.iter_mut().zip(group.strains) {
                    *value = self.matrix[i][action];
                }
                substitute(block, order, &mut strains[..size]);
                for (value, &i) in strains.iter().zip(group.strains) {
                    self.caused[i][action - ACTIONS] = *value;
                }
                for &row in group.actions {
                    let met = strains.iter().zip(group.strains);
                    let met: Real = met.map(|(s, &i)| self.matrix[row][i] * s).sum();
                    left[(row - ACTIONS) * rest + action - ACTIONS] -= met;
                }
            }
            at += size * size;
            first += size;
        }
        self.factorize_from(ACTIONS, own, added)
    }

    /// After [`Self::factorize`].
    pub fn solve(&self, right: &[Real; MOST]) -> [Real; MOST] {
        let mut x = *right;
        if !self.grouped {
            let n = self.n;
            substitute(&self.triangles[..n * n], &self.order[..n], &mut x[..n]);
            return x;
        }
        let (mut at, mut first) = (0, 0);
        for group in self.groups {
            if let &[i] = group.strains {
                x[i] = right[i] / self.triangles[at];
                for &action in group.actions {
                    x[action] -= self.matrix[action][i] * x[i];
                }
                at += 1;
                first += 1;
                continue;
            }
            let size = group.strains.len();
            let mut strains = [0.0; ACTIONS];
            for (value, &i) in strains.iter_mut().zip(group.strains) {
                *value = right[i];
            }
            let block = &self.triangles[at..at + size * size];
            substitute(
                block,
                &self.order[first..first + size],
                &mut strains[..size],
            );
            for (value, &i) in strains.iter().zip(group.strains) {
                x[i] = *value;
            }
            for &action in group.actions {
                let met = strains.iter().zip(group.strains);
                x[action] -= met.map(|(s, &i)| self.matrix[action][i] * s).sum::<Real>();
            }
            at += size * size;
            first += size;
        }
        self.solve_rest(at, &mut x);
        for group in self.groups {
            for &i in group.strains {
                let caused = group.actions.iter();
                x[i] -= caused
                    .map(|&a| self.caused[i][a - ACTIONS] * x[a])
                    .sum::<Real>();
            }
        }
        x
    }

    fn solve_rest(&self, at: usize, x: &mut [Real; MOST]) {
        let size = self.n - ACTIONS;
        substitute(
            &self.triangles[at..at + size * size],
            &self.order[ACTIONS..self.n],
            &mut x[ACTIONS..self.n],
        );
    }

    /// N and the end moments for a unit of equation `i` of the actions, after
    /// [`Self::factorize`].
    pub fn actions_for(&self, i: usize, value: Real) -> [Real; MOST] {
        let mut x = [0.0; MOST];
        x[ACTIONS + i] = value;
        if !self.grouped {
            return self.solve(&x);
        }
        let own = self.groups.iter().map(|g| g.strains.len().pow(2)).sum();
        self.solve_rest(own, &mut x);
        x
    }
}

/// Triangles of a square matrix by rows, with partial pivoting. False for a pivot under `least`.
fn decompose(matrix: &mut [Real], order: &mut [usize], least: Real) -> bool {
    match order.len() {
        // The actions and the joints of a bar with two hinges, over and over: the compiler
        // writes out the loops of a size that it knows.
        9 => decompose_of(9, matrix, order, least),
        n => decompose_of(n, matrix, order, least),
    }
}

#[inline(always)]
fn decompose_of(n: usize, matrix: &mut [Real], order: &mut [usize], least: Real) -> bool {
    for (i, place) in order.iter_mut().enumerate() {
        *place = i;
    }
    for k in 0..n {
        let mut pivot = k;
        for row in k + 1..n {
            if matrix[row * n + k].abs() > matrix[pivot * n + k].abs() {
                pivot = row;
            }
        }
        if pivot != k {
            let (above, below) = matrix.split_at_mut(pivot * n);
            above[k * n..(k + 1) * n].swap_with_slice(&mut below[..n]);
            order.swap(k, pivot);
        }
        let (above, below) = matrix.split_at_mut((k + 1) * n);
        let upper = &above[k * n + k..];
        if !upper[0].is_finite() || upper[0].abs() < least || upper[0] == 0.0 {
            return false;
        }
        for row in below.chunks_exact_mut(n) {
            let row = &mut row[k..];
            // Many of them are zero.
            if row[0] != 0.0 {
                let factor = row[0] / upper[0];
                row[0] = factor;
                for (value, u) in row[1..].iter_mut().zip(&upper[1..]) {
                    *value -= factor * u;
                }
            }
        }
    }
    true
}

/// After [`decompose`]: from the right side to the unknowns.
fn substitute(matrix: &[Real], order: &[usize], right: &mut [Real]) {
    match order.len() {
        9 => substitute_of(9, matrix, order, right),
        n => substitute_of(n, matrix, order, right),
    }
}

#[inline(always)]
fn substitute_of(n: usize, matrix: &[Real], order: &[usize], right: &mut [Real]) {
    let mut x = [0.0; MOST];
    let x = &mut x[..n];
    for (value, &i) in x.iter_mut().zip(order) {
        *value = right[i];
    }
    for (i, row) in matrix.chunks_exact(n).enumerate() {
        let (known, own) = x.split_at_mut(i);
        own[0] -= row.iter().zip(known).map(|(a, x)| a * *x).sum::<Real>();
    }
    for (i, row) in matrix.chunks_exact(n).enumerate().rev() {
        let (own, known) = x.split_at_mut(i + 1);
        let sum: Real = row[i + 1..].iter().zip(known).map(|(a, x)| a * *x).sum();
        own[i] = (own[i] - sum) / row[i];
    }
    right.copy_from_slice(x);
}
