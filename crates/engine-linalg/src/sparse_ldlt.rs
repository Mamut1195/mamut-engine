//! Sparse symmetric factorization `S A S = scale · Pᵀ L D Lᵀ P` with 1×1 pivots.
//!
//! Own derivation, in `provenance/ENG-LA-008-DISPERSO.md`. Three steps:
//!
//! 1. Order. Unknowns with the same neighbours (the DOFs of a node) form one
//!    group; groups are eliminated by exact minimum degree, ties to the lowest index.
//! 2. Symbolic. The elimination tree is renumbered so that children precede
//!    parents consecutively; consecutive groups with nested structure share a block.
//! 3. Numeric. Each block assembles its original entries and the Schur
//!    complements of its children in a small dense front, and eliminates its columns.
//!
//! Pivots are never altered. Without interchanges the factor is reliable only
//! when `max_i Σ_k L_ik² |D_k|` stays small; it is at most one for a positive
//! definite balanced matrix. [`factorize`] measures it and returns `Err` when it
//! exceeds the caller's limit or a pivot is numerically zero, and the caller uses the pivoted
//! dense path, which also owns the singularity diagnostics.
use crate::reference::{cutoff, magnitude, magnitude_iter, scale_back};
use crate::{finite, size, DMat, FactorInfo, SparseMatrix, SymFactorization};
use engine_core::math;
use engine_core::{EResult, Real};
use std::collections::BTreeMap;

/// Largest `Σ_k L_ik² |D_k|` accepted for solving, with a balanced unit maximum.
pub(crate) const MAX_GROWTH: Real = 100.0;

/// Right-hand sides solved in one pass over L.
const LANES: usize = 4;

#[derive(Clone)]
struct Block {
    /// First eliminated unknown, in the new order; the block owns `width` of them.
    first: usize,
    width: usize,
    /// Later unknowns coupled to the block, ascending.
    below: Vec<usize>,
    /// Row-major `(width + below) × width` part of L; its unit diagonal is implicit.
    l: Vec<Real>,
}

pub(crate) struct SparseLdlt {
    /// New position → original index.
    permutation: Vec<usize>,
    blocks: Vec<Block>,
    d: Vec<Real>,
    equil: Vec<Real>,
    scale: Real,
    /// Balanced and normalized lower triangle in original order, for refinement.
    matrix: SparseMatrix,
    info: FactorInfo,
}

pub(crate) fn row(matrix: &SparseMatrix, i: usize) -> impl Iterator<Item = (usize, Real)> + '_ {
    let range = matrix.row_offsets()[i]..matrix.row_offsets()[i + 1];
    matrix.column_indices()[range.clone()]
        .iter()
        .copied()
        .zip(matrix.values()[range].iter().copied())
}

/// Same iteration and stopping rule as the dense balancing, over stored entries.
fn equilibrate(lower: &SparseMatrix) -> Vec<Real> {
    let n = lower.rows();
    let mut s = vec![1.0; n];
    for _ in 0..40 {
        let mut rows: Vec<Real> = vec![0.0; n];
        for i in 0..n {
            for (j, value) in row(lower, i) {
                let v = ((value * s[i]) * s[j]).abs();
                rows[i] = rows[i].max(v);
                rows[j] = rows[j].max(v);
            }
        }
        if rows.iter().all(|m| (m - 1.0).abs() <= 0.01) {
            break;
        }
        for (si, &m) in s.iter_mut().zip(&rows) {
            if m > 0.0 && m.is_finite() {
                *si /= math::sqrt(m);
            }
        }
    }
    s
}

/// Order and blocks of the last pattern factorized, to use them again with other values.
/// It never changes the result: another pattern makes another plan.
#[derive(Default)]
pub struct FactorPlan(Option<Plan>);

struct Plan {
    offsets: Vec<usize>,
    columns: Vec<usize>,
    permutation: Vec<usize>,
    blocks: Vec<Block>,
    entries: Vec<Entries>,
}

/// Place in the front of a block, and among the values of the matrix, of each entry whose first
/// unknown that block eliminates.
type Entries = Vec<(usize, usize)>;

impl FactorPlan {
    fn blocks(&mut self, lower: &SparseMatrix) -> (Vec<usize>, Vec<Block>, &[Entries]) {
        let known = self.0.take().filter(|plan| {
            plan.offsets == lower.row_offsets() && plan.columns == lower.column_indices()
        });
        let plan = known.unwrap_or_else(|| {
            let (permutation, blocks) = plan_blocks(lower);
            Plan {
                offsets: lower.row_offsets().to_vec(),
                columns: lower.column_indices().to_vec(),
                entries: place_entries(lower, &permutation, &blocks),
                permutation,
                blocks,
            }
        });
        let plan = self.0.insert(plan);
        (
            plan.permutation.clone(),
            plan.blocks.clone(),
            plan.entries.as_slice(),
        )
    }
}

