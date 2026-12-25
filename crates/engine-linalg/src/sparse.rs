//! Deterministic assembly without intermediate dense storage.
use crate::*;

/// Numerical contribution to an entry; indices counted from zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Triplet {
    /// Global row.
    pub row: usize,
    /// Global column.
    pub col: usize,
    /// Finite magnitude in that entry's units.
    pub value: Real,
}

/// Internal general CSR sparse matrix: unique columns sorted per row.
///
/// Duplicates are summed sequentially in input order, including explicit
/// zeros. O(rows + unique entries) memory; without HashMap or threads.
#[derive(Clone, Debug, PartialEq)]
pub struct SparseMatrix {
    rows: usize,
    cols: usize,
    offsets: Vec<usize>,
    columns: Vec<usize>,
    pub(crate) values: Vec<Real>,
}
impl SparseMatrix {
    /// Validates indices/finiteness and sums duplicates; ENG-E-0010/0008 on violation.
    pub fn from_triplets(rows: usize, cols: usize, entries: &[Triplet]) -> EResult<Self> {
        let len = rows
            .checked_add(1)
            .ok_or_else(|| invalid("Row count overflow."))?;
        let mut starts = alloc_vec(len, 0usize)?;
        for t in entries {
            if t.row >= rows || t.col >= cols {
                return Err(invalid("Triplet is outside assembly dimensions."));
            }
            finite(&[t.value])?;
            starts[t.row + 1] += 1;
        }
        for row in 0..rows {
            starts[row + 1] += starts[row];
        }
        // Stable distribution by row and stable sort by column: duplicates stay
        // in input order, so their sums round as in a sequential accumulation.
        let mut next = starts.clone();
        let mut sorted = alloc_vec(entries.len(), (0usize, 0.0))?;
        for t in entries {
            sorted[next[t.row]] = (t.col, t.value);
            next[t.row] += 1;
        }
        let mut result = Self {
            rows,
            cols,
            offsets: alloc_vec(len, 0usize)?,
            columns: Vec::new(),
            values: Vec::new(),
        };
        for row in 0..rows {
            let entries = &mut sorted[starts[row]..starts[row + 1]];
            entries.sort_by_key(|&(col, _)| col);
            for same in entries.chunk_by(|a, b| a.0 == b.0) {
                let sum = same.iter().fold(0.0, |sum, &(_, value)| sum + value);
                finite(&[sum])?;
                result.columns.push(same[0].0);
                result.values.push(sum);
            }
            result.offsets[row + 1] = result.columns.len();
        }
        Ok(result)
    }
    /// Square matrix from storage already sorted by row and column.
    pub(crate) fn from_parts(
        order: usize,
        offsets: Vec<usize>,
        columns: Vec<usize>,
        values: Vec<Real>,
    ) -> Self {
        Self {
            rows: order,
            cols: order,
            offsets,
            columns,
            values,
        }
    }
    /// Same pattern with other values, in storage order. ENG-E-0010 for another length;
    /// ENG-E-0008 for nonfinite values.
    pub fn with_values(&self, values: Vec<Real>) -> EResult<Self> {
        size(values.len(), self.values.len())?;
        finite(&values)?;
        Ok(Self {
            values,
            offsets: self.offsets.clone(),
            columns: self.columns.clone(),
            ..*self
        })
    }
    /// Number of rows.
    pub fn rows(&self) -> usize {
        self.rows
    }
    /// Number of columns.
    pub fn cols(&self) -> usize {
        self.cols
    }
    /// Start of each row and end of storage, length rows + 1.
    pub fn row_offsets(&self) -> &[usize] {
        &self.offsets
    }
    /// Sorted columns, parallel to values.
    pub fn column_indices(&self) -> &[usize] {
        &self.columns
    }
    /// CSR numerical values, including explicit zeros.
    pub fn values(&self) -> &[Real] {
        &self.values
    }
    /// Expands for tests/small problems; O(rows × columns) memory.
    /// ENG-E-0010 for size overflow. This is not a sparse solver (ENG-LA-008).
    pub fn to_dense(&self) -> EResult<DMat> {
        let mut result = DMat::zeros(self.rows, self.cols)?;
        for row in 0..self.rows {
            for p in self.offsets[row]..self.offsets[row + 1] {
                result.values[row * self.cols + self.columns[p]] = self.values[p];
            }
        }
        Ok(result)
    }
    /// Obtains the square symmetric pattern; ENG-E-0010 if rectangular
    /// or if any coordinate lacks its structural mirror.
    pub fn symmetric_pattern(&self) -> EResult<SparsityPattern> {
        size(self.rows, self.cols)?;
        let coordinates = (0..self.rows)
            .flat_map(|row| {
                (self.offsets[row]..self.offsets[row + 1]).map(move |p| (row, self.columns[p]))
            })
            .collect();
        SparsityPattern::from_coordinates(self.rows, coordinates)
    }
}
