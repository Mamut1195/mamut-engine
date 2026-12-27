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
pub use end_plate::EndPlate;
pub use gap_face::GapFace;
pub use mechanism::{Mechanism, Node};
pub use minimum::least;
pub use tube::{TubeFace, TubeStrength};

use crate::positive;
use engine_core::{EResult, Real};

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
