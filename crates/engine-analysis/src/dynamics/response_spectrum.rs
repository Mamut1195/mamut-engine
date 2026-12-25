//! Response spectrum of a record of accelerations, and floor spectra.
//!
//! Each period is an oscillator `ü + 2ζω u̇ + ω² u = −a(t)` from rest, integrated exactly
//! for a record that is straight between its points. The peaks are found between the points
//! too, and after the end of the record.
//!
//! A **floor spectrum** is that of the absolute acceleration of a node, from
//! [`super::history::DynamicHistory::accelerations`] or
//! [`crate::time_history::TimeHistoryResults::accelerations`]. It is for equipment much lighter than
//! the floor, because its own force does not act back. The step of the history must follow
//! the equipment: ten points or more in its period.

use super::invalid;
use crate::finite;
use crate::oscillator::Propagator;
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::TAU;

/// Parts of a period in the search of peaks; between them a cubic finds the peak.
const POINTS_PER_PERIOD: Real = 40.0;
/// A period with more parts per step than this one is as stiff as a rigid body.
const MAX_DIVISIONS: Real = 20_000.0;

/// Greatest responses of an oscillator to a record, without sign.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpectralPoint {
    /// Undamped period, s. Zero is a rigid body.
    pub period: Real,
    /// Relative displacement, m.
    pub displacement: Real,
    /// Relative velocity, m/s.
    pub velocity: Real,
    /// Absolute acceleration, m/s².
    pub acceleration: Real,
    /// `ω²` times the displacement, m/s²: the force of the spring over the mass, and what
    /// [`crate::spectrum`] takes.
    pub pseudo_acceleration: Real,
}

/// Spectrum of a record with points every `time_step` seconds from t = 0, for these periods
/// and one damping ratio below one.
///
/// # Errors
///
/// ENG-E-0010 for a record with fewer than two points, a step that is not positive, a
/// negative period, one far shorter than the step, or a damping ratio out of `[0, 1)`;
/// ENG-E-0008 for nonfinite values.
pub fn response_spectrum(
    record: &[Real],
    time_step: Real,
    periods: &[Real],
    damping: Real,
) -> EResult<Vec<SpectralPoint>> {
    finite(record)?;
    finite(periods)?;
    finite(&[time_step, damping])?;
    if record.len() < 2 || time_step <= 0.0 || !(0.0..1.0).contains(&damping) {
        return Err(invalid(
            "a spectrum needs two points or more, a positive step, and a damping ratio in [0, 1).",
        ));
    }
    let point = |&period: &Real| oscillator(record, time_step, period, damping);
    periods.iter().map(point).collect()
}

fn oscillator(
    record: &[Real],
    time_step: Real,
    period: Real,
    damping: Real,
) -> EResult<SpectralPoint> {
    if period < 0.0 {
        return Err(invalid("a period must not be negative."));
    }
    if period == 0.0 {
        let peak = super::peak(record.iter().copied());
        return Ok(SpectralPoint {
            period,
            displacement: 0.0,
            velocity: 0.0,
            acceleration: peak,
            pseudo_acceleration: peak,
        });
    }
    let omega = TAU / period;
    let eigenvalue = omega * omega;
    let divisions = (POINTS_PER_PERIOD * time_step / period).ceil().max(1.0);
    if divisions > MAX_DIVISIONS || !eigenvalue.is_finite() {
        return Err(invalid(
            "a period is far shorter than the step of the record; use zero for a rigid body.",
        ));
    }
    let part = time_step / divisions;
    let across = Propagator::new(eigenvalue, damping, part);
    // State, its derivative, and the absolute acceleration at the last point.
    let resistance = 2.0 * damping * omega;
    let absolute = |s: [Real; 2]| -resistance * s[1] - eigenvalue * s[0];
    let mut state = [0.0; 2];
    let mut peaks = [0.0; 3];
    let mut follow = |state: &mut [Real; 2], p: [Real; 2], h: Real, across: &Propagator| {
        let slope = (p[1] - p[0]) / h;
        let next = across.advance(*state, p, slope);
        let rates = [p[0] + absolute(*state), p[1] + absolute(next)];
        let jerk = |rate: Real, s: [Real; 2]| -resistance * rate - eigenvalue * s[1];
        let parts = [
            ([state[0], next[0]], [state[1], next[1]]),
            ([state[1], next[1]], rates),
            (
                [absolute(*state), absolute(next)],
                [jerk(rates[0], *state), jerk(rates[1], next)],
            ),
        ];
        for (peak, (values, slopes)) in peaks.iter_mut().zip(parts) {
            *peak = greatest(values, slopes, h).max(*peak);
        }
        *state = next;
    };
    for pair in record.windows(2) {
        for k in 0..divisions as usize {
            let at = |k: usize| {
                let part = k as Real / divisions;
                -(pair[0] * (1.0 - part) + pair[1] * part)
            };
            follow(&mut state, [at(k), at(k + 1)], part, &across);
        }
    }
    // One free cycle after the record has the greatest values of the rest.
    let h = period / POINTS_PER_PERIOD;
    let free = Propagator::new(eigenvalue, damping, h);
    for _ in 0..(POINTS_PER_PERIOD / math::sqrt(1.0 - damping * damping))
        .min(1e4)
        .ceil() as usize
    {
        follow(&mut state, [0.0; 2], h, &free);
    }
    finite(&peaks)?;
    let [displacement, velocity, acceleration] = peaks;
    Ok(SpectralPoint {
        period,
        displacement,
        velocity,
        acceleration,
        pseudo_acceleration: eigenvalue * displacement,
    })
}

