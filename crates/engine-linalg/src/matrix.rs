//! Definitive engine types, independent of any numerical library.
use crate::*;

/// Row-major dense matrix for element blocks and multiple RHS.
///
/// The constructor requires length
/// rows × cols and finite data. Units depend on each row/column
/// (e.g. force/displacement for a tangent).
#[derive(Clone, Debug, PartialEq)]
pub struct DMat {
    rows: usize,
    cols: usize,
    pub(crate) values: Vec<Real>,
}
impl DMat {
    /// Constructs from row-major values; ENG-E-0010 for size/overflow
    /// and ENG-E-0008 for nonfinite data. Does not impose symmetry.
    pub fn new(rows: usize, cols: usize, values: Vec<Real>) -> EResult<Self> {
        let len = rows
            .checked_mul(cols)
            .ok_or_else(|| invalid("Matrix size overflow."))?;
        size(values.len(), len)?;
        finite(&values)?;
        Ok(Self { rows, cols, values })
    }
    /// Creates zero storage; ENG-E-0010 if size overflows or exceeds the
    /// allocation limit (8 GiB), without panicking.
    pub fn zeros(rows: usize, cols: usize) -> EResult<Self> {
        let len = rows
            .checked_mul(cols)
            .ok_or_else(|| invalid("Matrix size overflow."))?;
        Self::new(rows, cols, alloc_vec(len, 0.0)?)
    }
    /// Number of rows.
    pub fn rows(&self) -> usize {
        self.rows
    }
    /// Number of columns.
    pub fn cols(&self) -> usize {
        self.cols
    }
    /// Immutable data in row-major order.
    pub fn values(&self) -> &[Real] {
        &self.values
    }
    /// Entry (row, column), or None if out of range.
    pub fn get(&self, row: usize, col: usize) -> Option<Real> {
        if row < self.rows && col < self.cols {
            Some(self.values[row * self.cols + col])
        } else {
            None
        }
    }
}

/// Largest order expanded from sparse storage: 512 MiB per dense array.
pub(crate) const MAX_DENSE_VIEW_ORDER: usize = 8192;

