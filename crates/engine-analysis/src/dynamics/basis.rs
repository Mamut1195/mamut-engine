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
        mut u: Vec<Real>,
        tolerance: Real,
    ) -> EResult<Vec<Real>> {
        let mut coefficients = vec![0.0; self.len()];
        // The second pass removes the rounding of the first one.
        for _ in 0..2 {
            for ((sum, v), f) in coefficients.iter_mut().zip(&self.vectors).zip(&self.forces) {
                let part = dot(f, &u);
                *sum += part;
                for (u, v) in u.iter_mut().zip(v) {
                    *u -= part * v;
                }
            }
        }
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
