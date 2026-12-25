//! Drag force and neutral plane of a pile in ground that settles, from forces alone.
//!
//! Ground that settles more than the pile hangs from it: the friction above the neutral plane
//! pushes down, and that below holds the pile. The neutral plane is where both sides balance
//! (Fellenius 1988; FHWA NHI-16-009, 7.3.5.7 and 7.3.6.1):
//!
//! `Qd + ∫₀ᶻ negative = toe + ∫ᶻ positive`
//!
//! The largest force in the pile is there. All the friction is taken as mobilised, with a sharp
//! change of direction, which gives the largest drag force. [`axial`](super::axial) finds the
//! same with t-z curves and the settlement of the ground, and gives the settlement too.
//!
//! The drag force is a matter for the strength of the pile and for its settlement. It does not
//! lower the resistance of the ground: a pile that fails goes down more than the ground around it.
//! Live loads take the place of drag force, so give only the permanent load, without factors.
use super::capacity::Shaft;
use super::check::{finite, invalid, non_negative};
use engine_core::{EResult, Real};

/// Where the friction changes direction, and the forces there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NeutralPlane {
    /// Depth, m. Zero when the head load already takes all the resistance, and the length of the
    /// pile when the toe holds everything.
    pub depth: Real,
    /// Friction that hangs from the pile above it, N.
    pub drag_force: Real,
    /// Largest force in the pile, permanent load and drag force, N.
    pub largest_force: Real,
    /// Force at the toe, N; below the resistance given when the toe holds everything.
    pub toe_force: Real,
}

/// Finds the neutral plane of a pile of a given `length`, m.
///
/// `negative` is the friction of the ground that settles and `positive` the one that holds the
/// pile; they can be the same. `toe` is the toe resistance that the movement mobilises, N: less
/// of it raises the plane and lowers the drag force, so the whole of it gives the largest force.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for negative ones, a shaft deeper than
/// the pile, or a permanent load above the resistance.
pub fn find(
    negative: &Shaft,
    positive: &Shaft,
    length: Real,
    permanent_load: Real,
    toe: Real,
) -> EResult<NeutralPlane> {
    super::check::positive(length, "pile length (m)")?;
    non_negative(permanent_load, "permanent load (N)")?;
    non_negative(toe, "toe resistance (N)")?;
    if negative.bottom().max(positive.bottom()) > length {
        return Err(invalid("the shaft goes deeper than the pile."));
    }
    let resistance = finite(positive.resistance() + toe, "pile resistance (N)")?;
    if permanent_load > resistance {
        return Err(invalid(format!(
            "the permanent load {permanent_load} N exceeds the resistance {resistance} N, so the whole shaft holds the pile and there is no neutral plane."
        )));
    }
    let pushing = |depth: Real| permanent_load + negative.above(depth);
    let excess = |depth: Real| pushing(depth) + positive.above(depth) - resistance;
    let depth = if excess(length) <= 0.0 {
        length
    } else {
        // The excess never falls with depth.
        let (mut low, mut high) = (0.0, length);
        for _ in 0..200 {
            let middle = 0.5 * (low + high);
            if middle <= low || middle >= high {
                break;
            }
            if excess(middle) < 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        high
    };
    let drag_force = negative.above(depth);
    let largest_force = pushing(depth);
    Ok(NeutralPlane {
        depth,
        drag_force,
        largest_force,
        toe_force: toe.min(largest_force),
    })
}
