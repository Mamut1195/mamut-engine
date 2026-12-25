//! Numbering of the unknowns of a mesh and assembly over the free ones.
use crate::{invalid, krylov};
use engine_assembly::assemble::assemble_matrix;
use engine_contracts::DMat;
use engine_core::{Dof, DofIndex, EResult, EntityRef, Real};
use engine_linalg::{
    LinAlgBackend, ReferenceBackend, SparseMatrix, SymFactorization, SymMatrix, Triplet,
};

/// Unknowns of a mesh: which are free, and which ones each element touches.
#[derive(Debug)]
pub(crate) struct Unknowns {
    /// Equation of each unknown, or None if its value is given.
    equation: Vec<Option<usize>>,
    /// Unknown of each equation.
    pub free: Vec<usize>,
    /// Unknowns of each element, in the order of its vectors.
    pub location: Vec<Vec<usize>>,
}

impl Unknowns {
    pub fn new(count: usize, given: &[bool], location: Vec<Vec<usize>>) -> EResult<Self> {
        let free: Vec<usize> = (0..count).filter(|&i| !given[i]).collect();
        if u32::try_from(count).is_err() {
            return Err(invalid("The mesh has too many unknowns."));
        }
        let mut equation = vec![None; count];
        for (e, &i) in free.iter().enumerate() {
            equation[i] = Some(e);
        }
        Ok(Self {
            equation,
            free,
            location,
        })
    }
    pub fn count(&self) -> usize {
        self.equation.len()
    }
    pub fn gather(&self, element: usize, values: &[Real]) -> Vec<Real> {
        self.location[element].iter().map(|&i| values[i]).collect()
    }
    pub fn scatter(&self, element: usize, values: &[Real], out: &mut [Real]) {
        for (&i, v) in self.location[element].iter().zip(values) {
            out[i] += v;
        }
    }
    /// The free entries of a full vector.
    pub fn reduce(&self, full: &[Real]) -> Vec<Real> {
        self.free.iter().map(|&i| full[i]).collect()
    }

    /// Sparse symmetric matrix over the free unknowns, from exactly symmetric elements.
    pub fn assemble(&self, matrices: &[DMat]) -> EResult<SymMatrix> {
        let mut blocks = Vec::with_capacity(matrices.len());
        for (location, m) in self.location.iter().zip(matrices) {
            let kept: Vec<(usize, usize)> = location
                .iter()
                .enumerate()
                .filter_map(|(k, &i)| self.equation[i].map(|e| (k, e)))
                .collect();
            if kept.is_empty() {
                continue;
            }
            let n = m.cols();
            let values = kept
                .iter()
                .flat_map(|&(i, _)| kept.iter().map(move |&(j, _)| m.values()[i * n + j]))
                .collect();
            let indices: Vec<DofIndex> = kept.iter().map(|&(_, e)| DofIndex(e as u32)).collect();
            blocks.push((indices, DMat::new(kept.len(), kept.len(), values)?));
        }
        let borrowed: Vec<_> = blocks.iter().map(|(i, m)| (i.as_slice(), m)).collect();
        let order = self.free.len();
        let whole = assemble_matrix(&mut ReferenceBackend, order, &borrowed)?;
        let mut lower = Vec::with_capacity(whole.values().len() / 2 + order);
        for row in 0..order {
            for p in whole.row_offsets()[row]..whole.row_offsets()[row + 1] {
                let col = whole.column_indices()[p];
                if col <= row {
                    lower.push(Triplet {
                        row,
                        col,
                        value: whole.values()[p],
                    });
                }
            }
        }
        SymMatrix::from_lower(SparseMatrix::from_triplets(order, order, &lower)?)
    }

    /// Product of element matrices, not necessarily symmetric, with a free vector.
    pub fn product(&self, matrices: &[DMat], x: &[Real]) -> Vec<Real> {
        let mut full = vec![0.0; self.count()];
        for (&i, x) in self.free.iter().zip(x) {
            full[i] = *x;
        }
        let mut out = vec![0.0; self.count()];
        for (location, m) in self.location.iter().zip(matrices) {
            let local: Vec<Real> = location.iter().map(|&i| full[i]).collect();
            for (&i, row) in location.iter().zip(m.values().chunks_exact(m.cols())) {
                out[i] += row.iter().zip(&local).map(|(k, x)| k * x).sum::<Real>();
            }
        }
        self.reduce(&out)
    }
    /// Solves `Σ matrices · x = b` with a factorized symmetric matrix as a guide.
    pub fn solve(
        &self,
        matrices: &[DMat],
        guide: &dyn SymFactorization,
        b: &[Real],
        tolerance: Real,
    ) -> EResult<Vec<Real>> {
        krylov::solve(b, tolerance, &mut |x| self.product(matrices, x), &mut |r| {
            back_substitute(guide, r)
        })
    }
}

pub(crate) fn factorize(matrix: &SymMatrix) -> EResult<Box<dyn SymFactorization>> {
    ReferenceBackend.factorize(matrix)
}

pub(crate) fn back_substitute(factor: &dyn SymFactorization, b: &[Real]) -> EResult<Vec<Real>> {
    let mut x = DMat::new(b.len(), 1, b.to_vec())?;
    factor.solve_in_place(&mut x)?;
    Ok(x.values().to_vec())
}

/// Equation named by a singular factorization.
pub(crate) fn singular_equation(entities: &[EntityRef]) -> Option<usize> {
    entities.iter().find_map(|e| match e {
        EntityRef::Dof(d) => Some(d.0 as usize),
        _ => None,
    })
}

/// Displacement component of each axis.
pub(crate) const AXES: [Dof; 3] = [Dof::Ux, Dof::Uy, Dof::Uz];
