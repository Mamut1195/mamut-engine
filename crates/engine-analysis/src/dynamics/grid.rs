//! Instants of an analysis in time: equal steps, the divisions that look for peaks, and the
//! points of every function between them.

use super::invalid;
use crate::finite;
use engine_core::{EResult, Real};

/// Two instants nearer than this part of a step are the same one.
const SAME: Real = 1e-9;

/// Part of an interval where every function is linear.
#[derive(Clone, Copy, Debug)]
pub(super) struct Event {
    pub interval: usize,
    /// Fractions of the interval.
    pub from: Real,
    pub to: Real,
    /// Position in [`Grid::widths`].
    pub width: usize,
    /// Whether it ends at a division of a step.
    pub recorded: bool,
}

/// Instants of the analysis, in s.
#[derive(Clone, Debug)]
pub(super) struct Grid {
    pub steps: usize,
    pub step: Real,
    pub divisions: usize,
    /// Every function is linear inside each interval.
    pub intervals: Vec<[Real; 2]>,
    pub events: Vec<Event>,
    /// Different durations of the events.
    pub widths: Vec<Real>,
}

/// Value of a sum of functions over a grid.
#[derive(Clone, Debug)]
pub(super) struct Sampled {
    /// At the start and at the end of each interval.
    pub start: Vec<Real>,
    pub end: Vec<Real>,
    /// At the divisions of the steps, starting with t = 0. In a jump, the value after it.
    pub recorded: Vec<Real>,
}

impl Grid {
    /// `steps` instants from t = 0, `step` apart, and the `breaks` of the functions.
    pub fn new(steps: usize, step: Real, breaks: impl Iterator<Item = Real>) -> EResult<Self> {
        finite(&[step])?;
        if steps < 2 || step <= 0.0 {
            return Err(invalid(
                "the analysis needs two steps or more and a positive time between them.",
            ));
        }
        finite(&[step * steps as Real])?;
        let last = (steps - 1) as Real;
        // In steps, only those that are not already a step.
        let mut inside: Vec<_> = breaks
            .map(|t| t / step)
            .filter(|x| *x > 0.0 && *x < last && (x - x.round()).abs() > SAME)
            .collect();
        finite(&inside)?;
        inside.sort_by(Real::total_cmp);
        inside.dedup_by(|b, a| *b - *a <= SAME);
        let mut inside = inside.into_iter().peekable();
        let mut intervals = Vec::with_capacity(steps - 1 + inside.len());
        for i in 0..steps - 1 {
            let mut start = i as Real;
            while let Some(x) = inside.next_if(|x| *x < (i + 1) as Real) {
                intervals.push([start * step, x * step]);
                start = x;
            }
            intervals.push([start * step, (i + 1) as Real * step]);
        }
        Ok(Self {
            steps,
            step,
            divisions: 1,
            intervals,
            events: Vec::new(),
            widths: Vec::new(),
        })
    }

    /// Divides each step into equal parts.
    pub fn divide(&mut self, divisions: usize) {
        self.divisions = divisions;
        let part = self.step / divisions as Real;
        self.events.clear();
        self.widths = vec![part];
        let near = SAME * self.step;
        let (mut step, mut done) = (0, 0);
        for (interval, &[start, end]) in self.intervals.iter().enumerate() {
            let origin = step as Real * self.step;
            let width = end - start;
            let mut from = start;
            loop {
                let next = origin + (done + 1) as Real * part;
                let recorded = next <= end + near;
                let to = if recorded { next.min(end) } else { end };
                if to - from > near {
                    let length = to - from;
                    let index = if (length - part).abs() <= near {
                        0
                    } else {
                        self.widths.push(length);
                        self.widths.len() - 1
                    };
                    self.events.push(Event {
                        interval,
                        from: (from - start) / width,
                        to: (to - start) / width,
                        width: index,
                        recorded,
                    });
                } else if recorded {
                    // The interval ended at this division up to rounding.
                    if let Some(event) = self.events.last_mut() {
                        event.recorded = true;
                    }
                }
                if recorded {
                    done += 1;
                }
                from = to;
                if end - from <= near {
                    break;
                }
            }
            if done == divisions {
                done = 0;
                step += 1;
            }
        }
    }

    /// Instants with a recorded value.
    pub fn records(&self) -> usize {
        (self.steps - 1) * self.divisions + 1
    }

    /// Sum of functions, each one with its scale and delay.
    pub fn sample<'a>(
        &self,
        terms: impl Iterator<Item = (&'a super::excitation::TimeFunction, Real, Real)>,
    ) -> EResult<Sampled> {
        let mut result = Sampled {
            start: vec![0.0; self.intervals.len()],
            end: vec![0.0; self.intervals.len()],
            recorded: Vec::new(),
        };
        let near = SAME * self.step;
        // Whether some function goes on after the end of each interval.
        let mut active = vec![false; self.intervals.len()];
        for (function, scale, delay) in terms {
            finite(&[scale, delay])?;
            let points = function.points();
            let [first, last] = [points[0][0], points[points.len() - 1][0]].map(|t| t + delay);
            let from = self.intervals.partition_point(|i| i[1] <= first + near);
            for (i, interval) in self.intervals.iter().enumerate().skip(from) {
                if interval[0] >= last - near {
                    break;
                }
                let [a, b] = function.across(interval.map(|t| t - delay));
                result.start[i] += scale * a;
                result.end[i] += scale * b;
                active[i] = true;
            }
        }
        finite(&result.start)?;
        finite(&result.end)?;
        result.recorded.reserve(self.records());
        result.recorded.push(result.start[0]);
        for event in self.events.iter().filter(|e| e.recorded) {
            let (i, x) = (event.interval, event.to);
            let after = i + 1;
            // At the end of its last function a source keeps its last value.
            let value = if 1.0 - x <= SAME && after < active.len() && active[after] {
                result.start[after]
            } else {
                result.start[i] * (1.0 - x) + result.end[i] * x
            };
            result.recorded.push(value);
        }
        Ok(result)
    }
}
