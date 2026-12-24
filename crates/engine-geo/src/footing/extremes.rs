//! Largest value of a check over a box of forces that do not act together.
//!
//! A response spectrum gives the smallest and the largest value of each force. Any state in
//! that box may happen, and testing only its vertices is exact for some checks of a rectangular
//! footing and not for others. provenance/ENG-GEO-015.md has the proofs, the counterexamples
//! and the measured errors:
//!
//! | check | vertices are enough |
//! |---|---|
//! | equilibrium, largest pressure, contact fraction | yes, proven |
//! | overturning of each edge, uplift, sliding without adhesion | yes, proven |
//! | sliding with adhesion on the contact area | only if the node is over the center and the sides are parallel to the axes of the forces, proven |
//! | force and moment on a part cut by a line, less a uniform weight | only for the largest upward moment under a moment about one axis, proven |
//! | bearing capacity | no |
//!
//! [`largest_in_box`] searches the box for the rest.
use super::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// First and last step of a climb, as a part of each range. A longer first step jumps over the
/// peaks near tipping.
const FIRST_STEP: Real = 1.0 / 8.0;
const LAST_STEP: Real = 1.0 / 1024.0;
/// Relative gain that is not rounding: on a flat part, rounding must not lead the climb away.
const GAIN: Real = 1e-9;
/// Most climbs from equal values.
const TIED: usize = 4;

/// Result of [`largest_in_box`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extreme<const D: usize> {
    /// Largest value found. The function takes it at `at`, so the true one is never smaller.
    pub value: Real,
    /// Where it is, in the variables of the box.
    pub at: [Real; D],
    /// Largest value at a vertex of the box.
    pub at_vertices: Real,
    /// Times the function was called.
    pub evaluations: usize,
}

