//! Fast nonlinear analysis: the motion of [`super::nonlinear_history`] as a sum of a few Ritz
//! vectors.
//!
//! With `u = u₀ + Φ q` and u₀ the equilibrium with gravity, the equations are the same ones
//! times Φᵀ. What is linear becomes small constant matrices, and only the elements that are
//! not linear are evaluated, so a step does not depend on the size of the structure.
//!
//! The vectors are `K⁻¹ f`, with K the stiffness after gravity and `f` each load, the inertia
//! of each ground motion, and every force that a damper or an element that is not linear can
//! make: what they do statically is exact. Then come the slowest modes and, if there is still
//! room, `K⁻¹ M` times the previous ones, up to the number given. They satisfy `φᵢᵀ K φⱼ = δᵢⱼ`, which does not need a mass in every node.
//! With as many vectors as displacements it is the direct integration.
//!
//! The rest of the equations, those that the vectors do not see, say how far the motion is from
//! it: [`Space::unrepresented`].
//! Derivation in `provenance/ENG-ANL-018.md`.

use super::basis::{energy_norm, Basis};
use super::damping::Elongation;
use super::invalid;
use super::matrices::{entries_of, lower, times};
use super::modes::{dot, solve};
use super::nonlinear_history::{Forces, Motion, Space, State};
use super::ritz_error::next;
use crate::finite;
use crate::newton::{Act, NewtonSystem};
use engine_contracts::{CaseRef, Moving, SystemView};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_linalg::{
    DMat, FactorInfo, LinAlgBackend, ModeCount, ReferenceBackend, SparseMatrix, SymFactorization,
    SymMatrix, Triplet,
};
use std::rc::Rc;

/// Part of a vector, in energy norm, that the previous ones must leave for it to be a new one.
const NEW: Real = 1e-7;

/// Displacements with mass, over the modes wanted, up to which every mode is found at once.
const FEW: usize = 4;

/// Displacements with mass up to which finding every mode takes less than about a second.
const ALL_MODES: usize = 300;

/// Displacements of an element: those with gravity, and one row per displacement with what
/// each vector moves it.
struct Part {
    start: Vec<Real>,
    rows: Vec<Vec<Real>>,
}

/// Coordinates of the Ritz vectors.
pub(super) struct Reduced<'a, B> {
    system: &'a mut NewtonSystem<B>,
    /// The vectors and `K φ`, to read the coordinates of a displacement.
    basis: Basis,
    /// Free displacements with gravity, the forces of the elements there, and their histories.
    start: Vec<Real>,
    held: Vec<Real>,
    states: Vec<Vec<Real>>,
    /// Stiffness there of the elements that are not linear.
    tangents: Vec<DMat>,
    /// Vectors that are not modes: what the forces do statically.
    fixed: usize,
    /// The slowest modes found, in order.
    modes: Vec<Vec<Real>>,
    /// The stiffness after gravity, its lower triangle, and its factorization.
    tangent: SymMatrix,
    lower: SparseMatrix,
    factor: Box<dyn SymFactorization>,
    /// Mass and damping over the free displacements.
    whole: Motion,
    /// Forces and stiffness of what is linear.
    constant: Vec<Real>,
    stiffness: SparseMatrix,
    parts: Vec<Part>,
    /// Factorization that [`Corrected`] starts from.
    base: Option<Rc<Base>>,
}

