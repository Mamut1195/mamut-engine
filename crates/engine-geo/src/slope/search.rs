//! Search of the critical circle.
use super::{finite, invalid, not_negative, Ground, Method, SlipSurface, Slope};
use engine_core::math;
use engine_core::{EResult, Real};

/// Points of the grid from which the search is refined.
const STARTS: usize = 6;
/// Relative size of the last step of the refinement.
const LAST_STEP: Real = 1e-5;
/// The same for the ends of the circle once each pair has its best opening.
const LAST_END_STEP: Real = 1e-3;

/// Where to look for the critical circle: every circle that comes out of the ground in two
/// ranges of `x`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CircleSearch {
    /// Range of `x` for the lower end, m.
    pub toe: [Real; 2],
    /// Range of `x` for the upper end, m.
    pub crest: [Real; 2],
    /// Least vertical depth of the slide, m. Without cohesion the critical circle is the face
    /// itself, as in [`InfiniteSlope`](super::InfiniteSlope); this leaves out those skins.
    pub minimum_depth: Real,
    /// Parts in which each range, and the depth of the arc, is divided for the first grid.
    pub divisions: usize,
    /// Slices of each circle.
    pub slices: usize,
}

impl Default for CircleSearch {
    /// Twelve divisions and forty slices, without least depth. The ranges are empty: give them.
    fn default() -> Self {
        Self {
            toe: [0.0, 0.0],
            crest: [0.0, 0.0],
            minimum_depth: 0.0,
            divisions: 12,
            slices: 40,
        }
    }
}

impl CircleSearch {
    /// Checks the data against the ground, as [`Slope::critical_circle`] does before it starts.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for ranges out of order,
    /// outside the ground or that overlap, a negative least depth, or divisions out of
    /// `[2, 100]`.
    pub fn check(&self, ground: &Ground) -> EResult<()> {
        for range in [self.toe, self.crest] {
            finite(range[0], "limit of the search (m)")?;
            finite(range[1], "limit of the search (m)")?;
            if range[0] > range[1] {
                return Err(invalid("give the ranges of the search from left to right."));
            }
            ground.surface_at(range[0])?;
            ground.surface_at(range[1])?;
        }
        if self.toe[1] >= self.crest[0] && self.crest[1] >= self.toe[0] {
            return Err(invalid(
                "the ranges of the toe and of the crest overlap; separate them.",
            ));
        }
        not_negative(self.minimum_depth, "least depth of the slide (m)")?;
        if !(2..=100).contains(&self.divisions) {
            return Err(invalid("give between 2 and 100 divisions for the search."));
        }
        Ok(())
    }
}

/// Circle with the lowest factor of safety found.
#[derive(Clone, Debug, PartialEq)]
pub struct CriticalCircle {
    /// The circle.
    pub surface: SlipSurface,
    /// Its factor of safety.
    pub factor: Real,
    /// Circles that were tried and have a factor.
    pub evaluated: usize,
    /// Circles that were tried and have none: outside the ground, too shallow or without
    /// equilibrium.
    pub rejected: usize,
    /// The lower or the upper end is at a limit of its range that can be widened, so a lower
    /// factor may lie outside.
    pub at_limit: [bool; 2],
}