/// Largest value of `f` in the box between `min` and `max`.
///
/// The variables are the caller's: the five forces of a reaction, or fewer. Pressure and cuts
/// depend only on the vertical force and the two moments at the base, so three are enough when
/// each of those moments has its own range. Variables with no width cost nothing. **Put first
/// the vertical force between the footing and the ground**, weight included: when its range is
/// positive it is searched by equal ratios, because what happens near tipping takes a small part
/// of a wide range.
///
/// `f` returns the value to make large, such as demand over resistance, and `Real::INFINITY`
/// for a state that fails with no finite value, such as one without equilibrium; that ends the
/// search. To find a smallest value, return it with its sign changed.
///
/// It evaluates the vertices and the middle of the edges. Then it climbs from the best of them
/// with the first variable at each end and in the middle (up to four if they tie), by steps
/// along the axes that shrink to 1/1024 of each range. The same input always gives the same
/// result, never below that of the best vertex. **It is a local search, not a bound**: a narrow
/// peak away from those points can be missed. provenance/ENG-GEO-015.md gives the error
/// measured against a much longer search.
///
/// ```
/// use engine_geo::footing::*;
/// // Shear 0.25 m from the +x edge of a 1 m × 1 m footing: M = 100 kN·m, N from 222 to 400 kN.
/// let plan = Plan::rectangle(1.0, 1.0, [0.0, 0.0], 0.0)?;
/// let line = Line { point: [0.25, 0.0], direction: [0.0, -1.0] };
/// let found = largest_in_box([222e3], [400e3], |[n]| {
///     let load = Load { n, mx: 0.0, my: 100e3, about: [0.0, 0.0] };
///     Ok(match plan.contact(load)? {
///         Contact::Pressed(p) => plan.cut(p.plane, line)?.force,
///         Contact::NoEquilibrium(_) => f64::INFINITY,
///     })
/// })?;
/// // 222 kN at both ends, and 243 kN between them.
/// assert!(found.at_vertices < 222.3e3 && found.value > 243e3);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
///
/// # Errors
/// `ENG-E-0008` for limits that are not finite or a value that is not a number, `ENG-E-0010`
/// for a smallest value above the largest, and any error of `f`.
pub fn largest_in_box<const D: usize>(
    min: [Real; D],
    max: [Real; D],
    mut f: impl FnMut([Real; D]) -> EResult<Real>,
) -> EResult<Extreme<D>> {
    const { assert!(D >= 1 && D <= 8, "the box has from one to eight variables") };
    let mut free = Vec::with_capacity(D);
    for i in 0..D {
        finite(min[i], "smallest value of a range")?;
        finite(max[i], "largest value of a range")?;
        finite(max[i] - min[i], "width of a range")?;
        if min[i] > max[i] {
            return Err(invalid(format!(
                "Footing: the smallest value of range {i} is above the largest; swap them."
            )));
        }
        if min[i] < max[i] {
            free.push(i);
        }
    }
    // The pressure depends on the moments over the first variable, so what happens near tipping
    // takes a small part of a wide range of it: equal ratios see it, and equal steps do not.
    let ratio =
        (min[0] > 0.0 && max[0] / min[0] < Real::INFINITY).then(|| math::ln(max[0] / min[0]));
    // Points in parts of each range, from 0 to 1.
    let place = |u: [Real; D]| -> [Real; D] {
        std::array::from_fn(|i| {
            if u[i] == 0.0 {
                min[i]
            } else if u[i] == 1.0 {
                max[i]
            } else if let (0, Some(ratio)) = (i, ratio) {
                (min[0] * math::exp(ratio * u[0])).clamp(min[0], max[0])
            } else {
                min[i] + (max[i] - min[i]) * u[i]
            }
        })
    };
    let mut evaluations = 0;
    let mut value = |u: [Real; D]| -> EResult<Real> {
        evaluations += 1;
        let v = f(place(u))?;
        if v.is_nan() {
            return Err(EngineError::new(
                "ENG-E-0008",
                "Footing: the value to search for is not a number.",
            ));
        }
        Ok(v)
    };

    let mut starts = Vec::with_capacity((free.len() + 2) << free.len());
    for vertex in 0..1usize << free.len() {
        let mut u = [0.0; D];
        for (bit, &i) in free.iter().enumerate() {
            u[i] = (vertex >> bit & 1) as Real;
        }
        starts.push((value(u)?, u));
    }
    let mut best = starts[0];
    for &start in &starts {
        if start.0 > best.0 {
            best = start;
        }
    }
    let at_vertices = best.0;
    if best.0 < Real::INFINITY {
        for k in 0..starts.len() {
            for &i in &free {
                let mut u = starts[k].1;
                if u[i] == 0.0 {
                    u[i] = 0.5;
                    starts.push((value(u)?, u));
                }
            }
        }
        for level in [0.0, 0.5, 1.0] {
            let there = || starts.iter().filter(|(_, u)| u[0] == level);
            let top = there().fold(Real::NEG_INFINITY, |top, p| top.max(p.0));
            // On a flat part every vertex leads to its own peak.
            let tied = there().filter(|p| !gains(top, p.0)).take(TIED);
            for &start in tied {
                let peak = climb(start, &free, &mut value)?;
                if peak.0 > best.0 {
                    best = peak;
                }
            }
        }
    }
    Ok(Extreme {
        value: best.0,
        at: place(best.1),
        at_vertices,
        evaluations,
    })
}

fn gains(new: Real, old: Real) -> bool {
    new > old + GAIN * old.abs()
}

/// Pattern search of Hooke and Jeeves inside the unit box.
fn climb<const D: usize>(
    mut best: (Real, [Real; D]),
    free: &[usize],
    value: &mut impl FnMut([Real; D]) -> EResult<Real>,
) -> EResult<(Real, [Real; D])> {
    let mut step = FIRST_STEP;
    while step >= LAST_STEP && best.0 < Real::INFINITY {
        let before = best;
        for &i in free {
            for sign in [1.0, -1.0] {
                let mut u = best.1;
                u[i] = (u[i] + sign * step).clamp(0.0, 1.0);
                if u[i] != best.1[i] {
                    let v = value(u)?;
                    if gains(v, best.0) {
                        best = (v, u);
                        break;
                    }
                }
            }
        }
        if best.0 > before.0 {
            // Once more the same way, which follows ridges oblique to the axes.
            let u = std::array::from_fn(|i| (2.0 * best.1[i] - before.1[i]).clamp(0.0, 1.0));
            if u != best.1 {
                let v = value(u)?;
                if gains(v, best.0) {
                    best = (v, u);
                }
            }
        } else {
            step *= 0.5;
        }
    }
    Ok(best)
}
