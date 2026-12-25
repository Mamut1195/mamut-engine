//! Measures of a history of accelerations that guides on comfort compare with their limits.
//!
//! The history is straight between points at equal steps, and its squares are integrated
//! exactly. The limits, and any weight by frequency, are of the caller.

use super::invalid;
use crate::finite;
use engine_core::math;
use engine_core::{EResult, Real};

/// Integral of the square of each straight interval over its duration.
fn squares(values: &[Real]) -> impl Iterator<Item = Real> + '_ {
    values
        .windows(2)
        .map(|v| (v[0] * v[0] + v[0] * v[1] + v[1] * v[1]) / 3.0)
}

fn validate(values: &[Real]) -> EResult<()> {
    finite(values)?;
    if values.len() < 2 {
        return Err(invalid("a history needs two values or more."));
    }
    Ok(())
}

/// Root of the mean square of the whole history.
///
/// # Errors
///
/// ENG-E-0010 with fewer than two values; ENG-E-0008 for nonfinite ones.
pub fn rms(values: &[Real]) -> EResult<Real> {
    validate(values)?;
    let mean = squares(values).sum::<Real>() / (values.len() - 1) as Real;
    finite(&[mean])?;
    Ok(math::sqrt(mean))
}

/// RMS of the last `window` seconds at each point where they are complete; its greatest
/// value is the maximum transient vibration. The window is rounded to whole steps.
///
/// # Errors
///
/// ENG-E-0010 for a window shorter than a step or longer than the history; ENG-E-0008 for
/// nonfinite values.
pub fn running_rms(values: &[Real], time_step: Real, window: Real) -> EResult<Vec<Real>> {
    validate(values)?;
    finite(&[time_step, window])?;
    let steps = (window / time_step).round();
    if time_step <= 0.0 || steps < 1.0 || steps > (values.len() - 1) as Real {
        return Err(invalid(
            "the window of a running RMS goes from one step to the whole history.",
        ));
    }
    let count = steps as usize;
    let squares: Vec<_> = squares(values).collect();
    // The sum starts again in each block, so that its rounding does not grow.
    let mut result = Vec::with_capacity(squares.len() + 1 - count);
    let mut sum = 0.0;
    for end in count..=squares.len() {
        if (end - count) % 1024 == 0 {
            sum = squares[end - count..end].iter().sum::<Real>();
        } else {
            sum += squares[end - 1] - squares[end - 1 - count];
        }
        result.push(math::sqrt((sum / steps).max(0.0)));
    }
    finite(&result)?;
    Ok(result)
}

/// Vibration dose value, `(∫ a⁴ dt)^¼`, in m/s^1.75 for an acceleration.
///
/// # Errors
///
/// ENG-E-0010 for a step that is not positive or fewer than two values; ENG-E-0008 for
/// nonfinite values.
pub fn vibration_dose(values: &[Real], time_step: Real) -> EResult<Real> {
    validate(values)?;
    finite(&[time_step])?;
    if time_step <= 0.0 {
        return Err(invalid("the time between points must be positive."));
    }
    let fourth = |v: &[Real]| {
        let (a, b) = (v[0], v[1]);
        // ∫₀¹ (a + (b − a) x)⁴ dx = (a⁴ + a³b + a²b² + ab³ + b⁴)/5.
        (a * a * (a * a + a * b + b * b) + b * b * (a * b + b * b)) / 5.0
    };
    let sum: Real = values.windows(2).map(fourth).sum();
    let root = math::sqrt(math::sqrt((sum * time_step).max(0.0)));
    finite(&[root])?;
    Ok(root)
}
