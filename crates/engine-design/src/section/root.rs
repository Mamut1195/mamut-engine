//! Bracketed root of a function that also returns what it computed on the way.
use engine_core::Real;

/// Point of the search: abscissa, function, and the payload of that evaluation.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sample<T> {
    pub x: Real,
    pub f: Real,
    pub value: T,
}

/// Narrows two samples of opposite sign until they enclose the root as closely as binary64
/// allows, or one is within `tolerance`. A jump ends with one sample at each side.
///
/// Secant steps with halved weights, and a bisection whenever the interval has not lost half
/// its width in three steps or a value is infinite.
pub(super) fn narrow<T: Copy>(
    mut low: Sample<T>,
    mut high: Sample<T>,
    tolerance: Real,
    mut eval: impl FnMut(Real) -> Sample<T>,
) -> [Sample<T>; 2] {
    let (mut f_low, mut f_high) = (low.f, high.f);
    let mut width = (high.x - low.x).abs();
    let mut last = 0;
    for step in 1..=400 {
        if low.f.abs() <= tolerance {
            return [low; 2];
        }
        if high.f.abs() <= tolerance {
            return [high; 2];
        }
        let middle = low.x + (high.x - low.x) / 2.0;
        if middle == low.x || middle == high.x {
            break;
        }
        let now = (high.x - low.x).abs();
        let slow = step % 3 == 0 && now > width / 2.0;
        if step % 3 == 0 {
            width = now;
        }
        let secant = low.x - f_low * (high.x - low.x) / (f_high - f_low);
        let between = (secant - low.x) * (secant - high.x) < 0.0;
        let x = if slow || !between { middle } else { secant };
        let sample = eval(x);
        if (sample.f > 0.0) == (low.f > 0.0) {
            low = sample;
            f_low = sample.f;
            if last == 1 {
                f_high /= 2.0;
            }
            last = 1;
        } else {
            high = sample;
            f_high = sample.f;
            if last == 2 {
                f_low /= 2.0;
            }
            last = 2;
        }
    }
    [low, high]
}
