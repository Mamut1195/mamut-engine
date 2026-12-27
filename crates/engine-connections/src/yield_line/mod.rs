//! Yield lines: plates that fail as flat pieces joined by plastic hinges.
//!
//! The load of a mechanism is the work of its hinges over that of the load. Every mechanism
//! gives a load at or above the plastic limit, so an analysis is only as good as its patterns.
//! Each function here searches the least load of a family of patterns; [`Mechanism`] takes any
//! other, and [`least`] finds its best dimensions.
//!
//! The method leaves out membrane action, which helps, and the shear and axial force in the
//! plate, which do not. Work is per unit of plastic moment, so a strength is a work times
//! [`plastic_moment`].

mod bolt;
mod column_flange;
mod end_plate;
mod gap_face;
mod mechanism;
mod minimum;
mod tube;

pub use bolt::HeldBolt;
pub use column_flange::ColumnFlange;
pub use end_plate::{EndPlate, Rib};
pub use gap_face::GapFace;
pub use mechanism::{Mechanism, Node};
pub use minimum::least;
pub use tube::{TubeFace, TubeStrength};

use crate::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// Moment of a beam about the center of its compression flange, N·m, which its rows of bolts balance
/// when it turns about that flange: its moment and its axial force, N, tension positive, at the
/// height of its `axis`. Heights go from that flange, m, and `top` is that of the highest row.
///
/// It is zero when the flange beside the rows is the pressed one.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range, and for an axial force that can pull both
/// flanges: then nothing turns about one of them.
pub fn moment_with_axial(moment: Real, axial: Real, axis: Real, top: Real) -> EResult<Real> {
    let moment = finite(moment, "moment (N·m)")?;
    let axial = finite(axial, "axial force (N)")?;
    if positive(axis, "height of the axis of the beam (m)")? >= top {
        return Err(invalid("The axis of the beam goes below the highest row."));
    }
    let about = moment + axial * axis;
    if about <= 0.0 {
        return Ok(0.0);
    }
    // The compression over the height of the resultant of the bolts, wherever it is.
    if moment < axial * (top - axis) {
        return Err(invalid(
            "The axial force can pull both flanges, and these yield lines turn about a pressed one: check each flange as `held_bolts` or `tees` with its own force.",
        ));
    }
    Ok(about)
}

/// Plastic moment of a plate per width, N·m/m: `t² σ / 4`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values that are not positive.
pub fn plastic_moment(thickness: Real, stress: Real) -> EResult<Real> {
    positive(thickness, "plate thickness (m)")?;
    positive(stress, "plate stress (Pa)")?;
    Ok(thickness * thickness * stress / 4.0)
}

/// Best pattern of a family.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    /// Work of the hinges for a unit movement and a unit plastic moment.
    pub work: Real,
    /// The mechanism, to draw or to check it.
    pub mechanism: Mechanism,
}
