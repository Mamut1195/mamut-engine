//! Sections and beams of several materials that work together.
//!
//! [`Construction`] follows the elastic stresses of a section whose parts appear at different
//! times, creep, shrink, and hold tendons. What each part carries when the work ends is the
//! initial strain of [`crate::section::Section`], which gives its service state and strength.
//!
//! [`CompositeBeam`] gives the deflections, the forces, and the slip of a beam whose
//! connectors are not rigid.

mod beam;
mod construction;

pub use beam::{
    BeamLoad, BeamPart, BeamStation, BeamSupport, CompositeBeam, ConnectorForces, Connectors,
};
pub use construction::{Added, Construction, Interval, Piece, PieceState, Stage, StageState};
