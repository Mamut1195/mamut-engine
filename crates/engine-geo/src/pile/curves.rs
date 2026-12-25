//! Curves of the ground along a pile, from those of one depth.
//!
//! [`py`](crate::py) and [`tz`](crate::tz) give a curve at one depth, with the points and the
//! plateau that the caller asks for. Here those points are chosen, so that a whole pile can be
//! built from the properties of its layers.
use super::check::non_negative;
use crate::py::{self, MatlockParams, PyCurve, ReeseParams, Sampling};
use crate::tz::{self, TzCurve, UserTraction};
use engine_core::{EResult, Real};

/// Points between the origin and the plateau.
const POINTS: u32 = 24;

/// `POINTS` displacements up to `end`, closer near the origin, where the curves bend most, and a
/// plateau to twice as far.
fn sampling(end: Real) -> Sampling {
    let at = |i: u32| {
        let part = Real::from(i) / Real::from(POINTS);
        end * part * part * part
    };
    Sampling {
        positive_y_m: (1..POINTS).map(at).collect(),
        plateau_y_m: Some(2.0 * end),
    }
}

/// Curve of Matlock (1970) for soft clay and static load. The cube root of the displacement is
/// followed with 24 chords, which at equal steps of the resistance are all as close.
///
/// # Errors
/// Those of [`py::matlock_soft_clay`].
pub fn matlock(soil: &MatlockParams) -> EResult<PyCurve> {
    // 8·yc, with yc = 2.5·ε50·d; what is missing is an error of the curve itself.
    let end = 20.0 * soil.epsilon_50.unwrap_or(1.0) * soil.diameter_m.unwrap_or(1.0);
    Ok(py::matlock_soft_clay(soil, &sampling(end))?.curve)
}

/// Curve of Reese, Cox, and Koop (1974) for sand and static load.
///
/// # Errors
/// Those of [`py::reese_sand`].
pub fn reese(soil: &ReeseParams) -> EResult<PyCurve> {
    let end = 3.0 * soil.diameter_m.unwrap_or(1.0) / 80.0;
    Ok(py::reese_sand(soil, &sampling(end))?.curve)
}

/// Friction with the shape of a curve whose largest value is 1, and the resistance of this depth
/// in compression and in tension, Pa. Along a [`Span`](super::axial::Span) with the same shape at
/// both ends, the friction follows a resistance that varies in a straight line.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for negative ones.
pub fn friction(shape: &TzCurve, compression: Real, tension: Real) -> EResult<TzCurve> {
    non_negative(compression, "unit shaft resistance (Pa)")?;
    non_negative(tension, "unit shaft resistance in tension (Pa)")?;
    let points = shape
        .points()
        .iter()
        .map(|&(z, t)| (z, t * if z < 0.0 { tension } else { compression }));
    tz::user(Some(points.collect()), UserTraction::Explicit)
}
