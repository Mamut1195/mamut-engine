//! Fatigue of a history of stress: rainflow counting and Miner's sum.
//!
//! [`rainflow`] finds the cycles that a material closes in the history, by the rule of three
//! points of the usual practice: a range that the next one covers is a cycle, or
//! half of one if it starts the history. What stays open at the end counts as halves.
//!
//! [`SnCurve`] is given by the caller, for the detail and the reliability that apply. Miner's
//! sum does not know the order of the cycles: a large one before many small ones does more
//! damage than it says. It has no effect of the mean stress; each [`Cycle`] has its mean, for
//! a caller who corrects the range before the sum.

use super::invalid;
use crate::finite;
use engine_core::math;
use engine_core::{EResult, Real};

/// Cycle of a history.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cycle {
    /// Greatest minus least value.
    pub range: Real,
    /// Half of their sum.
    pub mean: Real,
    /// 1, or 0.5 for one that does not close.
    pub count: Real,
    /// Positions in the history of its two ends, in order.
    pub ends: [usize; 2],
}

/// Positions of the first value, of those where the history turns, and of the last one.
pub fn reversals(history: &[Real]) -> Vec<usize> {
    let mut result: Vec<usize> = Vec::new();
    for (i, value) in history.iter().enumerate() {
        match result.as_slice() {
            [] => result.push(i),
            [.., last] if history[*last] == *value => {}
            [.., before, last]
                if (history[*last] > history[*before]) == (*value > history[*last]) =>
            {
                let at = result.len() - 1;
                result[at] = i;
            }
            _ => result.push(i),
        }
    }
    result
}

/// Cycles of a history, in the order in which they are counted.
///
/// # Errors
///
/// ENG-E-0008 for nonfinite values.
pub fn rainflow(history: &[Real]) -> EResult<Vec<Cycle>> {
    finite(history)?;
    let cycle = |a: usize, b: usize, count: Real| Cycle {
        range: (history[a] - history[b]).abs(),
        mean: history[a] / 2.0 + history[b] / 2.0,
        count,
        ends: [a, b],
    };
    let mut cycles = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for next in reversals(history) {
        open.push(next);
        while let [.., a, b, c] = open[..] {
            if (history[c] - history[b]).abs() < (history[b] - history[a]).abs() {
                break;
            }
            if open.len() == 3 {
                // It has the start of the history: half a cycle, and its first point goes.
                cycles.push(cycle(a, b, 0.5));
                open.remove(0);
            } else {
                cycles.push(cycle(a, b, 1.0));
                open.truncate(open.len() - 3);
                open.push(c);
            }
        }
    }
    cycles.extend(open.windows(2).map(|w| cycle(w[0], w[1], 0.5)));
    finite(&cycles.iter().map(|c| c.range).collect::<Vec<_>>())?;
    Ok(cycles)
}

/// What happens to ranges below the last point of a curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BelowCurve {
    /// They do no damage.
    NoDamage,
    /// The last segment goes on.
    Extend,
}

/// Number of cycles that a detail resists for each range: straight segments between the
/// logarithms of its points. Above the first point its segment goes on.
#[derive(Clone, Debug, PartialEq)]
pub struct SnCurve {
    points: Vec<[Real; 2]>,
    below: BelowCurve,
}

impl SnCurve {
    /// Points `[range, cycles]`, from the greatest range to the least, with more cycles each
    /// time.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 with fewer than two points, a number that is not positive, or points out of
    /// order; ENG-E-0008 for nonfinite values.
    pub fn new(points: Vec<[Real; 2]>, below: BelowCurve) -> EResult<Self> {
        finite(points.as_flattened())?;
        if points.len() < 2
            || points.as_flattened().iter().any(|v| *v <= 0.0)
            || points
                .windows(2)
                .any(|p| p[1][0] >= p[0][0] || p[1][1] <= p[0][1])
        {
            return Err(invalid(
                "an S-N curve needs two points [range, cycles] or more, positive, with less range and more cycles each time.",
            ));
        }
        Ok(Self { points, below })
    }

    /// Curve `N = cycles (range₀/range)^slope` through one point.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for numbers that are not positive; ENG-E-0008 for nonfinite values.
    pub fn power(range: Real, cycles: Real, slope: Real) -> EResult<Self> {
        finite(&[range, cycles, slope])?;
        if slope <= 0.0 {
            return Err(invalid("the slope of an S-N curve must be positive."));
        }
        let double = [range / 2.0, cycles * math::powf(2.0, slope)];
        Self::new(vec![[range, cycles], double], BelowCurve::Extend)
    }

    /// Cycles until failure with a range; `None` if it does no damage.
    pub fn cycles(&self, range: Real) -> Option<Real> {
        let last = self.points[self.points.len() - 1];
        if range <= 0.0 || (range < last[0] && self.below == BelowCurve::NoDamage) {
            return None;
        }
        let next = self
            .points
            .partition_point(|p| p[0] >= range)
            .clamp(1, self.points.len() - 1);
        let ([r0, n0], [r1, n1]) = (self.points[next - 1], self.points[next]);
        let slope = math::ln(n1 / n0) / math::ln(r0 / r1);
        Some(n0 * math::powf(r0 / range, slope))
    }

    /// Miner's sum of these cycles: failure is expected near 1.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 if it is not finite.
    pub fn damage(&self, cycles: &[Cycle]) -> EResult<Real> {
        let part = |c: &Cycle| self.cycles(c.range).map_or(0.0, |n| c.count / n);
        let sum = cycles.iter().map(part).sum();
        finite(&[sum])?;
        Ok(sum)
    }
}

/// Constant range that, in the same number of cycles, does the same damage with a curve of
/// one `slope`: `(Σ n rᵐ/Σ n)^(1/m)`. Zero without cycles.
///
/// # Errors
///
/// ENG-E-0010 for a slope that is not positive; ENG-E-0008 for nonfinite values.
pub fn equivalent_range(cycles: &[Cycle], slope: Real) -> EResult<Real> {
    finite(&[slope])?;
    if slope <= 0.0 {
        return Err(invalid("the slope of an S-N curve must be positive."));
    }
    let greatest = super::peak(cycles.iter().map(|c| c.range));
    if greatest == 0.0 {
        return Ok(0.0);
    }
    let count: Real = cycles.iter().map(|c| c.count).sum();
    let power = |c: &Cycle| c.count * math::powf(c.range / greatest, slope);
    let sum: Real = cycles.iter().map(power).sum();
    let range = greatest * math::powf(sum / count, 1.0 / slope);
    finite(&[range])?;
    Ok(range)
}
