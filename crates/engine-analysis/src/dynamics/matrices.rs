//! Sparse matrices over the free displacements, stored as their lower triangle.

use super::damping::{DampingBlock, Elongation, Rayleigh};
use crate::finite;
use engine_assembly::assemble::assemble_matrix;
use engine_assembly::{Constraints, LinearSystem};
use engine_contracts::{MassKind, SystemView};
use engine_core::{DofIndex, EResult, Real};
use engine_linalg::{LinAlgBackend, ReferenceBackend, SparseMatrix, SymMatrix, Triplet};

/// `K` and `M` over the free displacements.
pub(super) struct Matrices {
    pub stiffness: SparseMatrix,
    pub mass: SparseMatrix,
}

impl Matrices {
    pub fn of<B: LinAlgBackend>(system: &mut LinearSystem<B>, kind: MassKind) -> EResult<Self> {
        let n = system.constraints().free_dofs().len();
        let mut mass = SymMatrix::from_lower(empty(n)?)?;
        system.mass(kind, &mut mass)?;
        Ok(Self {
            stiffness: lower(system.reduced_stiffness())?,
            mass: lower(&mass)?,
        })
    }

    /// `mass · M + stiffness · K + blocks + Σ c e eᵀ`, with `e` the elongation of a damper.
    pub fn damping(
        &self,
        constraints: &Constraints,
        rayleigh: Rayleigh,
        blocks: &[DampingBlock],
        dashpots: &[Elongation],
    ) -> EResult<SparseMatrix> {
        rayleigh.validate()?;
        let local = localized(constraints, self.mass.rows(), blocks, dashpots)?;
        combine(&[
            (rayleigh.mass, &self.mass),
            (rayleigh.stiffness, &self.stiffness),
            (1.0, &local),
        ])
    }
}

fn empty(n: usize) -> EResult<SparseMatrix> {
    SparseMatrix::from_triplets(n, n, &[])
}

/// The stored triangle, or the one of a dense matrix.
pub(super) fn lower(matrix: &SymMatrix) -> EResult<SparseMatrix> {
    if let Some(lower) = matrix.lower() {
        return Ok(lower.clone());
    }
    let n = matrix.order();
    let mut entries = Vec::new();
    for (row, values) in matrix.dense().values().chunks_exact(n.max(1)).enumerate() {
        for (col, &value) in values[..=row].iter().enumerate() {
            if value != 0.0 {
                entries.push(Triplet { row, col, value });
            }
        }
    }
    SparseMatrix::from_triplets(n, n, &entries)
}

/// Blocks and dampers over the free displacements.
pub(super) fn localized(
    constraints: &Constraints,
    n: usize,
    blocks: &[DampingBlock],
    dashpots: &[Elongation],
) -> EResult<SparseMatrix> {
    let mut entries = Vec::new();
    let pairs: Vec<_> = blocks
        .iter()
        .map(|b| (b.location.as_slice(), &b.matrix))
        .collect();
    let order = constraints.prescribed_values().len();
    let global = assemble_matrix(&mut ReferenceBackend, order, &pairs)?;
    for row in 0..order {
        for (col, value) in entries_of(&global, row) {
            for &(r, a) in constraints.free_transformation_row(DofIndex(row as u32))? {
                for &(c, b) in constraints.free_transformation_row(DofIndex(col as u32))? {
                    if r >= c {
                        entries.push(Triplet {
                            row: r.0 as usize,
                            col: c.0 as usize,
                            value: a * value * b,
                        });
                    }
                }
            }
        }
    }
    for dashpot in dashpots {
        for &(row, a) in &dashpot.terms {
            for &(col, b) in dashpot.terms.iter().filter(|t| t.0 <= row) {
                entries.push(Triplet {
                    row,
                    col,
                    value: dashpot.coefficient * a * b,
                });
            }
        }
    }
    SparseMatrix::from_triplets(n, n, &entries)
}

/// Sum of matrices, each one with its factor. A zero factor leaves its matrix out.
pub(super) fn combine(terms: &[(Real, &SparseMatrix)]) -> EResult<SparseMatrix> {
    let n = terms.first().map_or(0, |(_, m)| m.rows());
    let mut entries = Vec::new();
    for (factor, matrix) in terms.iter().filter(|(factor, _)| *factor != 0.0) {
        for row in 0..n {
            entries.extend(entries_of(matrix, row).map(|(col, value)| Triplet {
                row,
                col,
                value: factor * value,
            }));
        }
    }
    SparseMatrix::from_triplets(n, n, &entries)
}

pub(super) fn entries_of(
    matrix: &SparseMatrix,
    row: usize,
) -> impl Iterator<Item = (usize, Real)> + '_ {
    let range = matrix.row_offsets()[row]..matrix.row_offsets()[row + 1];
    let columns = matrix.column_indices()[range.clone()].iter().copied();
    columns.zip(matrix.values()[range].iter().copied())
}

pub(super) fn is_zero(matrix: &SparseMatrix) -> bool {
    matrix.values().iter().all(|v| *v == 0.0)
}

/// Product of the symmetric matrix stored as this triangle.
pub(super) fn times(lower: &SparseMatrix, x: &[Real]) -> EResult<Vec<Real>> {
    let mut result = vec![0.0; lower.rows()];
    let (offsets, columns, values) = (lower.row_offsets(), lower.column_indices(), lower.values());
    for row in 0..lower.rows() {
        let range = offsets[row]..offsets[row + 1];
        let mut sum = 0.0;
        for (&col, &value) in columns[range.clone()].iter().zip(&values[range]) {
            sum += value * x[col];
            if col != row {
                result[col] += value * x[row];
            }
        }
        result[row] += sum;
    }
    finite(&result)?;
    Ok(result)
}
