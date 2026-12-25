//! Displacements that a solution visits, as sums of a few orthonormal ones.
//!
//! The vectors satisfy `vᵢᵀ K vⱼ = δᵢⱼ`: the coefficients of a displacement measure its
//! strain energy, and what is left out is known in that measure.

use super::matrices::times;
use super::modes::{dot, Elastic};
use crate::finite;
use crate::patterns::multiply;
use engine_assembly::LinearSystem;
use engine_core::math;
use engine_core::{EResult, Real};
use engine_linalg::{LinAlgBackend, SparseMatrix};

/// Displacements that [`Basis::add_block`] takes at once.
pub(super) const BLOCK: usize = 8;

#[derive(Clone, Debug, Default)]
pub(super) struct Basis {
    /// Free displacements.
    pub vectors: Vec<Vec<Real>>,
    /// `K v`; empty after [`Self::compress`], which ends its growth.
    pub forces: Vec<Vec<Real>>,
}

/// Square root of `uᵀ K u`, twice the strain energy, from `K u`.
pub(super) fn energy_norm(u: &[Real], force: &[Real]) -> Real {
    math::sqrt(dot(u, force).max(0.0))
}

impl Basis {
    pub fn len(&self) -> usize {
        self.vectors.len()
    }

    /// Coefficients of `u`. If what is left passes `tolerance`, in [`energy_norm`], its
    /// direction joins the basis.
    pub fn add(
        &mut self,
        stiffness: &SparseMatrix,
        u: Vec<Real>,
        tolerance: Real,
    ) -> EResult<Vec<Real>> {
        self.settle(stiffness, u, Vec::new(), tolerance)
    }

    /// [`Self::add`] for several displacements, at most [`BLOCK`], each one with its
    /// tolerance. It goes through the vectors only once for all of them.
    pub fn add_block(
        &mut self,
        stiffness: &SparseMatrix,
        block: &[(Vec<Real>, Real)],
    ) -> EResult<Vec<Vec<Real>>> {
        let rows = block.first().map_or(0, |(u, _)| u.len());
        let mut lanes = vec![[0.0; BLOCK]; rows];
        for (lane, (u, _)) in block.iter().enumerate() {
            for (row, value) in lanes.iter_mut().zip(u) {
                row[lane] = *value;
            }
        }
        let mut parts = Vec::with_capacity(self.len());
        for (v, f) in self.vectors.iter().zip(&self.forces) {
            let mut part = [0.0; BLOCK];
            for (row, f) in lanes.iter().zip(f) {
                for (sum, u) in part.iter_mut().zip(row) {
                    *sum += f * u;
                }
            }
            for (row, v) in lanes.iter_mut().zip(v) {
                for (u, part) in row.iter_mut().zip(&part) {
                    *u -= part * v;
                }
            }
            parts.push(part);
        }
        let mut found = Vec::with_capacity(block.len());
        for (lane, (_, tolerance)) in block.iter().enumerate() {
            let left = lanes.iter().map(|row| row[lane]).collect();
            let known = parts.iter().map(|part| part[lane]).collect();
            found.push(self.settle(stiffness, left, known, *tolerance)?);
        }
        Ok(found)
    }

    /// Finishes [`Self::add`]. `u` does not have the vectors of `coefficients` any more.
    fn settle(
        &mut self,
        stiffness: &SparseMatrix,
        mut u: Vec<Real>,
        mut coefficients: Vec<Real>,
        tolerance: Real,
    ) -> EResult<Vec<Real>> {
        let known = coefficients.len();
        coefficients.resize(self.len(), 0.0);
        self.remove(&mut u, &mut coefficients, known);
        let left = energy_norm(&u, &times(stiffness, &u)?);
        finite(&[left])?;
        if left <= tolerance {
            return Ok(coefficients);
        }
        // A new vector needs a second pass, which removes the rounding of the first one.
        self.remove(&mut u, &mut coefficients, 0);
        let mut force = times(stiffness, &u)?;
        let norm = energy_norm(&u, &force);
        finite(&[norm])?;
        if norm > tolerance {
            for value in u.iter_mut().chain(&mut force) {
                *value /= norm;
            }
            self.vectors.push(u);
            self.forces.push(force);
            coefficients.push(norm);
        }
        Ok(coefficients)
    }

    /// Takes from `u` its parts along the vectors, from the one in the position `first`.
    fn remove(&self, u: &mut [Real], coefficients: &mut [Real], first: usize) {
        let vectors = self.vectors.iter().zip(&self.forces);
        for (sum, (v, f)) in coefficients.iter_mut().zip(vectors).skip(first) {
            let part = dot(f, u);
            *sum += part;
            for (u, v) in u.iter_mut().zip(v) {
                *u -= part * v;
            }
        }
    }

    /// The same displacements, given by their coefficients, in fewer vectors: those of
    /// greatest energy first, until what is left of all of them is below `tolerance` times
    /// the greatest. Returns the new coefficients.
    pub fn compress(&mut self, columns: &mut [Vec<Real>], tolerance: Real) -> Vec<Vec<Real>> {
        let size = self.len();
        columns.iter_mut().for_each(|c| c.resize(size, 0.0));
        let mut found = vec![Vec::new(); columns.len()];
        let mut turned: Vec<Vec<Real>> = Vec::new();
        let mut limit = 0.0;
        for step in 0..size {
            let (mut widest, mut square) = (0, 0.0);
            for (i, column) in columns.iter().enumerate() {
                let own = dot(column, column);
                if own > square {
                    (widest, square) = (i, own);
                }
            }
            if step == 0 {
                limit = tolerance * tolerance * square;
            }
            if square <= limit {
                break;
            }
            let mut axis = columns[widest].clone();
            for known in &turned {
                let part = dot(known, &axis);
                axis.iter_mut().zip(known).for_each(|(a, k)| *a -= part * k);
            }
            let norm = math::sqrt(dot(&axis, &axis));
            axis.iter_mut().for_each(|a| *a /= norm);
            for (column, found) in columns.iter_mut().zip(&mut found) {
                let part = dot(&axis, column);
                column
                    .iter_mut()
                    .zip(&axis)
                    .for_each(|(c, a)| *c -= part * a);
                found.push(part);
            }
            turned.push(axis);
        }
        let sum = |vectors: &[Vec<Real>], axis: &Vec<Real>| {
            let mut sum = vec![0.0; vectors.first().map_or(0, Vec::len)];
            for (vector, part) in vectors.iter().zip(axis) {
                sum.iter_mut().zip(vector).for_each(|(s, v)| *s += part * v);
            }
            sum
        };
        self.vectors = turned.iter().map(|axis| sum(&self.vectors, axis)).collect();
        self.forces = Vec::new();
        found
    }

    /// The elastic patterns of its vectors: the supports carry `K u`, and no load of their own.
    pub fn patterns<B: LinAlgBackend>(&self, system: &LinearSystem<B>) -> EResult<Vec<Elastic>> {
        let constraints = system.constraints();
        let pattern = |free: &Vec<Real>| {
            let mut force = multiply(system.stiffness(), &constraints.expand(free)?)?;
            for (value, prescribed) in force.iter_mut().zip(constraints.prescribed_values()) {
                if prescribed.is_some() {
                    *value = 0.0;
                }
            }
            Ok(Elastic {
                free: free.clone(),
                force,
            })
        };
        self.vectors.iter().map(pattern).collect()
    }
}