impl<'a, B: LinAlgBackend> Reduced<'a, B> {
    /// From the accepted equilibrium, for these forces over the free displacements. Without a
    /// number of vectors, [`next`] of what the forces need.
    pub fn new(
        system: &'a mut NewtonSystem<B>,
        motion: Motion,
        loads: &[Vec<Real>],
        count: Option<usize>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        let start = system.linear.accepted_displacement().to_vec();
        let evaluation = system.evaluate(&start, &[], &[], check)?;
        let tangent = system.tangent(&evaluation)?;
        let factor = system.linear.factorize_tangent(&tangent, check)?;
        let stiffness = lower(&tangent)?;
        let constraints = system.linear.constraints();
        let mut forces = loads.to_vec();
        for (_, damper) in &motion.dampers {
            let mut force = vec![0.0; start.len()];
            damper.terms.iter().for_each(|&(i, c)| force[i] += c);
            forces.push(force);
        }
        for (location, tangent) in system.locations().zip(&evaluation.tangents) {
            for column in tangent.values().chunks_exact(tangent.cols().max(1)) {
                let mut force = vec![0.0; system.linear.dof_map().len()];
                for (at, value) in location.iter().zip(column) {
                    force[at.0 as usize] += value;
                }
                forces.push(constraints.project_force(&force)?);
            }
        }
        forces.retain(|force| force.iter().any(|f| *f != 0.0));

        let mut basis = Basis::default();
        for (u, force) in solve(factor.as_ref(), &forces, check)?
            .into_iter()
            .zip(&forces)
        {
            let size = energy_norm(&u, force);
            basis.add(&stiffness, u, NEW * size)?;
        }
        let exact = count.is_some();
        let count = count.unwrap_or_else(|| next(basis.len()));
        if basis.len() > count {
            return Err(invalid(&format!(
                "the loads, the motions, and what is not linear need {} Ritz vectors or more.",
                basis.len()
            )));
        }
        let held = constraints.project_force(&evaluation.internal)?;
        let mut found = Self {
            stiffness: SparseMatrix::from_triplets(0, 0, &[])?,
            constant: Vec::new(),
            parts: Vec::new(),
            base: None,
            fixed: basis.len(),
            modes: Vec::new(),
            tangents: evaluation.tangents,
            states: system.accepted_states.clone(),
            start,
            held,
            tangent,
            lower: stiffness,
            factor,
            whole: motion,
            basis,
            system,
        };
        found.grow(count, exact, check)?;
        Ok(found)
    }

