//! Concrete gravity dam, per metre: forces on any section, stresses at its faces, sliding,
//! overturning and cracking. Each action stays apart, unfactored.
//!
//! # Axes and signs
//!
//! SI per metre of dam. `x` goes downstream and `y` up; levels are values of `y`. A section is a
//! straight cut from the upstream face to the downstream one, level or sloping, and the dam above
//! it is a rigid body.
//!
//! - Horizontal forces are positive downstream, vertical ones downward.
//! - Moments are about the downstream end of the section. [`Action`]s give apart that of the
//!   vertical force, positive when it holds the dam down, and that of the horizontal one,
//!   positive when it tips the dam downstream.
//! - Stresses are positive in compression.
//!
//! # Use
//!
//! 1. [`Dam::new`], and [`Dam::section`] for each cut.
//! 2. [`Section::actions`] gives each action and [`combine`] adds them with the factors of the
//!    caller.
//! 3. [`Section::resultant`], [`Section::sliding`], [`tipping`] and [`Section::face_stresses`]
//!    are the checks. What margin is enough is for the caller to say.
//! 4. [`Section::crack`] finds how far the section opens from either face, with the water in it.
//!
//! The beam formula of the gravity method is good for sections above about a third of the height;
//! near the base the real stresses depend on the foundation.
//!
//! ```
//! use engine_hydro::dam::*;
//! // Triangular dam of 30 m with the reservoir full, no uplift.
//! let dam = Dam::new(vec![[0.0, 0.0], [24.0, 0.0], [0.0, 30.0]], vec![], 24e3)?;
//! let base = dam.section(Cut::level(0.0))?;
//! let loading = Loading { headwater: Some(30.0), ..Loading::new(9.81e3) };
//! let actions = base.actions(&loading)?;
//! let total = combine(&actions, |_| 1.0)?;
//! let r = base.resultant(&total)?;
//! assert!((r.normal - 24e3 * 24.0 * 30.0 / 2.0).abs() < 1e-6);
//! assert!((r.shear - 9.81e3 * 30.0 * 30.0 / 2.0).abs() < 1e-6);
//! assert_eq!(base.crack(&loading, &actions, |_| 1.0)?, Cracking::Closed);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
mod actions;
mod checks;
mod crack;
mod hydrodynamic;
mod section;
mod uplift;

pub use actions::{combine, Action, Cause, Earthquake, Ice, Loading, Silt, Total};
pub use checks::{tipping, FaceStress, Resultant, Tipping};
pub use crack::{Crack, Cracking};
pub use hydrodynamic::{Hydrodynamic, ReservoirWave};
pub use section::{Cut, Dam, Face, Section};
pub use uplift::{CrackWater, Drain, Uplift};
