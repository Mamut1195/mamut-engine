//! Sliding block of Newmark.
use super::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// What a sliding block does in an earthquake.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Displacement {
    /// Displacement when it stops, m.
    pub total: Real,
    /// Largest velocity relative to the ground, m/s.
    pub peak_velocity: Real,
}

/// Permanent displacement of a rigid block that slides, only downhill, while the acceleration
/// exceeds the critical one and until its relative velocity is zero.
///
/// `record` are accelerations, m/s², every `step` seconds, joined by straight lines; the solution
/// is exact for them. They are positive when the inertia pushes the mass downhill, so try the
/// record with both signs. After the record the acceleration is zero. `critical` is in m/s²: `g`
/// times [`Slope::critical_acceleration`](super::Slope::critical_acceleration) or
/// [`InfiniteSlope::critical_acceleration`](super::InfiniteSlope::critical_acceleration).
///
/// The displacement is along the horizontal direction of the record; on a steep slip plane the
/// real one is larger. The block is rigid and its strength does not fall as it slides: with soils
/// that lose strength, or slides as deep as the wavelength of the shaking, the result is not
/// safe.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for less than two points, or a
/// step or critical acceleration that is not positive.
pub fn newmark_displacement(record: &[Real], step: Real, critical: Real) -> EResult<Displacement> {
    positive(step, "time step (s)")?;
    positive(critical, "critical acceleration (m/s²)")?;
    if record.len() < 2 {
        return Err(invalid("the record needs at least two points."));
    }
    for a in record {
        finite(*a, "acceleration (m/s²)")?;
    }
    let (mut velocity, mut total, mut peak): (Real, Real, Real) = (0.0, 0.0, 0.0);
    for pair in record.windows(2) {
        let (start, end) = (pair[0] - critical, pair[1] - critical);
        let jerk = (end - start) / step;
        let mut time = 0.0;
        while time < step {
            let excess = start + jerk * time;
            if velocity == 0.0 && excess <= 0.0 {
                // At rest until the excess becomes positive, if it does.
                let rise = -start / jerk;
                if end <= 0.0 || jerk <= 0.0 || rise >= step {
                    break;
                }
                if rise > time {
                    time = rise;
                    continue;
                }
            }
            let left = step - time;
            let stop = stop_time(velocity, excess, jerk).filter(|t| *t < left);
            let t = stop.unwrap_or(left);
            total += t * (velocity + t * (excess / 2.0 + t * jerk / 6.0));
            if excess > 0.0 && jerk < 0.0 && -excess / jerk < t {
                peak = peak.max(velocity - excess * excess / (2.0 * jerk));
            }
            velocity = if stop.is_some() {
                0.0
            } else {
                (velocity + t * (excess + t * jerk / 2.0)).max(0.0)
            };
            peak = peak.max(velocity);
            time = if stop.is_some() { time + t } else { step };
        }
    }
    total += velocity * velocity / (2.0 * critical);
    finite(total, "displacement (m)")?;
    Ok(Displacement {
        total,
        peak_velocity: peak,
    })
}

/// First positive root of `v + a·t + j·t²/2`, with `v ≥ 0`.
fn stop_time(v: Real, a: Real, j: Real) -> Option<Real> {
    let positive = |t: Real| (t.is_finite() && t > 0.0).then_some(t);
    if v == 0.0 {
        return positive(-2.0 * a / j);
    }
    let root = a * a - 2.0 * j * v;
    if root < 0.0 {
        return None;
    }
    // Both roots without cancellation: 2v/(−a ± √…) .
    let root = math::sqrt(root);
    let roots = [2.0 * v / (-a + root), 2.0 * v / (-a - root)];
    roots.into_iter().filter_map(positive).reduce(Real::min)
}
