//! Earth pressure on basement and retaining walls, per metre of wall: coefficients, pressure of
//! layered ground with water, and pressure of line and strip loads on the surface.
//!
//! # Units and signs
//!
//! Unprefixed SI, unlike the kPa of the stress profile in this crate: m, Pa, N/m (force per metre
//! of wall), N·m/m, N/m³ and rad. Depth is positive downward from the ground surface at the wall.
//! Pressures and forces are positive when they push on the wall. Nothing is factored.
//!
//! # Pieces
//!
//! - A **coefficient** comes from one function per method: [`at_rest`], [`rankine_active`],
//!   [`rankine_passive`], [`coulomb_active`], [`coulomb_passive`], [`mononobe_okabe_active`],
//!   [`mononobe_okabe_passive`]. Each says when it has no solution, which is an error.
//! - [`Ground::pressure`] turns layers, water and a uniform surcharge into three
//!   [`Distribution`]s, exact and linear by pieces: soil, surcharge and water.
//! - [`LineLoad`] and [`StripLoad`] are elastic pressures, with closed forms for their resultant.
//! - [`basement`] has what an earthquake adds on a wall that its building holds.
//! - All of them are a [`Thrust`]: the force above any depth and its moment there.
//!
//! No method here says where a seismic increment acts: give it as a [`PointForce`] at the depth
//! you choose or as a [`Distribution`]. Formulas and sources are in
//! `provenance/ENG-GEO-014.md`.
//!
//! ```
//! use engine_geo::earth_pressure::*;
//! // 4 m of sand, water at 3 m, 10 kPa on the surface, wall that yields.
//! let ground = Ground {
//!     layers: vec![Layer {
//!         thickness: 4.0,
//!         unit_weight: 18e3,
//!         saturated_unit_weight: 20e3,
//!         lateral: Lateral::rankine_active(30_f64.to_radians(), 0.0)?, // Ka = 1/3
//!     }],
//!     water: Some(Water { depth: 3.0, unit_weight: 10e3 }),
//!     surcharge: 10e3,
//! };
//! let pressure = ground.pressure(Crack::Dry)?;
//! let soil = pressure.soil.resultant()?;
//! // (18·3²/2 + 18·3·1 + 10·1²/2)/3 = 140/3 kN/m
//! assert!((soil.force - 140e3 / 3.0).abs() < 1e-6);
//! assert!((pressure.surcharge.resultant()?.arm().unwrap() - 2.0).abs() < 1e-12);
//! assert!((pressure.water.resultant()?.force - 5e3).abs() < 1e-9);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use engine_core::{EResult, EngineError, Real};

pub mod basement;
mod coefficients;
mod distribution;
mod ground;
mod surface_load;

pub use coefficients::{
    at_rest, coulomb_active, coulomb_passive, mononobe_okabe_active, mononobe_okabe_passive,
    rankine_active, rankine_passive, Backfill, Seismic,
};
pub(crate) use distribution::DEPTH_TOLERANCE;
pub use distribution::{Cut, Distribution, PointForce, Segment, Thrust};
pub use ground::{Crack, Ground, GroundPressure, Lateral, Layer, Water};
pub use surface_load::{LineLoad, StripLoad};

pub(crate) fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message.into())
}

pub(crate) fn finite(value: Real, name: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Earth pressure: {name} must be finite."),
        ))
    }
}

pub(crate) fn positive(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? > 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("Earth pressure: {name} must be positive.")))
    }
}

pub(crate) fn not_negative(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? >= 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!(
            "Earth pressure: {name} must not be negative."
        )))
    }
}
