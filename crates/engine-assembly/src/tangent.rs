//! Tangent of a system with elements that change, assembled again and again.
use crate::{assemble::location, error, size, LinearSystem};
use engine_core::{DofIndex, EResult, Real};
use engine_linalg::{DMat, LinAlgBackend, SparseMatrix, SymMatrix, Triplet};

/// Where each entry of some element blocks goes in the reduced lower triangle.
///
/// The pattern of the sum and the place of each term are found once; every assembly then
/// only adds numbers. Equivalent to [`LinearSystem::tangent_with_blocks`] but for the order
/// of the sums.
pub struct TangentPlan {
    /// Constant part, with the pattern of the sum.
    base: SparseMatrix,
    blocks: Vec<Block>,
}

struct Block {
    order: usize,
    /// Position in the block, position in storage, and coefficient.
    terms: Vec<(u32, u32, Real)>,
}

impl TangentPlan {
    /// Plan for blocks at these global locations over the stiffness of `system`. The
    /// constant part is [`LinearSystem::reduced_stiffness`]. ENG-E-0010 for indices out of
    /// range, ENG-E-0002 for repeated ones.
    pub fn new<B: LinAlgBackend>(
        system: &LinearSystem<B>,
        locations: &[&[DofIndex]],
    ) -> EResult<Self> {
        let constraints = system.constraints();
        let n = constraints.free_dofs().len();
        let constant = system.reduced_stiffness();
        let mut entries = Vec::new();
        if let Some(lower) = constant.lower() {
            for row in 0..n {
                for at in lower.row_offsets()[row]..lower.row_offsets()[row + 1] {
                    entries.push(Triplet {
                        row,
                        col: lower.column_indices()[at],
                        value: lower.values()[at],
                    });
                }
            }
        } else {
            return Err(error("ENG-E-0012", "The reduced stiffness is not sparse."));
        }
        let mut found = Vec::with_capacity(locations.len());
        for indices in locations {
            location(system.dof_map().len(), indices)?;
            let rows = indices
                .iter()
                .map(|i| constraints.free_transformation_row(*i))
                .collect::<EResult<Vec<_>>>()?;
            let mut terms = Vec::new();
            for (i, left) in rows.iter().enumerate() {
                for (j, right) in rows.iter().enumerate() {
                    for &(row, a) in *left {
                        for &(col, b) in right.iter().filter(|(col, _)| *col <= row) {
                            let (row, col) = (row.0 as usize, col.0 as usize);
                            entries.push(Triplet {
                                row,
                                col,
                                value: 0.0,
                            });
                            terms.push((i * indices.len() + j, row, col, a * b));
                        }
                    }
                }
            }
            found.push((indices.len(), terms));
        }
        let base = SparseMatrix::from_triplets(n, n, &entries)?;
        let place = |row: usize, col: usize| -> EResult<u32> {
            let start = base.row_offsets()[row];
            let columns = &base.column_indices()[start..base.row_offsets()[row + 1]];
            let at = columns.binary_search(&col);
            at.ok()
                .and_then(|at| u32::try_from(start + at).ok())
                .ok_or_else(|| error("ENG-E-0012", "Inconsistent tangent pattern."))
        };
        let blocks = found.into_iter().map(|(order, terms)| {
            let terms = terms
                .into_iter()
                .map(|(entry, row, col, a)| Ok((entry as u32, place(row, col)?, a)));
            Ok(Block {
                order,
                terms: terms.collect::<EResult<_>>()?,
            })
        });
        let blocks = blocks.collect::<EResult<_>>()?;
        Ok(Self { base, blocks })
    }

    /// Sum of `constant` times the constant part, `extra` over the pattern of the sum if
    /// there is any, and the blocks, in the order of the locations.
    /// ENG-E-0010 for another number or size of blocks or for an asymmetric one;
    /// ENG-E-0008 for nonfinite values.
    pub fn assemble<'a>(
        &self,
        constant: Real,
        extra: Option<&SparseMatrix>,
        matrices: impl ExactSizeIterator<Item = &'a DMat>,
    ) -> EResult<SymMatrix> {
        size(matrices.len(), self.blocks.len())?;
        let mut values = self.base.values().to_vec();
        if constant != 1.0 {
            values.iter_mut().for_each(|v| *v *= constant);
        }
        if let Some(extra) = extra {
            size(extra.values().len(), values.len())?;
            for (sum, value) in values.iter_mut().zip(extra.values()) {
                *sum += value;
            }
        }
        for (block, matrix) in self.blocks.iter().zip(matrices) {
            let n = block.order;
            size(matrix.rows(), n)?;
            size(matrix.cols(), n)?;
            let entries = matrix.values();
            for i in 0..n {
                for j in 0..i {
                    if entries[i * n + j] != entries[j * n + i] {
                        return Err(error("ENG-E-0010", "Nonsymmetric matrix."));
                    }
                }
            }
            for &(entry, place, a) in &block.terms {
                values[place as usize] += a * entries[entry as usize];
            }
        }
        SymMatrix::from_lower(self.base.with_values(values)?)
    }

    /// A lower triangle over the pattern of the sum, for [`Self::assemble`]. The entries that
    /// the pattern lacks are added to it.
    pub fn widen(&mut self, matrix: &SparseMatrix) -> EResult<SparseMatrix> {
        let n = self.base.rows();
        size(matrix.rows(), n)?;
        let entries = |m: &SparseMatrix, scale: Real| -> Vec<Triplet> {
            let rows = (0..n).flat_map(|row| {
                (m.row_offsets()[row]..m.row_offsets()[row + 1]).map(move |at| (row, at))
            });
            rows.map(|(row, at)| Triplet {
                row,
                col: m.column_indices()[at],
                value: scale * m.values()[at],
            })
            .collect()
        };
        let sum = |a: &SparseMatrix, x: Real, b: &SparseMatrix, y: Real| {
            let mut all = entries(a, x);
            all.extend(entries(b, y));
            SparseMatrix::from_triplets(n, n, &all)
        };
        let base = sum(&self.base, 1.0, matrix, 0.0)?;
        if base.values().len() != self.base.values().len() {
            // The old places, in the order of storage, are among the new ones.
            let mut moved = Vec::with_capacity(self.base.values().len());
            for row in 0..n {
                let start = base.row_offsets()[row];
                let columns = &base.column_indices()[start..base.row_offsets()[row + 1]];
                for at in self.base.row_offsets()[row]..self.base.row_offsets()[row + 1] {
                    let col = self.base.column_indices()[at];
                    let place = columns.partition_point(|c| *c < col);
                    moved.push((start + place) as u32);
                }
            }
            for block in &mut self.blocks {
                for (_, place, _) in &mut block.terms {
                    *place = moved[*place as usize];
                }
            }
            self.base = base;
        }
        sum(matrix, 1.0, &self.base, 0.0)
    }
}