/// Symmetric matrix, supplied dense or as an assembled lower triangle.
///
/// Requires exact symmetry to avoid introducing an implicit physical tolerance.
/// A matrix built from its lower triangle keeps only the stored entries; the
/// row-major dense view with both halves is created the first time it is read.
#[derive(Clone, Debug)]
pub struct SymMatrix {
    order: usize,
    lower: Option<SparseMatrix>,
    dense: std::sync::OnceLock<DMat>,
}
impl PartialEq for SymMatrix {
    fn eq(&self, other: &Self) -> bool {
        if self.order != other.order {
            return false;
        }
        match (&self.lower, &other.lower) {
            // Explicit zeros are part of the pattern, not of the value.
            (Some(a), Some(b)) => {
                let entries = |m: &SparseMatrix, i| -> Vec<(usize, Real)> {
                    crate::sparse_ldlt::row(m, i)
                        .filter(|e| e.1 != 0.0)
                        .collect()
                };
                (0..self.order).all(|i| entries(a, i) == entries(b, i))
            }
            _ => self.dense() == other.dense(),
        }
    }
}
impl SymMatrix {
    /// Validates squareness and exact symmetry; ENG-E-0010 on violation.
    pub fn new(matrix: DMat) -> EResult<Self> {
        size(matrix.rows(), matrix.cols())?;
        for i in 0..matrix.rows() {
            for j in 0..i {
                if matrix.get(i, j) != matrix.get(j, i) {
                    return Err(invalid("Nonsymmetric matrix."));
                }
            }
        }
        Ok(Self {
            order: matrix.rows(),
            lower: None,
            dense: std::sync::OnceLock::from(matrix),
        })
    }
    /// Constructs from the lower triangle (column ≤ row), without dense storage.
    /// ENG-E-0010 if it is not square or stores an entry above the diagonal.
    /// The order is not limited by the dense view; see [`Self::try_dense`].
    pub fn from_lower(lower: SparseMatrix) -> EResult<Self> {
        size(lower.rows(), lower.cols())?;
        let order = lower.rows();
        for row in 0..order {
            let stored = lower.row_offsets()[row]..lower.row_offsets()[row + 1];
            if lower.column_indices()[stored]
                .last()
                .is_some_and(|&c| c > row)
            {
                return Err(invalid(
                    "Lower triangle stores an entry above the diagonal.",
                ));
            }
        }
        Ok(Self {
            order,
            lower: Some(lower),
            dense: std::sync::OnceLock::new(),
        })
    }
    /// Stored lower triangle, or None if the matrix was supplied dense.
    pub fn lower(&self) -> Option<&SparseMatrix> {
        self.lower.as_ref()
    }
    /// Constructs an n × n zero matrix; ENG-E-0010 on overflow.
    pub fn zeros(n: usize) -> EResult<Self> {
        Self::new(DMat::zeros(n, n)?)
    }
    /// Matrix order.
    pub fn order(&self) -> usize {
        self.order
    }
    /// Row-major view with both halves, or ENG-E-0013 if the matrix is stored
    /// sparse and its order exceeds the limit of the dense routines (8192).
    /// Those keep up to four such arrays and work in O(n³), so a larger model
    /// is rejected here instead of exhausting the memory.
    pub fn try_dense(&self) -> EResult<&DMat> {
        if self.dense.get().is_none() && self.order > MAX_DENSE_VIEW_ORDER {
            return Err(unsupported(&format!(
                "Order {} exceeds the dense solver limit of {MAX_DENSE_VIEW_ORDER}, and the sparse solver could not guarantee this matrix (mechanism, instability, or poor conditioning).",
                self.order
            )));
        }
        Ok(self.dense())
    }
    /// Row-major view with both halves; created on first use if stored sparse.
    /// Allocates order² values without a limit: for matrices of unknown size
    /// use [`Self::try_dense`] or [`Self::lower`].
    pub fn dense(&self) -> &DMat {
        self.dense.get_or_init(|| {
            let n = self.order;
            let mut values = vec![0.0; n * n];
            if let Some(lower) = &self.lower {
                for row in 0..n {
                    for p in lower.row_offsets()[row]..lower.row_offsets()[row + 1] {
                        let col = lower.column_indices()[p];
                        values[row * n + col] = lower.values()[p];
                        values[col * n + row] = lower.values()[p];
                    }
                }
            }
            DMat {
                rows: n,
                cols: n,
                values,
            }
        })
    }
}