/// Block that eliminates each unknown, in the new order.
fn owners(n: usize, blocks: &[Block]) -> Vec<usize> {
    let mut owner = vec![0; n];
    for (b, block) in blocks.iter().enumerate() {
        owner[block.first..block.first + block.width].fill(b);
    }
    owner
}

fn place_entries(lower: &SparseMatrix, permutation: &[usize], blocks: &[Block]) -> Vec<Entries> {
    let n = lower.rows();
    let mut position = vec![0; n];
    for (new, &old) in permutation.iter().enumerate() {
        position[old] = new;
    }
    let owner = owners(n, blocks);
    let mut entries = vec![Entries::new(); blocks.len()];
    for i in 0..n {
        for stored in lower.row_offsets()[i]..lower.row_offsets()[i + 1] {
            let (a, b) = (position[i], position[lower.column_indices()[stored]]);
            let (row, column) = (a.max(b), a.min(b));
            let block = &blocks[owner[column]];
            // `below` is in increasing order.
            let local = |unknown: usize| match unknown.checked_sub(block.first) {
                Some(k) if k < block.width => k,
                _ => block.width + block.below.partition_point(|&other| other < unknown),
            };
            let place = local(row) * (block.width + block.below.len()) + local(column);
            entries[owner[column]].push((place, stored));
        }
    }
    entries
}

