//! Mechanics of steel members, common to every code.
//!
//! Each file has one job, and each can be used alone:
//!
//! - [`Profile`] gives the [`Properties`] of a profile from its dimensions, with its shear
//!   center, torsion, warping, and monosymmetry, and its [`ShearAreas`].
//! - [`column_buckling`] and [`LateralBuckling`] are the closed forms of buckling of a bar;
//!   [`ThinBar`] solves it for any diagram and supports.
//! - [`PlateField`] gives the critical stress of a wall, also of one that concrete holds on one
//!   side, and [`strip_buckling`] that of the
//!   whole profile.
//! - [`PlasticSection`] is the plastic strength under the six forces.
//! - [`ColumnEnds`] gives the effective length of a column in a frame.
//! - [`member_strength`], [`effective_section`], [`Compactness`], and [`interaction`] turn
//!   those into strengths with the [`Curve`], limits, and factors of the caller.
//! - [`Rules`] gathers those data for a whole member, and [`SectionStrength`] compares it with
//!   its forces.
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
//! let curve = Curve::Perry { imperfection: 0.3, plateau: 0.1, weight: 1.0 };
//! let safety = Safety { strength: 0.9, ..Safety::none() };
//! let column = member_strength(p.gross.area * 350e6, critical, &curve, safety)?;
//! assert!(column.strength < 0.9 * p.gross.area * 350e6);
//! # Ok::<(), engine_core::EngineError>(())
//! ```

mod against;
mod bar;
mod column;
mod compare;
mod critical;
mod design;
mod effective;
mod end_restraint;
mod joint;
mod lateral;
mod midline;
mod pencil;
mod plastic;
mod plate;
mod profile;
mod properties;
mod region;
mod rules;
mod shear_area;
mod strength;
mod strips;

pub(crate) use against::{excess, RINGS};
pub use bar::{BarBuckling, Diagrams, Hold, Support, ThinBar};
pub use column::{column_buckling, ColumnBuckling, Lengths};
pub use compare::{Check, Demand, Finding};
pub use critical::{Critical, LateralFactors};
pub use design::{Bar, SectionStrength, Strengths, WallState};
pub(crate) use effective::idle;
pub use effective::{effective_section, EffectiveSection, EffectiveWidth};
pub use end_restraint::{beam_end_stiffness, ColumnEnds, FarEnd};
pub use lateral::LateralBuckling;
pub use midline::Plate;
pub use plastic::{PlasticSection, Shear};
pub use plate::{Edge, PlateBuckling, PlateField, PlateStress};
pub use profile::{Flange, Flat, Profile};
pub use properties::{Elasticity, Properties};
pub use rules::{
    AxialRule, BendingLimits, BendingRule, CompressionLimits, EffectiveRule, Lateral, Rules,
    ShearRule, TensionRule,
};
pub use shear_area::ShearAreas;
pub use strength::{
    amplification, interaction, member_strength, Compactness, Curve, Interaction, MemberStrength,
    Safety,
};
pub use strips::{strip_buckling, strip_minima, StripBuckling};