/// Symmetric pattern with sorted, unique coordinates.
///
/// The compatible constructor takes a mask: true declares a
/// potentially nonzero entry. Performs no ordering or numerical analysis.
#[derive(Clone, Debug)]
pub struct SparsityPattern {
    order: usize,
    coordinates: Vec<(usize, usize)>,
    mask: std::sync::OnceLock<Vec<bool>>,
}
impl SparsityPattern {
    /// Constructs an n × n symmetric pattern; ENG-E-0010 for size or asymmetry.
    pub fn new(order: usize, entries: Vec<bool>) -> EResult<Self> {
        size(
            entries.len(),
            order
                .checked_mul(order)
                .ok_or_else(|| invalid("Pattern overflow."))?,
        )?;
        for i in 0..order {
            for j in 0..i {
                if entries[i * order + j] != entries[j * order + i] {
                    return Err(invalid("Nonsymmetric pattern."));
                }
            }
        }
        Ok(Self {
            order,
            coordinates: entries
                .iter()
                .enumerate()
                .filter_map(|(i, &present)| present.then_some((i / order, i % order)))
                .collect(),
            mask: std::sync::OnceLock::from(entries),
        })
    }
    /// Constructs from coordinates; sorts and deduplicates them without a dense mask.
    /// ENG-E-0010 for overflow, invalid indices, or structural asymmetry.
    pub fn from_coordinates(order: usize, mut coordinates: Vec<(usize, usize)>) -> EResult<Self> {
        order
            .checked_mul(order)
            .ok_or_else(|| invalid("Pattern overflow."))?;
        coordinates.sort_unstable();
        coordinates.dedup();
        for &(row, col) in &coordinates {
            if row >= order || col >= order || coordinates.binary_search(&(col, row)).is_err() {
                return Err(invalid(
                    "Coordinates are out of range or pattern is nonsymmetric.",
                ));
            }
        }
        Ok(Self {
            order,
            coordinates,
            mask: std::sync::OnceLock::new(),
        })
    }
    /// Union of symmetric matrices of the same order, including their explicit zeros, in
    /// time proportional to their entries. ENG-E-0010 if their orders differ or if one
    /// is not stored as a lower triangle.
    pub fn union(order: usize, matrices: &[&SymMatrix]) -> EResult<Self> {
        let mut lowers = Vec::with_capacity(matrices.len());
        for matrix in matrices {
            size(matrix.order(), order)?;
            lowers.push(
                matrix
                    .lower()
                    .ok_or_else(|| invalid("Pattern union requires stored lower triangles."))?,
            );
        }
        // Rows are visited in order, so the mirrored entries of a row arrive sorted and
        // follow the ones it stores.
        let mut rows: Vec<Vec<usize>> = vec![Vec::new(); order];
        let mut merged = Vec::new();
        for row in 0..order {
            merged.clear();
            for lower in &lowers {
                let stored = lower.row_offsets()[row]..lower.row_offsets()[row + 1];
                merged.extend_from_slice(&lower.column_indices()[stored]);
            }
            merged.sort_unstable();
            merged.dedup();
            rows[row].extend_from_slice(&merged);
            for &col in merged.iter().filter(|&&col| col != row) {
                rows[col].push(row);
            }
        }
        let coordinates = rows
            .iter()
            .enumerate()
            .flat_map(|(row, columns)| columns.iter().map(move |&col| (row, col)))
            .collect();
        Ok(Self {
            order,
            coordinates,
            mask: std::sync::OnceLock::new(),
        })
    }
    /// Structural entries sorted by row and column, without units.
    pub fn coordinates(&self) -> &[(usize, usize)] {
        &self.coordinates
    }
    /// Global pattern order.
    pub fn order(&self) -> usize {
        self.order
    }
    /// Does it contain structural entry (i, j)? O(log nnz), without extra memory.
    /// Out-of-range indices return `false`.
    pub fn contains(&self, row: usize, col: usize) -> bool {
        self.coordinates.binary_search(&(row, col)).is_ok()
    }
    /// Lazy row-major mask: `order²` `bool` values in row and
    /// column order, generated on demand in O(1) memory (without materializing anything).
    /// The number of elements is `order²`, which may be enormous: do not gather it
    /// with `collect` without bounding the size; use `try_entries` for that.
    pub fn mask_iter(&self) -> impl Iterator<Item = bool> + '_ {
        let order = self.order;
        let mut next = self.coordinates.iter().peekable();
        (0..order)
            .flat_map(move |i| (0..order).map(move |j| (i, j)))
            .map(move |ij| {
                if next.peek().is_some_and(|&&c| c == ij) {
                    next.next();
                    true
                } else {
                    false
                }
            })
    }
    /// Immutable row-major mask compatible with previous contracts.
    /// Materialized on demand with O(order²) memory and **fails** rather than
    /// panicking or aborting: ENG-E-0013 (unsupported capability) if
    /// `order²` overflows or exceeds the target's per-allocation limit
    /// (`MAX_ALLOC_BYTES`: 8 GiB on 64-bit, 1 GiB on 32-bit), and ENG-E-0010 if
    /// allocation fails. For large patterns use `coordinates`, `contains`, or
    /// `mask_iter`, which do not materialize the mask.
    pub fn try_entries(&self) -> EResult<&[bool]> {
        if let Some(mask) = self.mask.get() {
            return Ok(mask);
        }
        let len = self
            .order
            .checked_mul(self.order)
            .ok_or_else(|| unsupported("Pattern has no dense mask: order² overflows usize."))?;
        if len > crate::MAX_ALLOC_BYTES {
            return Err(unsupported(&format!(
                "Pattern has no dense mask: order {} requires {len} bytes, exceeding the limit of {} bytes; use coordinates(), contains(), or mask_iter().",
                self.order,
                crate::MAX_ALLOC_BYTES
            )));
        }
        let mut entries = crate::alloc_vec(len, false)?;
        for &(i, j) in &self.coordinates {
            entries[i * self.order + j] = true;
        }
        Ok(self.mask.get_or_init(|| entries))
    }
}

impl PartialEq for SparsityPattern {
    fn eq(&self, other: &Self) -> bool {
        self.order == other.order && self.coordinates == other.coordinates
    }
}
impl Eq for SparsityPattern {}
