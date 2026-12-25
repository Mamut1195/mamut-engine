//! Effective length of a column from the stiffness of what its ends meet.
use crate::{invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Column whose ends turn against springs and may sway against another.
///
/// Every stiffness goes from zero to infinity. In a frame that buckles as a whole, the beams
/// at each joint share their stiffness between the columns that meet there, in proportion to
/// `EI/L` of each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnEnds {
    /// Bending stiffness `EI` of the column, N·m².
    pub stiffness: Real,
    /// Length, m.
    pub length: Real,
    /// Stiffness of each end against turning, N·m/rad.
    pub turning: [Real; 2],
    /// Stiffness against one end moving sideways from the other, N/m: infinite in a braced
    /// frame and zero in one free to sway.
    pub sway: Real,
}

/// What the other end of a beam does as the joint turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FarEnd {
    /// Turns as much the other way, as in a braced frame that buckles.
    Opposite,
    /// Turns as much the same way, as in a frame that sways.
    Same,
    /// Is pinned.
    Pinned,
    /// Does not turn.
    Fixed,
}

/// Stiffness of the end of a beam against turning, N·m/rad.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn beam_end_stiffness(stiffness: Real, length: Real, far: FarEnd) -> EResult<Real> {
    let unit = positive(stiffness, "bending stiffness (N·m²)")? / positive(length, "length (m)")?;
    Ok(unit
        * match far {
            FarEnd::Opposite => 2.0,
            FarEnd::Pinned => 3.0,
            FarEnd::Fixed => 4.0,
            FarEnd::Same => 6.0,
        })
}

impl ColumnEnds {
    /// Effective length over length, from the exact equation of the bent column.
    ///
    /// The load `π²EI/(KL)²` is the first that leaves a negative stiffness in the joints, so
    /// no mode is missed.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a column without enough
    /// supports.
    pub fn effective_length_factor(&self) -> EResult<Real> {
        let ei = positive(self.stiffness, "bending stiffness (N·m²)")?;
        let length = positive(self.length, "length (m)")?;
        for value in self.turning.into_iter().chain([self.sway]) {
            if value.is_nan() || value < 0.0 {
                return Err(invalid(
                    "The stiffness of an end goes from zero to infinity.",
                ));
            }
        }
        let [a, b] = self.turning.map(|r| r * length / ei);
        let sway = self.sway * length * length * length / ei;
        // Below 2π a column with both ends fixed does not buckle by itself.
        let unstable = |x: Real| {
            let (s, c) = (math::sin(x), math::cos(x));
            let below = 2.0 - 2.0 * c - x * s;
            let near = x * (s - x * c) / below;
            let far = x * (x - s) / below;
            let slide = near + far;
            let joints = [
                [near + a, far, -slide],
                [far, near + b, -slide],
                [-slide, -slide, 2.0 * slide - x * x + sway],
            ];
            has_negative(joints)
        };
        let (mut low, mut high) = (1e-2, 2.0 * PI * (1.0 - 1e-12));
        if unstable(low) {
            return Err(invalid(
                "The ends hold the column too little: its effective length passes 300 times its length.",
            ));
        }
        for _ in 0..60 {
            let middle = low + (high - low) / 2.0;
            if unstable(middle) {
                high = middle;
            } else {
                low = middle;
            }
        }
        Ok(PI / high)
    }
}

/// Whether a symmetric matrix has a negative eigenvalue. A row with an infinite diagonal does
/// not move.
fn has_negative(mut a: [[Real; 3]; 3]) -> bool {
    for k in 0..3 {
        let pivot = a[k][k];
        if pivot == Real::INFINITY {
            continue;
        }
        if pivot <= 0.0 {
            return true;
        }
        let above = a[k];
        for row in &mut a[k + 1..] {
            let share = row[k] / pivot;
            for j in k + 1..3 {
                row[j] -= share * above[j];
            }
        }
    }
    false
}
