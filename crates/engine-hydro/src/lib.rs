#![forbid(unsafe_code)]
#![deny(missing_docs)]
//! Structures that hold water or bulk solids: tanks and pools, silos, and gravity dams.
//!
//! Three modules that do not depend on each other:
//!
//! - [`tank`]: cylindrical walls, rectangular cells, flotation, and the liquid in an earthquake.
//! - [`silo`]: pressures of a bulk solid on the walls and the hopper.
//! - [`dam`]: sections of a concrete gravity dam, with uplift, cracking and earthquake.
//!
//! No code of practice is named and nothing is factored: unit weights, friction, discharge
//! factors, seismic coefficients and the margins that are enough come from the caller.
//!
//! # Units
//!
//! Unprefixed SI: m, N, Pa, N/m³, kg, s, rad and K. Walls and dams are per metre of length.
//!
//! # Errors
//!
//! `ENG-E-0008` for a value that is not finite, given or computed, and `ENG-E-0010` for data
//! outside what a method admits. Formulas, sources and checks are in
//! `provenance/ENG-HYD-001.md`.

use engine_core::{EResult, EngineError, Real};

mod numeric;

pub mod dam;
pub mod silo;
pub mod tank;

pub(crate) fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message.into())
}

pub(crate) fn finite(value: Real, name: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Hydro: {name} must be finite."),
        ))
    }
}

pub(crate) fn positive(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? > 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("Hydro: {name} must be positive.")))
    }
}

pub(crate) fn not_negative(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? >= 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("Hydro: {name} must not be negative.")))
    }
}