impl Slope {
    /// Circle with the lowest factor of safety by a method.
    ///
    /// It goes through a grid of circles given by their two ends and how much they bend, from
    /// almost the chord to vertical at the upper end, and refines the lowest points of the grid
    /// by a search along the axes until the steps are 1e-5 of the ranges. From the best of them it
    /// moves the ends again, each time with their best opening, because the critical circle is
    /// often tangent to a layer, and there no step along one axis improves it. The same data give
    /// the same circle. It is a local search from many points: a narrow minimum between points of the
    /// grid can escape it, so repeat it with more divisions, or with ranges around each possible
    /// slide.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for ranges that are empty,
    /// overlap or lie outside the ground, a number of divisions outside 2 to 100, or when no
    /// circle has a factor of safety; then it gives the reason for one of them.
    pub fn critical_circle(
        &self,
        search: &CircleSearch,
        method: &Method,
    ) -> EResult<CriticalCircle> {
        search.check(&self.ground)?;
        let mut trial = Trial {
            slope: self,
            search,
            method,
            evaluated: 0,
            rejected: 0,
            reason: None,
        };
        let n = search.divisions;
        let side = n + 1;
        let place = |i: usize| i as Real / n as Real;
        let mut grid = Vec::with_capacity(side * side * n);
        for i in 0..side {
            for j in 0..side {
                for k in 1..=n {
                    grid.push(trial.factor([place(i), place(j), place(k)]));
                }
            }
        }
        let value = |i: usize, j: usize, k: usize| grid[(i * side + j) * n + k];
        // Points not higher than their neighbors, from the lowest.
        let mut starts = Vec::new();
        for i in 0..side {
            for j in 0..side {
                for k in 0..n {
                    let own = value(i, j, k);
                    let around = |c: usize, end: usize| c.saturating_sub(1)..=(c + 1).min(end);
                    let lowest = own.is_finite()
                        && around(i, n).all(|a| {
                            around(j, n).all(|b| around(k, n - 1).all(|c| own <= value(a, b, c)))
                        });
                    if lowest {
                        starts.push((own, [place(i), place(j), place(k + 1)]));
                    }
                }
            }
        }
        starts.sort_by(|a, b| a.0.total_cmp(&b.0));
        starts.truncate(STARTS);
        let mut best: Option<(Real, [Real; 3])> = None;
        for start in starts {
            let found = trial.refine(start, 0.5 / n as Real);
            if best.is_none_or(|b| found.0 < b.0) {
                best = Some(found);
            }
        }
        let best = best.map(|found| trial.polish(found, 0.5 / n as Real));
        let surface = best.and_then(|(factor, at)| Some((trial.circle(at)?.ok()?, factor, at)));
        let Some((surface, factor, at)) = surface else {
            return Err(trial.reason.take().unwrap_or_else(|| {
                invalid("no circle of the search has a factor of safety; widen its ranges.")
            }));
        };
        let limit = |t: Real, range: [Real; 2]| {
            range[1] > range[0] && !(10.0 * LAST_STEP..=1.0 - 10.0 * LAST_STEP).contains(&t)
        };
        Ok(CriticalCircle {
            surface,
            factor,
            evaluated: trial.evaluated,
            rejected: trial.rejected,
            at_limit: [limit(at[0], search.toe), limit(at[1], search.crest)],
        })
    }
}

/// Circles by three coordinates from 0 to 1: lower end, upper end and opening.
struct Trial<'a> {
    slope: &'a Slope,
    search: &'a CircleSearch,
    method: &'a Method,
    evaluated: usize,
    rejected: usize,
    reason: Option<engine_core::EngineError>,
}