/// Greatest magnitude in an interval of the cubic with these values and slopes at its ends.
fn greatest(values: [Real; 2], slopes: [Real; 2], h: Real) -> Real {
    let ends = values[0].abs().max(values[1].abs());
    if slopes[0] * slopes[1] >= 0.0 {
        return ends;
    }
    let ([a, b], [da, db]) = (values, slopes.map(|s| s * h));
    // Derivative of the cubic: da + 2 c x + 3 d x².
    let c = 3.0 * (b - a) - 2.0 * da - db;
    let d = 2.0 * (a - b) + da + db;
    let square = c * c - 3.0 * d * da;
    if square < 0.0 {
        return ends;
    }
    let q = -(c + math::sqrt(square).copysign(c));
    let mut peak = ends;
    for x in [q / (3.0 * d), da / q] {
        if x > 0.0 && x < 1.0 {
            peak = peak.max((a + x * (da + x * (c + x * d))).abs());
        }
    }
    peak
}

/// Greatest value of a spectrum over the frequencies from `(1 − fraction) f` to
/// `(1 + fraction) f`, at each period: a floor spectrum that covers the error in the
/// frequencies of the structure. The periods are ascending, and the spectrum is straight
/// between them. The fraction is of the caller.
///
/// # Errors
///
/// ENG-E-0010 for sizes that do not agree, periods out of order, or a fraction out of
/// `[0, 1)`; ENG-E-0008 for nonfinite values.
pub fn broaden(periods: &[Real], values: &[Real], fraction: Real) -> EResult<Vec<Real>> {
    finite(periods)?;
    finite(values)?;
    finite(&[fraction])?;
    if periods.len() != values.len()
        || periods.is_empty()
        || periods[0] < 0.0
        || periods.windows(2).any(|p| p[1] <= p[0])
        || !(0.0..1.0).contains(&fraction)
    {
        return Err(invalid(
            "a spectrum to broaden needs one value per ascending period and a fraction in [0, 1).",
        ));
    }
    let at = |t: Real| {
        let next = periods.partition_point(|p| *p <= t);
        if next == 0 {
            return values[0];
        }
        match periods.get(next) {
            Some(end) => {
                let start = periods[next - 1];
                let part = (t - start) / (end - start);
                values[next - 1] * (1.0 - part) + values[next] * part
            }
            None => values[next - 1],
        }
    };
    let widest = |&t: &Real| {
        let range = [t / (1.0 + fraction), t / (1.0 - fraction)];
        let inside = periods.iter().zip(values);
        let inside = inside.filter(|(p, _)| range[0] <= **p && **p <= range[1]);
        let inside = inside.map(|(_, v)| *v);
        inside.fold(at(range[0]).max(at(range[1])), Real::max)
    };
    Ok(periods.iter().map(widest).collect())
}
