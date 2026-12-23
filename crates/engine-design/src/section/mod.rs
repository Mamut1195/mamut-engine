//! Reinforced concrete sections of any shape under axial force and biaxial bending.
//!
//! Each file has one job: [`Shape`] and [`Bar`] are the geometry, [`Concrete`] and [`Steel`]
//! the material curves, [`StrainLimits`] says where strength is reached, [`Reduction`] how it
//! is reduced, and [`SectionStrength`] joins them.
//!
//! Axes are those of the bars in the analysis: local y and z, with
//! `ε = ε0 + κy z − κz y`, `My = ∫ z σ dA`, and `Mz = −∫ y σ dA`. Forces are always
//! `[axial, My, Mz]` in N and N·m, tension positive, as in the concurrent rows of a result.
//!
//! ```
//! use engine_design::section::*;
//! // Illustrative materials: they are not those of any code.
//! let strength = SectionStrength::new(
//!     Shape::rectangle(0.4, 0.6)?,
//!     Bar::rectangle(0.4, 0.6, 0.06, 3, 4, 500e-6)?,
//!     Concrete::block(25e6, 0.8)?,
//!     Steel::elastic_plastic(200e9, 420e6)?,
//!     StrainLimits { crushing: 0.003, uniform: None, steel: None },
//!     Reduction::none(),
//! )?;
//! let ratio = strength.utilization([-1.5e6, 60e3, 150e3])?;
//! assert!(ratio > 0.0 && ratio < 1.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```

mod integral;
mod limits;
mod material;
mod root;
mod shape;
mod strength;

pub use limits::{Reduction, StrainLimits};
pub use material::{Concrete, Steel};
pub use shape::{Bar, Properties, Shape};
pub use strength::{SectionStrength, StrengthPoint};
