//! Embedded walls: sheet piles, diaphragm walls and lines of piles that hold an excavation, per
//! metre of wall.
//!
//! # Units and signs
//!
//! Unprefixed SI: m, Pa, N/m (force per metre of wall), N·m/m, N/m³ and rad. Depth is positive
//! downward from the top of the wall, which is also the top of the retained ground. Pressures,
//! deflections and shear forces are positive toward the excavation; a bending moment is positive
//! with tension on the retained side. Supports push toward the retained ground. Nothing is
//! factored: reduce the strengths or the passive pressures first.
//!
//! # Pieces
//!
//! - [`WallLayer`] is the ground, with the active and passive pressures of
//!   [`earth_pressure`](crate::earth_pressure), and [`Conditions`] the excavation, the water,
//!   still or flowing around the toe, and the loads.
//! - Limit equilibrium gives the least depth of a wall, one function per method:
//!   [`cantilever`], [`cantilever_blum`], [`free_earth`] and [`fixed_earth`].
//! - [`StagedWall`] is the elastic wall on springs that yield at the active and passive
//!   pressures, with any number of supports, stage by stage and with memory of the previous ones.
//! - [`ClayBottom`] and [`Piping`] check the bottom of the excavation, and [`free_length`] gives
//!   where the bond of an anchor may start.
//!
//! For a line of piles, multiply the coefficients under the excavation by the width that pushes
//! over the spacing. Formulas, sources and limits are in `provenance/ENG-GEO-018.md`.
//!
//! ```
//! use engine_geo::earth_pressure::Lateral;
//! use engine_geo::sheet_wall::*;
//! // Sand with φ = 30° (Ka = 1/3, Kp = 3), excavated 4 m, and an anchor 1 m deep.
//! let phi = 30_f64.to_radians();
//! let sand = WallLayer {
//!     thickness: 20.0,
//!     unit_weight: 18e3,
//!     saturated_unit_weight: 20e3,
//!     active: Lateral::rankine_active(phi, 0.0)?,
//!     passive: Lateral::rankine_passive(phi, 0.0)?,
//!     drainage: Drainage::Drained,
//! };
//! let conditions = Conditions::dry(4.0);
//! let alone = cantilever(&[sand], &conditions)?;
//! let anchored = free_earth(&[sand], &conditions, 1.0)?;
//! assert!(anchored.toe < alone.toe);
//! assert!(anchored.support.unwrap().force > 0.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use engine_core::{EResult, EngineError, Real};

mod base;
mod ground;
mod limit;
mod staged;

pub use base::{free_length, skempton, ClayBottom, Piping};
pub use ground::{Conditions, Drainage, WallLayer};
pub use limit::{cantilever, cantilever_blum, fixed_earth, free_earth, LimitWall, WallSection};
pub use staged::{SoilPoint, SpringLayer, Stage, StageResult, StagedWall, Support, WallPoint};

/// Points and weights of Gauss of order 4 in `[−1, 1]`, exact up to degree 7.
const GAUSS: [(Real, Real); 4] = [
    (-0.861_136_311_594_052_6, 0.347_854_845_137_453_85),
    (-0.339_981_043_584_856_26, 0.652_145_154_862_546_2),
    (0.339_981_043_584_856_26, 0.652_145_154_862_546_2),
    (0.861_136_311_594_052_6, 0.347_854_845_137_453_85),
];

fn invalid(message: impl std::fmt::Display) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Embedded wall: {message}"))
}

fn finite(value: Real, name: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Embedded wall: {name} must be finite."),
        ))
    }
}

fn positive(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? > 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{name} must be positive.")))
    }
}

fn not_negative(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? >= 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{name} must not be negative.")))
    }
}
