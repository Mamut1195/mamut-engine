//! Flange of a column pulled by the bolts of an end plate or a tee.
use super::end_plate::rows;
use super::{least, Mechanism, Node, Pattern};
use crate::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// Flange of a column with two columns of bolts, one at each side of its web.
///
/// Heights go from the center of the compression flange of the beam, about which it turns. The
/// web holds the flange, and so do the continuity plates, if there are any; the bolts pull it in
/// proportion to their height. With two rows it is the pattern of four bolts.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnFlange {
    /// Width of the flange, m.
    pub width: Real,
    /// Distance between the two columns of bolts, m.
    pub gage: Real,
    /// Heights of the rows, from the top one down, m; one to four.
    pub rows: Vec<Real>,
    /// Heights of the lower and upper faces of the continuity plate, between two rows, m.
    pub stiffener: Option<[Real; 2]>,
    /// Height of the free end of the column, above the rows, m; `None` far from it.
    pub end: Option<Real>,
}

/// What there is above the first row of a group, at a distance.
#[derive(Clone, Copy)]
pub(super) enum Above {
    /// A hinge, at most that far.
    Hinge(Real),
    /// The free end of the column.
    End(Real),
}

fn both(mut upper: Pattern, lower: Pattern) -> Pattern {
    upper.work += lower.work;
    super::end_plate::append(&mut upper.mechanism, lower.mechanism);
    upper
}

impl ColumnFlange {
    /// Best pattern for a unit rotation of the beam. Its work, m, times the plastic moment per
    /// width is the moment, N·m. The mechanism is one half of the flange, with half the work.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for sizes that are not positive, rows out of order, or a
    /// continuity plate that is not between them.
    pub fn moment(&self) -> EResult<Pattern> {
        self.check()?;
        let far = 3.0 * self.width;
        let above = match self.end {
            Some(end) => Above::End(end - self.rows[0]),
            None => Above::Hinge(far),
        };
        let Some([low, high]) = self.stiffener else {
            return self.group(&self.rows, above, far);
        };
        let split = self.rows.iter().take_while(|y| **y > high).count();
        let (top, bottom) = self.rows.split_at(split);
        let upper = self.group(top, above, top[split - 1] - high)?;
        // Below the plate, the hinge above the rows stops at it.
        let lower = self.group(bottom, Above::Hinge(low - bottom[0]), far)?;
        Ok(both(upper, lower))
    }

    /// Checks the sizes without searching.
    ///
    /// # Errors
    /// As [`Self::moment`].
    pub fn check(&self) -> EResult<()> {
        positive(self.width, "width of the column flange (m)")?;
        if positive(self.gage, "distance between columns of bolts (m)")? >= self.width {
            return Err(invalid(
                "The columns of bolts must fit in the column flange.",
            ));
        }
        if self.rows.is_empty() || self.rows.len() > 4 {
            return Err(invalid("A column flange takes from one to four rows."));
        }
        for row in &self.rows {
            positive(*row, "height of a row (m)")?;
        }
        if self.rows.windows(2).any(|w| w[1] >= w[0]) {
            return Err(invalid(
                "The rows of a column flange go from the top one down.",
            ));
        }
        if let Some([low, high]) = self.stiffener {
            finite(low, "lower face of the continuity plate (m)")?;
            if finite(high, "upper face of the continuity plate (m)")? <= low {
                return Err(invalid(
                    "The upper face of the continuity plate is above the lower one.",
                ));
            }
            let clear = self.rows.iter().all(|y| *y > high || *y < low);
            if !clear || self.rows[0] < low || self.rows[self.rows.len() - 1] > high {
                return Err(invalid(
                    "The continuity plate goes between two rows of bolts.",
                ));
            }
        }
        match self.end {
            Some(end) if finite(end, "end of the column (m)")? <= self.rows[0] => {
                Err(invalid("The end of the column must be above the top row."))
            }
            _ => Ok(()),
        }
    }

    /// Best pattern of some rows, together or in groups that do not touch, with the hinge below as
    /// far as `below`.
    pub(super) fn group(&self, own: &[Real], above: Above, below: Real) -> EResult<Pattern> {
        let mut best = self.together(own, above, below)?;
        for cut in 1..own.len() {
            // Each group has half of the flange between them.
            let half = (own[cut - 1] - own[cut]) / 2.0;
            let (top, bottom) = own.split_at(cut);
            let upper = self.group(top, above, half)?;
            let lower = self.group(bottom, Above::Hinge(half), below)?;
            if upper.work + lower.work < best.work {
                best = both(upper, lower);
            }
        }
        Ok(best)
    }

    fn together(&self, own: &[Real], above: Above, below: Real) -> EResult<Pattern> {
        let end = match above {
            Above::Hinge(reach) => return self.held(own, reach, below),
            Above::End(end) => end,
        };
        let far = 3.0 * self.width;
        let held = self.held(own, end.min(far), below)?;
        let small = 1e-3 * self.gage;
        // The free end moves instead of making a hinge above.
        let mut bounds = vec![[0.0, 2.0 * own[0]], [small.min(below / 2.0), below]];
        bounds.extend(own.windows(2).map(|w| [w[1], w[0]]));
        let free = |p: &[Real]| self.free(own, end, p);
        let (at, work) = least(&bounds, |p| free(p).work())?;
        Ok(if 2.0 * work < held.work {
            Pattern {
                work: 2.0 * work,
                mechanism: free(&at),
            }
        } else {
            held
        })
    }

    /// Pattern with a hinge across the flange above and below.
    fn held(&self, own: &[Real], above: Real, below: Real) -> EResult<Pattern> {
        let small = 1e-3 * self.gage;
        let reach = |most: Real| [small.min(most / 2.0), most];
        let mut bounds = vec![reach(above), reach(below)];
        bounds.extend(own.windows(2).map(|w| [w[1], w[0]]));
        let size = [self.gage, self.width];
        let (at, half) = least(&bounds, |p| rows(size, own, p).work())?;
        Ok(Pattern {
            work: 2.0 * half,
            mechanism: rows(size, own, &at),
        })
    }

    /// Half of the pattern with a free end: `p[0]` is its movement, and the rest is that of
    /// [`rows`].
    fn free(&self, own: &[Real], end: Real, p: &[Real]) -> Mechanism {
        let mut at = p.to_vec();
        at[0] = end;
        let mut mechanism = rows([self.gage, self.width], own, &at);
        // The hinge across the top goes away, with the piece between it and the first row.
        let top = own[0] + end;
        let first = own.len() + 1;
        let side = first + own.len();
        let piece = vec![0, side, side + 1, first];
        mechanism.pieces.retain(|p| *p != piece);
        mechanism.fixed.retain(|f| *f != [0, side]);
        mechanism.nodes[side].lift = -p[0];
        let inner = mechanism.nodes.len();
        mechanism.nodes.push(Node {
            at: [self.gage / 2.0, top],
            lift: -p[0],
        });
        mechanism.pieces.push(vec![inner, side, side + 1, first]);
        mechanism.pieces.push(vec![0, inner, first]);
        mechanism
    }
}
