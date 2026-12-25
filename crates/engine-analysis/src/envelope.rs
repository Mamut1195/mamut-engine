//! Greatest and least value of each response over many cases, with what acts together with it.
//!
//! [`crate::combination::envelope`] keeps only the case that governs each value. A
//! [`RowEnvelope`] also keeps the rest of its row: the bending moment, for example, that comes
//! with the greatest axial force. The case may give a row whose values act together, or, as a
//! spectrum does, only its extremes and some of what acts with each.
use crate::finite;
use engine_core::{EResult, Real};

/// A value that governs and its row.
#[derive(Clone, Debug, PartialEq)]
pub struct Peak {
    /// Place of its case in the order of the caller.
    pub source: usize,
    /// Position along the line, for responses that are searched along one; zero otherwise.
    pub at: Real,
    /// The whole row, with the value itself in its place. `None` where nobody knows which value
    /// comes with it.
    pub row: Vec<Option<Real>>,
}

/// Which of both extremes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Greatest value.
    Maximum,
    /// Least value.
    Minimum,
}

/// Envelope of a row of responses, as the six forces of a section.
#[derive(Clone, Debug, PartialEq)]
pub struct RowEnvelope {
    sides: [Vec<Option<Peak>>; 2],
}

impl RowEnvelope {
    /// Envelope of rows of some width, still without cases.
    pub fn new(width: usize) -> Self {
        Self {
            sides: [vec![None; width], vec![None; width]],
        }
    }

    /// Adds a row whose values act together. On a tie, the first case governs.
    ///
    /// # Errors
    /// `ENG-E-0008` for a value that is not finite.
    pub fn add(&mut self, source: usize, at: Real, row: &[Real]) -> EResult<()> {
        finite(row)?;
        for side in [Side::Maximum, Side::Minimum] {
            for (i, value) in row.iter().enumerate() {
                let whole = || row.iter().map(|v| Some(*v)).collect();
                self.keep(side, i, *value, (source, at), whole);
            }
        }
        Ok(())
    }

    /// Adds the extremes of one side, which do not act together. `with` gives what is known to
    /// act with the value in a place of the row.
    ///
    /// # Errors
    /// `ENG-E-0008` for a value that is not finite.
    pub fn add_extremes(
        &mut self,
        side: Side,
        (source, at): (usize, Real),
        row: &[Real],
        with: impl Fn(usize) -> Vec<(usize, Real)>,
    ) -> EResult<()> {
        finite(row)?;
        for (i, value) in row.iter().enumerate() {
            let known = || {
                let mut known = vec![None; row.len()];
                for (place, value) in with(i) {
                    known[place] = Some(value);
                }
                known[i] = Some(*value);
                known
            };
            self.keep(side, i, *value, (source, at), known);
        }
        Ok(())
    }

    fn keep(
        &mut self,
        side: Side,
        place: usize,
        value: Real,
        (source, at): (usize, Real),
        row: impl FnOnce() -> Vec<Option<Real>>,
    ) {
        let kept = &mut self.sides[side as usize][place];
        let governs =
            kept.as_ref()
                .and_then(|peak| peak.row[place])
                .is_none_or(|known| match side {
                    Side::Maximum => value > known,
                    Side::Minimum => value < known,
                });
        if governs {
            *kept = Some(Peak {
                source,
                at,
                row: row(),
            });
        }
    }

    /// What governs each place of the row; `None` without cases.
    pub fn peaks(&self, side: Side) -> &[Option<Peak>] {
        &self.sides[side as usize]
    }
}
