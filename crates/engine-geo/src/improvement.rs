//! Ground improved with stone columns or rigid inclusions, under a wide load.
//!
//! Both take one cell of a grid that goes on in every direction: the column and the soil that
//! goes to it. Units are unprefixed SI: m, N, Pa, N/m³ and rad; settlements and compression are
//! positive.
//!
//! - [`columns`]: stone columns by Priebe (1995), with the settlement of each layer, its strength
//!   as one soil, and the bulging load of Barksdale and Bachus (1983).
//! - [`inclusions`]: rigid inclusions under a load transfer platform, with the load transfer of
//!   the ASIRI recommendations (2012): settlement, stress on the heads and largest force.
//!
//! Drainage by the columns is that of [`crate::consolidation::VerticalDrains`]. Under a footing,
//! which spreads its load, both give too much settlement. No factor of any code is built in.
//! Formulas, sources and limits are in `provenance/ENG-GEO-027.md`.
use engine_core::{EResult, EngineError, Real};

pub mod columns;
pub mod inclusions;

fn invalid(message: impl AsRef<str>) -> EngineError {
    EngineError::new(
        "ENG-E-0010",
        format!("Ground improvement: {}", message.as_ref()),
    )
}

fn finite(value: Real, what: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Ground improvement: {what} = {value} is not finite; give a finite value or check for overflow."),
        ))
    }
}

fn positive(value: Real, what: &str) -> EResult<Real> {
    if finite(value, what)? > 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{what} = {value} must be positive.")))
    }
}

fn not_negative(value: Real, what: &str) -> EResult<Real> {
    if finite(value, what)? >= 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{what} = {value} must not be negative.")))
    }
}

/// An angle of friction, rad: over 0 and under 90°.
fn friction(value: Real, what: &str) -> EResult<Real> {
    if positive(value, what)? < std::f64::consts::FRAC_PI_2 {
        Ok(value)
    } else {
        Err(invalid(format!(
            "{what} = {value} must be under π/2; angles are in rad."
        )))
    }
}