/// Fill-reducing order and block structure, from the pattern alone.
fn plan_blocks(lower: &SparseMatrix) -> (Vec<usize>, Vec<Block>) {
    let n = lower.rows();
    let mut neighbours: Vec<Vec<usize>> = (0..n).map(|i| vec![i]).collect();
    for i in 0..n {
        for (j, _) in row(lower, i).filter(|&(j, _)| j != i) {
            neighbours[i].push(j);
            neighbours[j].push(i);
        }
    }
    // Equal closed neighbourhoods are indistinguishable for the elimination.
    let mut found = BTreeMap::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut group_of = vec![0; n];
    for (i, list) in neighbours.iter_mut().enumerate() {
        list.sort_unstable();
        let g = *found.entry(list.as_slice()).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(i);
        group_of[i] = g;
    }
    let count = groups.len();

    // Elimination graph as bit rows: eliminating p joins all its neighbours.
    let words = count.div_ceil(64);
    let mut graph = vec![0u64; count * words];
    for (g, members) in groups.iter().enumerate() {
        for &j in &neighbours[members[0]] {
            if group_of[j] != g {
                graph[g * words + group_of[j] / 64] |= 1 << (group_of[j] % 64);
            }
        }
    }
    let bits = |set: &[u64]| -> Vec<usize> {
        let mut result = Vec::new();
        for (w, &word) in set.iter().enumerate() {
            let mut rest = word;
            while rest != 0 {
                result.push(w * 64 + rest.trailing_zeros() as usize);
                rest &= rest - 1;
            }
        }
        result
    };
    let weight = |list: &[usize]| list.iter().map(|&g| groups[g].len()).sum::<usize>();
    let mut degree: Vec<usize> = (0..count)
        .map(|g| weight(&bits(&graph[g * words..(g + 1) * words])))
        .collect();
    let mut alive = vec![true; count];
    let mut eliminated = Vec::with_capacity(count);
    let mut structure: Vec<Vec<usize>> = vec![Vec::new(); count];
    while let Some(p) = (0..count)
        .filter(|&g| alive[g])
        .min_by_key(|&g| (degree[g], g))
    {
        alive[p] = false;
        eliminated.push(p);
        let set = graph[p * words..(p + 1) * words].to_vec();
        let list = bits(&set);
        for &g in &list {
            let target = &mut graph[g * words..(g + 1) * words];
            for (t, s) in target.iter_mut().zip(&set) {
                *t |= s;
            }
            target[g / 64] &= !(1 << (g % 64));
            target[p / 64] &= !(1 << (p % 64));
            degree[g] = weight(&bits(target));
        }
        structure[p] = list;
    }

    // Elimination tree: the parent is the first structure member eliminated.
    let mut position = vec![0; count];
    for (at, &g) in eliminated.iter().enumerate() {
        position[g] = at;
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut stack = Vec::new();
    for &g in &eliminated {
        match structure[g].iter().min_by_key(|&&s| position[s]) {
            Some(&parent) => children[parent].push(g),
            None => stack.push(g),
        }
    }
    // Reversed preorder: every subtree is consecutive and precedes its root.
    let mut order = Vec::with_capacity(count);
    while let Some(g) = stack.pop() {
        order.push(g);
        stack.extend(&children[g]);
    }
    order.reverse();

    let mut permutation = Vec::with_capacity(n);
    let mut start = vec![0; count];
    for &g in &order {
        start[g] = permutation.len();
        permutation.extend(&groups[g]);
    }
    let mut blocks: Vec<Block> = Vec::new();
    for &g in &order {
        let mut below: Vec<usize> = structure[g]
            .iter()
            .flat_map(|&s| start[s]..start[s] + groups[s].len())
            .collect();
        below.sort_unstable();
        match blocks.last_mut() {
            // The previous structure is exactly this group plus its structure.
            Some(last)
                if last.below.first() == Some(&start[g])
                    && last.below.len() == groups[g].len() + below.len() =>
            {
                last.width += groups[g].len();
                last.below = below;
            }
            _ => blocks.push(Block {
                first: start[g],
                width: groups[g].len(),
                below,
                l: Vec::new(),
            }),
        }
    }
    (permutation, blocks)
}

/// Columns eliminated together, and trailing columns updated together. A panel of
/// L restricted to one tile takes 16 KiB, so the update reads it from the L1 cache.
const PANEL: usize = 64;
const TILE: usize = 32;

/// Eliminates the first `d.len()` columns of a row-major `m × m` lower front.
/// Leaves L in those columns and the Schur complement in the rest.
fn eliminate(front: &mut [Real], m: usize, d: &mut [Real], columns: &mut Vec<Real>) {
    let mut first = 0;
    for panel in d.chunks_mut(PANEL) {
        eliminate_panel(&mut front[first * m..], m, first, panel, columns);
        first += panel.len();
    }
}

/// One panel. `front` starts at row `first`, and so do the columns still active.
fn eliminate_panel(
    front: &mut [Real],
    m: usize,
    first: usize,
    d: &mut [Real],
    columns: &mut Vec<Real>,
) {
    let w = d.len();
    let r = m - first - w;
    // Row k of U = L D by forward substitution; then L = U / D.
    for k in 0..w {
        let (above, rest) = front.split_at_mut(k * m);
        let current = &mut rest[first..=first + k];
        let mut pivot = current[k];
        for c in 0..k {
            let mut u = current[c];
            for j in 0..c {
                u -= current[j] * above[c * m + first + j];
            }
            current[c] = u;
        }
        for c in 0..k {
            let l = current[c] / d[c];
            pivot -= current[c] * l;
            current[c] = l;
        }
        current[k] = pivot;
        d[k] = pivot;
    }
    columns.clear();
    columns.resize(w * r, 0.0);
    let (pivots, trailing) = front.split_at_mut(w * m);
    // Columns of the unit triangle as contiguous rows. Each entry still subtracts its
    // terms in increasing j, so it rounds as the row by row substitution.
    let mut unit = vec![0.0; w * w];
    for c in 0..w {
        for j in 0..c {
            unit[j * w + c] = pivots[c * m + first + j];
        }
    }
    for (i, line) in trailing.chunks_exact_mut(m).enumerate() {
        let line = &mut line[first..first + w];
        for j in 0..w {
            let (solved, rest) = line.split_at_mut(j + 1);
            let u = solved[j];
            for (value, l) in rest.iter_mut().zip(&unit[j * w + j + 1..(j + 1) * w]) {
                *value -= u * l;
            }
            columns[j * r + i] = u / d[j];
        }
    }
    // Rank-w update by tiles of trailing columns. Each entry still receives its
    // columns in increasing order, four per pass, whatever the tile.
    for start in (0..r).step_by(TILE) {
        for (i, line) in trailing.chunks_exact_mut(m).enumerate().skip(start) {
            let end = (i + 1).min(start + TILE);
            let (u, tail) = line[first..].split_at_mut(w);
            let tail = &mut tail[start..end];
            let column = |c: usize| &columns[c * r + start..c * r + end];
            let mut c = 0;
            while c + 4 <= w {
                let (u0, u1, u2, u3) = (u[c], u[c + 1], u[c + 2], u[c + 3]);
                let lines = column(c)
                    .iter()
                    .zip(column(c + 1))
                    .zip(column(c + 2))
                    .zip(column(c + 3));
                for (t, (((l0, l1), l2), l3)) in tail.iter_mut().zip(lines) {
                    *t -= (u0 * l0 + u1 * l1) + (u2 * l2 + u3 * l3);
                }
                c += 4;
            }
            while c < w {
                for (t, l) in tail.iter_mut().zip(column(c)) {
                    *t -= u[c] * l;
                }
                c += 1;
            }
        }
    }
    for (i, line) in trailing.chunks_exact_mut(m).enumerate() {
        for (c, l) in line[first..first + w].iter_mut().enumerate() {
            *l = columns[c * r + i];
        }
    }
}

/// Factorizes, or returns `Err` if the matrix needs the pivoted dense path:
/// with the original index of a numerically zero pivot, or `None` for growth.
pub(crate) fn factorize(
    lower: &SparseMatrix,
    plan: &mut FactorPlan,
    max_growth: Real,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Result<SparseLdlt, Option<usize>>> {
    check()?;
    let n = lower.rows();
    let equil = equilibrate(lower);
    let mut matrix = lower.clone();
    for i in 0..n {
        for p in lower.row_offsets()[i]..lower.row_offsets()[i + 1] {
            matrix.values[p] = lower.values()[p] * equil[i] * equil[lower.column_indices()[p]];
        }
    }
    let scale = magnitude(matrix.values());
    matrix.values.iter_mut().for_each(|v| *v /= scale);
    finite(matrix.values())?;

    let (permutation, mut blocks, entries) = plan.blocks(lower);
    let owner = owners(n, &blocks);
    let mut d = vec![0.0; n];
    let mut growth: Vec<Real> = vec![0.0; n];
    let mut pending: Vec<Vec<(usize, Vec<Real>)>> = vec![Vec::new(); blocks.len()];
    let mut local = vec![0; n];
    let mut columns = Vec::new();
    for b in 0..blocks.len() {
        check()?;
        let (first, w) = (blocks[b].first, blocks[b].width);
        let m = w + blocks[b].below.len();
        for k in 0..w {
            local[first + k] = k;
        }
        for (k, &unknown) in blocks[b].below.iter().enumerate() {
            local[unknown] = w + k;
        }
        let mut front = vec![0.0; m * m];
        for &(place, stored) in &entries[b] {
            front[place] += matrix.values()[stored];
        }
        for (child, schur) in std::mem::take(&mut pending[b]) {
            let child = &blocks[child];
            let size = child.width + child.below.len();
            for (i, &unknown) in child.below.iter().enumerate() {
                let source = &schur[(child.width + i) * size + child.width..];
                let target = &mut front[local[unknown] * m..(local[unknown] + 1) * m];
                for (&col, value) in child.below[..=i].iter().zip(source) {
                    target[local[col]] += value;
                }
            }
        }
        let pivots = &mut d[first..first + w];
        eliminate(&mut front, m, pivots, &mut columns);
        // Not finite, or zero at the resolution shared with the dense path.
        if let Some(k) = pivots
            .iter()
            .position(|p| !p.is_finite() || p.abs() <= cutoff(n))
        {
            return Ok(Err(pivots[k].is_finite().then(|| permutation[first + k])));
        }
        let mut l = Vec::with_capacity(m * w);
        for i in 0..m {
            l.extend_from_slice(&front[i * m..i * m + w]);
        }
        for i in 0..m {
            let unknown = if i < w {
                growth[first + i] += pivots[i].abs();
                first + i
            } else {
                blocks[b].below[i - w]
            };
            for c in 0..w.min(i) {
                growth[unknown] += l[i * w + c] * l[i * w + c] * pivots[c].abs();
            }
        }
        blocks[b].l = l;
        if let Some(&next) = blocks[b].below.first() {
            pending[owner[next]].push((b, front));
        }
    }
    // The comparison also rejects NaN.
    if !growth.iter().all(|&g| g <= max_growth) {
        return Ok(Err(None));
    }
    let positive = d.iter().filter(|&&v| v > 0.0).count();
    let smallest = d.iter().fold(Real::INFINITY, |m, v| m.min(v.abs()));
    let info = FactorInfo {
        inertia: Some((positive, n - positive, 0)),
        min_pivot_ratio: (n > 0).then(|| smallest / magnitude(&d)),
        singular_dofs: Vec::new(),
    };
    Ok(Ok(SparseLdlt {
        permutation,
        blocks,
        d,
        equil,
        scale,
        matrix,
        info,
    }))
}

/// `y ← y − l·x` in every lane.
fn subtract<const N: usize>(y: &mut [Real; N], l: Real, x: &[Real; N]) {
    for (y, x) in y.iter_mut().zip(x) {
        *y -= l * x;
    }
}

impl SparseLdlt {
    /// Solves `N` balanced systems in place, in original order. The lanes share
    /// one pass over L and round exactly as `N` separate solutions.
    fn substitute<const N: usize>(&self, y: &mut [[Real; N]]) {
        let mut x: Vec<[Real; N]> = self.permutation.iter().map(|&i| y[i]).collect();
        for block in &self.blocks {
            let w = block.width;
            for k in 0..w {
                for j in 0..k {
                    let value = x[block.first + j];
                    subtract(&mut x[block.first + k], block.l[k * w + j], &value);
                }
            }
            for (line, &i) in block.l[w * w..].chunks_exact(w).zip(&block.below) {
                let mut sum = [0.0; N];
                for (l, v) in line.iter().zip(&x[block.first..block.first + w]) {
                    for (s, v) in sum.iter_mut().zip(v) {
                        *s += l * v;
                    }
                }
                subtract(&mut x[i], 1.0, &sum);
            }
        }
        for (v, d) in x.iter_mut().zip(&self.d) {
            v.iter_mut().for_each(|v| *v /= d);
        }
        for block in self.blocks.iter().rev() {
            let w = block.width;
            for (line, &i) in block.l[w * w..].chunks_exact(w).zip(&block.below) {
                let value = x[i];
                for (l, v) in line.iter().zip(&mut x[block.first..block.first + w]) {
                    subtract(v, *l, &value);
                }
            }
            for k in (0..w).rev() {
                let value = x[block.first + k];
                for j in 0..k {
                    subtract(&mut x[block.first + j], block.l[k * w + j], &value);
                }
            }
        }
        for (&i, v) in self.permutation.iter().zip(x) {
            y[i] = v;
        }
    }

    /// Solves columns `rhs..rhs + N` of `b` into `result`.
    fn solve_columns<const N: usize>(&self, b: &DMat, rhs: usize, result: &mut DMat) {
        let (n, cols) = (self.d.len(), b.cols());
        let scales: [Real; N] =
            std::array::from_fn(|c| magnitude_iter((0..n).map(|i| b.values()[i * cols + rhs + c])));
        let balanced: Vec<[Real; N]> = (0..n)
            .map(|i| {
                std::array::from_fn(|c| {
                    (b.values()[i * cols + rhs + c] / scales[c]) * self.equil[i]
                })
            })
            .collect();
        let mut y = balanced.clone();
        self.substitute(&mut y);
        // One refinement step: recovers the digits lost without interchanges.
        let mut residual = balanced;
        for i in 0..n {
            for (j, value) in row(&self.matrix, i) {
                subtract(&mut residual[i], value, &y[j]);
                if i != j {
                    subtract(&mut residual[j], value, &y[i]);
                }
            }
        }
        self.substitute(&mut residual);
        for (i, (v, correction)) in y.iter().zip(&residual).enumerate() {
            for c in 0..N {
                result.values[i * cols + rhs + c] =
                    scale_back(v[c] + correction[c], self.equil[i], scales[c], self.scale);
            }
        }
    }
}

impl SymFactorization for SparseLdlt {
    fn info(&self) -> &FactorInfo {
        &self.info
    }
    fn uses_2x2_pivots(&self) -> Option<bool> {
        Some(false)
    }
    fn solve_in_place(&self, b: &mut DMat) -> EResult<()> {
        self.solve_in_place_with_check(b, &mut || Ok(()))
    }
    fn solve_in_place_with_check(
        &self,
        b: &mut DMat,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<()> {
        check()?;
        let n = self.d.len();
        size(b.rows(), n)?;
        if n == 0 {
            return Ok(());
        }
        let cols = b.cols();
        let mut result = b.clone();
        let mut rhs = 0;
        while rhs < cols {
            check()?;
            if rhs + LANES <= cols {
                self.solve_columns::<LANES>(b, rhs, &mut result);
                rhs += LANES;
            } else {
                self.solve_columns::<1>(b, rhs, &mut result);
                rhs += 1;
            }
        }
        finite(&result.values)?;
        *b = result;
        Ok(())
    }
}

/// Lower triangle worth factorizing sparse, if any.
pub(crate) fn candidate(matrix: &crate::SymMatrix) -> Option<&SparseMatrix> {
    matrix.lower().filter(|lower| lower.rows() >= MIN_ORDER)
}

/// Below this order the dense reference is as fast and keeps its pivoting.
const MIN_ORDER: usize = 96;
