//! Sections and beams of several materials that work together.
//!
//! [`Construction`] follows the elastic stresses of a section whose parts appear at different
//! times, creep, shrink, and hold tendons. What each part carries when the work ends is the
//! initial strain of [`crate::section::Section`], which gives its service state and strength.

mod construction;

pub use construction::{Added, Construction, Interval, Piece, PieceState, Stage, StageState};