    /// Adds vectors up to a number, or all that there are: the slowest modes that it does not
    /// have, and then `K⁻¹ M` times every vector. If it is not `exact`, in a large structure it
    /// looks for modes only once, because that is what takes longest.
    pub fn grow(
        &mut self,
        count: usize,
        exact: bool,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<()> {
        let Self {
            basis,
            lower,
            factor,
            whole,
            ..
        } = self;
        let massive = heavy(&whole.mass);
        let mut wanted = count.saturating_sub(self.fixed);
        if !exact && massive.len() > ALL_MODES {
            wanted = match self.modes.len() {
                0 => wanted.min((massive.len() / FEW).saturating_sub(2)),
                known => known,
            };
        }
        if self.modes.len() < wanted {
            self.modes = slowest(
                &self.tangent,
                factor.as_ref(),
                &whole.mass,
                &massive,
                wanted,
                check,
            )?;
        }
        // If they are all known, only those asked for.
        let known = self.modes.len();
        let taken = if known == massive.len() {
            wanted
        } else {
            known
        };
        for shape in self.modes.iter().take(taken) {
            if basis.len() < count {
                let size = energy_norm(shape, &times(lower, shape)?);
                basis.add(lower, shape.clone(), NEW * size)?;
            }
        }
        let mut used = 0;
        while used < basis.len() && basis.len() < count {
            let last = basis.len();
            let inertia = basis.vectors[used..].iter();
            let inertia = inertia.map(|v| times(&whole.mass, v));
            let forces = inertia.collect::<EResult<Vec<_>>>()?;
            for (u, force) in solve(factor.as_ref(), &forces, check)?
                .into_iter()
                .zip(&forces)
            {
                if basis.len() < count {
                    let size = energy_norm(&u, force);
                    basis.add(lower, u, NEW * size)?;
                }
            }
            used = last;
        }
        self.project_elements()
    }

    /// Leaves only the first vectors.
    pub fn keep(&mut self, count: usize) -> EResult<()> {
        self.basis.vectors.truncate(count);
        self.basis.forces.truncate(count);
        self.project_elements()
    }

    /// Back to the equilibrium with gravity.
    pub fn restart(&mut self) -> EResult<()> {
        self.system.accepted_states.clone_from(&self.states);
        self.system.linear.accept(&self.start)
    }

    /// The same matrix as [`Space::factorize`], as a change of a kept factorization. `None` if
    /// that one is not positive definite.
    fn corrected(
        &mut self,
        motion: &Motion,
        factors: [Real; 2],
        slopes: &[Real],
        tangents: &[DMat],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Option<Corrected>> {
        let kept = self.base.take().filter(|b| b.factors == factors);
        let base = match kept {
            Some(base) => base,
            None => {
                let sum = self.lower_sum(motion, factors, slopes, &self.tangents);
                finite(&sum)?;
                let Some(factor) = Triangle::new(self.len(), &sum) else {
                    return Ok(None);
                };
                let elements = self.parts.iter().flat_map(|p| p.rows.iter().cloned());
                let dampers = motion.dampers.iter();
                let dampers = dampers.map(|(_, d)| d.terms.iter().map(|t| t.1).collect());
                let rows: Vec<Vec<Real>> = elements.chain(dampers).collect();
                let moved = solve(&factor, &rows, check)?;
                let small = rows.iter().map(|row| project(&moved, row)).collect();
                Rc::new(Base {
                    factors,
                    slopes: slopes.to_vec(),
                    factor,
                    rows,
                    moved,
                    small,
                })
            }
        };
        self.base = Some(Rc::clone(&base));
        let mut change = Vec::with_capacity(base.rows.len());
        for (now, rest) in tangents.iter().zip(&self.tangents) {
            let first = change.len();
            let cols = now.cols().max(1);
            let rows = now.values().chunks_exact(cols);
            for (now, rest) in rows.zip(rest.values().chunks_exact(cols)) {
                let pairs = now.iter().zip(rest).enumerate();
                let pairs = pairs.map(|(k, (a, b))| (first + k, a - b));
                change.push(pairs.filter(|(_, d)| *d != 0.0).collect::<Vec<_>>());
            }
        }
        for (now, rest) in slopes.iter().zip(&base.slopes) {
            let own = (change.len(), factors[1] * (now - rest));
            change.push(if own.1 == 0.0 { vec![] } else { vec![own] });
        }
        let size = change.len();
        let matrix = if change.iter().all(Vec::is_empty) {
            None
        } else {
            let mut matrix = vec![0.0; size * size];
            for (i, (row, change)) in matrix.chunks_exact_mut(size).zip(&change).enumerate() {
                for (k, d) in change {
                    for (sum, g) in row.iter_mut().zip(&base.small[*k]) {
                        *sum += d * g;
                    }
                }
                row[i] += 1.0;
            }
            finite(&matrix)?;
            Some(DMat::new(size, size, matrix)?)
        };
        Ok(Some(Corrected {
            base,
            change,
            matrix,
        }))
    }

    /// `K + m·M + c·C`, its lower triangle row by row.
    fn lower_sum(
        &self,
        motion: &Motion,
        [m, c]: [Real; 2],
        slopes: &[Real],
        tangents: &[DMat],
    ) -> Vec<Real> {
        let n = self.len();
        // Every matrix has the whole triangle, row by row.
        let linear = self.stiffness.values().iter().zip(motion.mass.values());
        let mut sum: Vec<_> = linear
            .zip(motion.viscous.values())
            .map(|((k, mass), viscous)| k + m * mass + c * viscous)
            .collect();
        let mut add = |left: &[Real], right: &[Real]| {
            for ((row, a), start) in left.iter().enumerate().zip(starts(n)) {
                for (sum, b) in sum[start..].iter_mut().zip(&right[..=row]) {
                    *sum += a * b;
                }
            }
        };
        for (part, tangent) in self.parts.iter().zip(tangents) {
            for (row, k) in part
                .rows
                .iter()
                .zip(tangent.values().chunks_exact(tangent.cols().max(1)))
            {
                if k.iter().all(|k| *k == 0.0) {
                    continue;
                }
                let mut pulled = vec![0.0; n];
                for (other, k) in part.rows.iter().zip(k).filter(|(_, k)| **k != 0.0) {
                    for (sum, moved) in pulled.iter_mut().zip(other) {
                        *sum += k * moved;
                    }
                }
                add(row, &pulled);
            }
        }
        for (slope, (_, damper)) in slopes.iter().zip(&motion.dampers) {
            let along: Vec<_> = damper.terms.iter().map(|t| t.1).collect();
            let pulled: Vec<_> = along.iter().map(|v| c * slope * v).collect();
            add(&along, &pulled);
        }
        sum
    }

    /// The elements over the vectors.
    fn project_elements(&mut self) -> EResult<()> {
        let system = &*self.system;
        let constraints = system.linear.constraints();
        let vectors = &self.basis.vectors;
        let mut parts: Vec<_> = Vec::new();
        let global = constraints.expand(&self.start)?;
        for location in system.locations() {
            parts.push(Part {
                start: location.iter().map(|i| global[i.0 as usize]).collect(),
                rows: vec![Vec::with_capacity(vectors.len()); location.len()],
            });
        }
        let still = constraints.expand(&vec![0.0; self.start.len()])?;
        for vector in vectors {
            let global = constraints.expand(vector)?;
            for (location, part) in system.locations().zip(&mut parts) {
                for (i, row) in location.iter().zip(&mut part.rows) {
                    row.push(global[i.0 as usize] - still[i.0 as usize]);
                }
            }
        }
        let constant = system.linear.global_internal_force(&self.start)?;
        self.constant = project(vectors, &constraints.project_force(&constant)?);
        self.stiffness = congruent(&lower(system.linear.reduced_stiffness())?, vectors)?;
        self.parts = parts;
        self.base = None;
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.basis.vectors.len()
    }

    /// Generalized forces of some forces over the free displacements.
    pub fn project(&self, force: &[Real]) -> Vec<Real> {
        project(&self.basis.vectors, force)
    }

    /// Coordinates of a velocity or an acceleration.
    pub fn coordinates(&self, free: &[Real]) -> Vec<Real> {
        project(&self.basis.forces, free)
    }

    /// The mass and the damping for the coordinates.
    pub fn motion(&self) -> EResult<Motion> {
        let whole = &self.whole;
        let modes = whole.modes.iter();
        let dampers = whole.dampers.iter();
        Ok(Motion {
            mass: congruent(&whole.mass, &self.basis.vectors)?,
            viscous: congruent(&whole.viscous, &self.basis.vectors)?,
            modes: modes.map(|(rate, m)| (*rate, self.project(m))).collect(),
            groups: whole
                .groups
                .iter()
                .map(|own| {
                    let own = own.as_ref();
                    own.map(|m| congruent(m, &self.basis.vectors)).transpose()
                })
                .collect::<EResult<_>>()?,
            dampers: dampers
                .map(|(exponent, damper)| {
                    let along = self.basis.vectors.iter().map(|v| {
                        let terms = damper.terms.iter();
                        terms.map(|&(i, c)| c * v[i]).sum::<Real>()
                    });
                    let own = Elongation {
                        coefficient: damper.coefficient,
                        terms: along.enumerate().collect(),
                    };
                    (*exponent, own)
                })
                .collect(),
        })
    }

    /// Free displacements of some coordinates.
    pub fn sum(&self, q: &[Real]) -> Vec<Real> {
        let mut free = vec![0.0; self.start.len()];
        for (vector, q) in self.basis.vectors.iter().zip(q) {
            free.iter_mut().zip(vector).for_each(|(u, v)| *u += q * v);
        }
        free
    }
}

/// Displacements with mass.
pub(super) fn heavy(mass: &SparseMatrix) -> Vec<usize> {
    let own = |row: &usize| entries_of(mass, *row).any(|(col, m)| col == *row && m > 0.0);
    (0..mass.rows()).filter(own).collect()
}

/// Slowest modes, at least `count` of them. None if the mass does not have that many: then its shapes are all needed.
fn slowest(
    stiffness: &SymMatrix,
    factor: &dyn SymFactorization,
    mass: &SparseMatrix,
    massive: &[usize],
    count: usize,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Vec<Vec<Real>>> {
    if count == 0 || count >= massive.len() {
        return Ok(Vec::new());
    }
    let matrix = SymMatrix::from_lower(mass.clone())?;
    let wanted = ModeCount::WithEquals(count);
    let found =
        ReferenceBackend.sparse_lowest_modes_with_check(stiffness, &matrix, wanted, check)?;
    if let Some(found) = found {
        return Ok(columns(&found.vectors, 0..found.vectors.cols()));
    }
    let n = massive.len();
    if n > FEW * (count + 1) {
        return Ok(Vec::new());
    }
    // That method does not look for a large part of all the modes. With x in the nodes that
    // have mass and F their flexibility, `K φ = ω² M φ` is `M F M x = ω⁻² M x`, and the whole
    // shape is `K⁻¹ M x`.
    let units = massive.iter().map(|&row| {
        let mut unit = vec![0.0; mass.rows()];
        unit[row] = 1.0;
        times(mass, &unit)
    });
    let inertia = units.collect::<EResult<Vec<_>>>()?;
    let shapes = solve(factor, &inertia, check)?;
    let (mut left, mut right) = (vec![0.0; n * n], vec![0.0; n * n]);
    for row in 0..n {
        for col in 0..=row {
            let pair = [dot(&inertia[row], &shapes[col]), inertia[row][massive[col]]];
            for (matrix, value) in [&mut left, &mut right].into_iter().zip(pair) {
                matrix[n * row + col] = value;
                matrix[n * col + row] = value;
            }
        }
    }
    let [left, right] = [left, right].map(|m| SymMatrix::new(DMat::new(n, n, m)?));
    match ReferenceBackend.generalized_eigen_with_check(&left?, &right?, check) {
        Ok(all) => {
            // All of them serve for a larger basis.
            let kept = if n <= ALL_MODES { n } else { count };
            let slow = columns(&all.vectors, (0..n).rev().take(kept));
            let whole = slow.iter().map(|x| {
                let mut shape = vec![0.0; mass.rows()];
                for (part, x) in shapes.iter().zip(x) {
                    shape.iter_mut().zip(part).for_each(|(s, p)| *s += x * p);
                }
                shape
            });
            Ok(whole.collect())
        }
        // Masses that move together, such as one away from the master of its floor.
        Err(error) if matches!(error.code, "ENG-E-0006" | "ENG-E-0010") => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn columns(matrix: &DMat, wanted: impl Iterator<Item = usize>) -> Vec<Vec<Real>> {
    let column = |c| matrix.values().iter().skip(c).step_by(matrix.cols());
    wanted.map(|c| column(c).copied().collect()).collect()
}

/// First place of each row in a triangle stored row by row.
fn starts(n: usize) -> impl Iterator<Item = usize> {
    (0..n).map(|row| row * (row + 1) / 2)
}

/// Cholesky factor `L Lᵀ` of a positive definite matrix, row by row.
struct Triangle {
    order: usize,
    values: Vec<Real>,
    info: FactorInfo,
}

impl Triangle {
    /// `None` if the matrix, given by its lower triangle, is not positive definite.
    fn new(order: usize, matrix: &[Real]) -> Option<Self> {
        let mut values = matrix.to_vec();
        for row in 0..order {
            let (above, own) = values.split_at_mut(row * (row + 1) / 2);
            for col in 0..row {
                let other = &above[col * (col + 1) / 2..][..=col];
                own[col] = (own[col] - dot(&own[..col], &other[..col])) / other[col];
            }
            let whole = own[row];
            let pivot = whole - dot(&own[..row], &own[..row]);
            if pivot.is_nan() || pivot <= NEW * NEW * whole {
                return None;
            }
            own[row] = math::sqrt(pivot);
        }
        let info = FactorInfo {
            inertia: Some((order, 0, 0)),
            min_pivot_ratio: None,
            singular_dofs: Vec::new(),
        };
        Some(Self {
            order,
            values,
            info,
        })
    }
}

impl SymFactorization for Triangle {
    fn info(&self) -> &FactorInfo {
        &self.info
    }

    fn solve_in_place(&self, b: &mut DMat) -> EResult<()> {
        if b.rows() != self.order {
            return Err(invalid("a load does not have the size of the matrix."));
        }
        let row = |row: usize| &self.values[row * (row + 1) / 2..][..=row];
        let count = b.cols();
        let mut solved = vec![0.0; b.values().len()];
        for lane in 0..count {
            let mut x: Vec<_> = b
                .values()
                .iter()
                .skip(lane)
                .step_by(count)
                .copied()
                .collect();
            for i in 0..self.order {
                x[i] = (x[i] - dot(&row(i)[..i], &x[..i])) / row(i)[i];
            }
            for i in (0..self.order).rev() {
                x[i] /= row(i)[i];
                let (before, last) = (row(i), x[i]);
                x[..i]
                    .iter_mut()
                    .zip(before)
                    .for_each(|(x, l)| *x -= last * l);
            }
            for (slot, x) in solved.iter_mut().skip(lane).step_by(count).zip(x) {
                *slot = x;
            }
        }
        *b = DMat::new(self.order, count, solved)?;
        Ok(())
    }
}

/// `A₀ = K + m·M + c·C`, with the stiffness after gravity and some slopes of the dampers.
struct Base {
    factors: [Real; 2],
    slopes: Vec<Real>,
    factor: Triangle,
    /// What moves each displacement of the elements that are not linear, and then the
    /// elongation of each damper: the rows R.
    rows: Vec<Vec<Real>>,
    /// `A₀⁻¹ Rᵀ`, one row per displacement.
    moved: Vec<Vec<Real>>,
    /// `R A₀⁻¹ Rᵀ`.
    small: Vec<Vec<Real>>,
}

/// `A₀ + Rᵀ D R`, with D what the elements and the dampers change. With `z = R A₀⁻¹ b`,
/// `G = R A₀⁻¹ Rᵀ`, and `t = D R x`, only `(I + D G) t = D z` is left, whose size does not
/// depend on the number of vectors.
struct Corrected {
    base: Rc<Base>,
    /// Row by row, the places and values of D.
    change: Vec<Vec<(usize, Real)>>,
    /// `I + D G`, if something changes.
    matrix: Option<DMat>,
}

impl SymFactorization for Corrected {
    fn info(&self) -> &FactorInfo {
        self.base.factor.info()
    }

    fn solve_in_place(&self, b: &mut DMat) -> EResult<()> {
        self.base.factor.solve_in_place(b)?;
        let Some(matrix) = &self.matrix else {
            return Ok(());
        };
        let lanes = b.cols();
        let mut own = b.values().to_vec();
        for lane in 0..lanes {
            let x: Vec<_> = own.iter().skip(lane).step_by(lanes).copied().collect();
            let z: Vec<_> = self.base.rows.iter().map(|row| dot(row, &x)).collect();
            let right = self.change.iter();
            let right: Vec<_> = right
                .map(|row| row.iter().map(|(k, d)| d * z[*k]).sum())
                .collect();
            let right = DMat::new(right.len(), 1, right)?;
            let forces = ReferenceBackend.solve_dense(matrix, &right)?;
            for (moved, t) in self.base.moved.iter().zip(forces.values()) {
                for (x, u) in own.iter_mut().skip(lane).step_by(lanes).zip(moved) {
                    *x -= t * u;
                }
            }
        }
        *b = DMat::new(b.rows(), lanes, own)?;
        Ok(())
    }
}

fn project(vectors: &[Vec<Real>], force: &[Real]) -> Vec<Real> {
    vectors.iter().map(|v| dot(v, force)).collect()
}

/// `Φᵀ A Φ`, with every entry of its lower triangle.
fn congruent(matrix: &SparseMatrix, vectors: &[Vec<Real>]) -> EResult<SparseMatrix> {
    let n = vectors.len();
    let mut entries = Vec::with_capacity(n * (n + 1) / 2);
    for (row, vector) in vectors.iter().enumerate() {
        let moved = times(matrix, vector)?;
        entries.extend(vectors[..=row].iter().enumerate().map(|(col, v)| Triplet {
            row,
            col,
            value: dot(v, &moved),
        }));
    }
    SparseMatrix::from_triplets(n, n, &entries)
}

impl<B: LinAlgBackend> Space<B> for Reduced<'_, B> {
    fn evaluate(
        &mut self,
        q: &[Real],
        cases: &[(CaseRef, Real)],
        // Only isolators, springs, and beds work here: none has a damping of its own.
        _: &Moving<'_>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Forces> {
        check()?;
        let mut elements = times(&self.stiffness, q)?;
        for (sum, constant) in elements.iter_mut().zip(&self.constant) {
            *sum += constant;
        }
        let mut tangents = Vec::with_capacity(self.parts.len());
        let mut states = Vec::with_capacity(self.parts.len());
        let mut acts = Vec::with_capacity(self.parts.len());
        for (index, part) in self.parts.iter().enumerate() {
            let rows = part.start.iter().zip(&part.rows);
            let u: Vec<_> = rows.map(|(start, row)| start + dot(row, q)).collect();
            let response = self.system.respond(index, &u, cases)?;
            for (row, force) in part.rows.iter().zip(&response.internal_force) {
                for (sum, moved) in elements.iter_mut().zip(row) {
                    *sum += force * moved;
                }
            }
            tangents.push(response.tangent);
            states.push(response.trial_state);
            acts.push(Act {
                u,
                force: response.internal_force,
                damping: vec![],
            });
        }
        Ok(Forces {
            elements,
            damping: vec![0.0; q.len()],
            tangents,
            states,
            acts,
        })
    }

    fn factorize(
        &mut self,
        motion: &Motion,
        [m, c]: [Real; 2],
        slopes: &[Real],
        tangents: &[DMat],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Box<dyn SymFactorization>> {
        let n = self.len();
        if n > self.parts.iter().map(|p| p.rows.len()).sum::<usize>() + slopes.len() {
            if let Some(factor) = self.corrected(motion, [m, c], slopes, tangents, check)? {
                return Ok(Box::new(factor));
            }
        }
        let sum = self.lower_sum(motion, [m, c], slopes, tangents);
        check()?;
        finite(&sum)?;
        if let Some(factor) = Triangle::new(n, &sum) {
            return Ok(Box::new(factor));
        }
        // Something loses its strength faster than the inertia holds it.
        let mut full = vec![0.0; n * n];
        for (row, start) in starts(n).enumerate() {
            for col in 0..=row {
                full[n * row + col] = sum[start + col];
                full[n * col + row] = sum[start + col];
            }
        }
        let matrix = SymMatrix::new(DMat::new(n, n, full)?)?;
        ReferenceBackend.factorize_with_check(&matrix, check)
    }

    fn accept(&mut self, _: &[Real], states: Vec<Vec<Real>>) -> EResult<()> {
        self.system.accepted_states = states;
        Ok(())
    }

    fn whole(
        &mut self,
        state: &State,
        cases: &[(CaseRef, Real)],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<State> {
        let mut u = self.sum(&state.u);
        u.iter_mut()
            .zip(&self.start)
            .for_each(|(u, start)| *u += start);
        finite(&u)?;
        self.system.linear.accept(&u)?;
        let evaluation = self.system.evaluate(&u, cases, &[], check)?;
        let constraints = self.system.linear.constraints();
        Ok(State {
            elements: constraints.project_force(&evaluation.internal)?,
            v: self.sum(&state.v),
            a: self.sum(&state.a),
            damping: vec![],
            load: vec![],
            u,
        })
    }

    /// With `r = −(M a + D(v) + P(u) − P(u₀))`, the static displacements `K⁻¹ r` without their
    /// part along the vectors. The loads are not in `r` because the vectors have all of them.
    /// If it is zero in all instants the motion satisfies the whole equations.
    fn unrepresented(
        &self,
        whole: &State,
        q: &[Real],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Option<[Real; 2]>> {
        let inertia = times(&self.whole.mass, &whole.a)?;
        let damping = self.whole.damping(&whole.v)?;
        let mut rest: Vec<_> = (0..inertia.len())
            .map(|i| self.held[i] - whole.elements[i] - inertia[i] - damping[i])
            .collect();
        let known = self.project(&rest);
        for (force, known) in self.basis.forces.iter().zip(&known) {
            rest.iter_mut()
                .zip(force)
                .for_each(|(r, f)| *r -= known * f);
        }
        let left = solve(self.factor.as_ref(), &[rest.clone()], check)?;
        let left = left.iter().map(|u| dot(u, &rest)).sum::<Real>();
        // The vectors have a unit energy.
        Ok(Some([left.max(0.0), dot(q, q)]))
    }

    fn system(&self) -> &NewtonSystem<B> {
        self.system
    }
}
