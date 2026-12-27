//! Reinforced concrete sections of any shape under axial force and biaxial bending.
//!
//! Each file has one job: [`Shape`] and [`Bar`] are the geometry, [`Concrete`] and [`Steel`]
//! the material curves, and [`Section`] joins them. [`StrainLimits`] says where strength is
//! reached and [`Reduction`] how it is reduced; [`SectionStrength`] applies both to a section.
//! [`ServiceState`] is the cracked section under given forces, and [`Bond`] gives the spacing
//! of its [`Cracks`]. [`MeanState`] joins the cracked section with the whole one, for deflections.
//! [`Balanced`] is the state where the concrete crushes and the farthest steel yields at once.
//! [`Hoops`] and [`Unconfined`] give the curve of a confined core.
//!
//! [`Section::with_profile`] adds structural steel, [`Section::with_addition`] concrete cast
//! later, and [`Section::with_tendons`] prestressed steel, each with the strain that it had
//! before the section worked. [`Section::with_slender_walls`] lets the walls of a profile
//! buckle by themselves.
//!
//! Axes are those of the bars in the analysis: local y and z, with
//! `ε = ε0 + κy z − κz y`, `My = ∫ z σ dA`, and `Mz = −∫ y σ dA`. Forces are always
//! `[axial, My, Mz]` in N and N·m, tension positive, as in the concurrent rows of a result.
//!
//! ```
//! use engine_design::section::*;
//! // Illustrative materials: they are not those of any code.
//! let section = Section::new(Shape::rectangle(0.4, 0.6)?, Concrete::block(25e6, 0.8)?)
//!     .with_bars(
//!         Bar::rectangle(0.4, 0.6, 0.06, 3, 4, 500e-6)?,
//!         Steel::elastic_plastic(200e9, 420e6)?,
//!     )?;
//! let strength = SectionStrength::new(
//!     section,
//!     StrainLimits { crushing: 0.003, uniform: None, steel: None },
//!     Reduction::none(),
//! )?;
//! let ratio = strength.utilization([-1.5e6, 60e3, 150e3])?;
//! assert!(ratio > 0.0 && ratio < 1.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```

mod balanced;
mod confinement;
mod cracks;
mod integral;
mod joined;
mod limits;
mod local;
mod material;
mod mean;
mod parts;
mod root;
mod service;
mod shape;
mod strength;

pub use balanced::{Balanced, BalancedSteel};
pub use confinement::{Core, Hoops, Unconfined};
pub use cracks::{Bond, Cracks};
pub use limits::{Reduction, StrainLimits};
pub use local::{SlenderWall, SlenderWalls, WallCheck, WallForm};
pub use material::{Concrete, Steel};
pub use mean::{MeanState, Stiffening};
pub use parts::Section;
pub use service::{CrackWidth, ServiceState};
pub use shape::{Bar, Properties, Shape};
pub use strength::{SectionStrength, StrengthPoint};
