//! Mechanics of steel members, common to every code.
//!
//! Each file has one job, and each can be used alone:
//!
//! - [`Profile`] gives the [`Properties`] of a profile from its dimensions, with its shear
//!   center, torsion, warping, and monosymmetry.
//! - [`column_buckling`] and [`LateralBuckling`] are the closed forms of buckling of a bar;
//!   [`ThinBar`] solves it for any diagram and supports.
//! - [`PlateField`] gives the critical stress of a wall, and [`strip_buckling`] that of the
//!   whole profile.
//! - [`ColumnEnds`] gives the effective length of a column in a frame.
//!
//! Axes and signs are those of the analysis, as in [`crate::section`]: y is the height, z the
//! width, tension is positive, `My = ∫ zσ dA`, and `Mz = −∫ yσ dA`.
//!
//! ```
//! use engine_design::steel::*;
//! // Illustrative values: they are not those of any code.
//! let flange = Flange { width: 0.2, thickness: 0.015 };
//! let profile = Profile::i_section(0.4, flange, flange, 0.009, 0.0)?;
//! let steel = Elasticity { e: 200e9, g: 77e9 };
//! let p = profile.properties();
//! let lengths = Lengths { strong: 6.0, weak: 3.0, torsion: 3.0 };
//! let critical = column_buckling(steel, p, lengths)?.critical;
//! assert!(critical < 200e9 * p.gross.principal[1] * 10.0 / 9.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```

mod bar;
mod column;
mod end_restraint;
mod joint;
mod lateral;
mod midline;
mod pencil;
mod plate;
mod profile;
mod properties;
mod region;
mod strips;

pub use bar::{BarBuckling, Diagrams, Hold, Support, ThinBar};
pub use column::{column_buckling, ColumnBuckling, Lengths};
pub use end_restraint::{beam_end_stiffness, ColumnEnds, FarEnd};
pub use lateral::LateralBuckling;
pub use midline::Plate;
pub use plate::{Edge, PlateBuckling, PlateField, PlateStress};
pub use profile::{Flange, Flat, Profile};
pub use properties::{Elasticity, Properties};
pub use strips::{strip_buckling, strip_minima, StripBuckling};