impl Trial<'_> {
    fn circle(&self, at: [Real; 3]) -> Option<EResult<SlipSurface>> {
        let x = |t: Real, r: [Real; 2]| (r[0] + (r[1] - r[0]) * t).clamp(r[0], r[1]);
        let toe = x(at[0], self.search.toe);
        let crest = x(at[1], self.search.crest);
        // On a vertical face, the slide goes from its foot to its head.
        let low = self.slope.ground.surface_at(toe).ok()?[0];
        let high = self.slope.ground.surface_at(crest).ok()?[1];
        let widest = math::atan2((crest - toe).abs(), (high - low).abs());
        (low <= high).then(|| {
            SlipSurface::circle_through([[toe, low], [crest, high]], at[2] * widest * (1.0 - 1e-9))
        })
    }

    /// Factor of safety, infinite without one.
    fn factor(&mut self, at: [Real; 3]) -> Real {
        let result = self.circle(at).map(|circle| {
            let (circle, slices) = (circle?, self.search.slices);
            let body = self.slope.body(&circle, slices)?;
            if body.depth() < self.search.minimum_depth {
                return Err(invalid(
                    "all the circles are shallower than the least depth of the search.",
                ));
            }
            let solved = self.slope.solve_cut(&body, &circle, slices, self.method)?;
            Ok(solved.factor)
        });
        match result {
            Some(Ok(factor)) => {
                self.evaluated += 1;
                factor
            }
            other => {
                self.rejected += 1;
                if let (Some(Err(reason)), None) = (other, &self.reason) {
                    self.reason = Some(reason);
                }
                Real::INFINITY
            }
        }
    }

    fn refine(&mut self, start: (Real, [Real; 3]), step: Real) -> (Real, [Real; 3]) {
        let steps = [step; 3];
        let (value, at) =
            pattern_search(start.0, start.1.to_vec(), &steps, LAST_STEP / step, |at| {
                if at.iter().any(|t| !(0.0..=1.0).contains(t)) || at[2] <= 0.0 {
                    return Real::INFINITY;
                }
                self.factor([at[0], at[1], at[2]])
            });
        (value, [at[0], at[1], at[2]])
    }

    /// Moves the two ends, giving each pair the opening with the lowest factor. It follows the
    /// circles tangent to a layer, a fold of the factor where [`Self::refine`] stops.
    fn polish(&mut self, start: (Real, [Real; 3]), step: Real) -> (Real, [Real; 3]) {
        let mut best = start;
        let ends = vec![start.1[0], start.1[1]];
        pattern_search(start.0, ends, &[step; 2], LAST_END_STEP / step, |at| {
            // Beyond a limit counts as at the limit.
            let ends = [at[0].clamp(0.0, 1.0), at[1].clamp(0.0, 1.0)];
            let (factor, opening) = self.best_opening(ends, best.1[2], 0.25 * step);
            if factor < best.0 {
                best = (factor, [ends[0], ends[1], opening]);
            }
            factor
        });
        best
    }

    /// Lowest factor, and its opening, of the circles through two ends: steps that double from an
    /// opening while the factor falls, and then sections of the interval that holds the lowest.
    fn best_opening(&mut self, ends: [Real; 2], from: Real, step: Real) -> (Real, Real) {
        let mut factor = |opening: Real| {
            if opening > 0.0 {
                self.factor([ends[0], ends[1], opening])
            } else {
                Real::INFINITY
            }
        };
        let mut best = (factor(from), from);
        let mut limits = [from; 2];
        for (side, sign) in [-1.0, 1.0].into_iter().enumerate() {
            let (mut size, mut moved) = (step, false);
            loop {
                let at = (best.1 + sign * size).clamp(0.0, 1.0);
                let found = factor(at);
                if found >= best.0 {
                    limits[side] = at;
                    break;
                }
                limits[1 - side] = best.1;
                best = (found, at);
                (size, moved) = (2.0 * size, true);
            }
            if moved {
                break;
            }
        }
        while limits[1] - limits[0] > LAST_STEP {
            // The golden section of the longer part.
            let side = usize::from(limits[1] - best.1 > best.1 - limits[0]);
            let at = best.1 + 0.381_966 * (limits[side] - best.1);
            let found = factor(at);
            if found < best.0 {
                limits[1 - side] = best.1;
                best = (found, at);
            } else {
                limits[side] = at;
            }
        }
        best
    }
}

/// Lowest value near a point by the pattern search of Hooke and Jeeves: steps along each axis,
/// a jump along the last improvement, and half the step when nothing improves, until the steps
/// are below `last` times those given.
pub(super) fn pattern_search(
    value: Real,
    start: Vec<Real>,
    steps: &[Real],
    last: Real,
    mut f: impl FnMut(&[Real]) -> Real,
) -> (Real, Vec<Real>) {
    let mut around = |value: Option<Real>, mut at: Vec<Real>, share: Real| {
        let mut value = value.unwrap_or_else(|| f(&at));
        for i in 0..at.len() {
            let own = at[i];
            for sign in [1.0, -1.0] {
                at[i] = own + sign * share * steps[i];
                let found = f(&at);
                if found < value {
                    value = found;
                    break;
                }
                at[i] = own;
            }
        }
        (value, at)
    };
    let mut share = 1.0;
    let mut best = (value, start);
    while share > last {
        let next = around(Some(best.0), best.1.clone(), share);
        if next.0 >= best.0 {
            share *= 0.5;
            continue;
        }
        let mut previous = std::mem::replace(&mut best, next).1;
        loop {
            let jump = best.1.iter().zip(&previous).map(|(b, p)| 2.0 * b - p);
            let next = around(None, jump.collect(), share);
            if next.0 >= best.0 {
                break;
            }
            previous = std::mem::replace(&mut best, next).1;
        }
    }
    best
}
