//! Checks of the data of a pile, with messages that name the datum.
use engine_core::{EResult, EngineError, Real};

pub(super) fn finite(value: Real, what: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!(
                "Pile: {what} = {value} is not finite; give a finite value or check for overflow."
            ),
        ))
    }
}

pub(super) fn invalid(message: impl AsRef<str>) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Pile: {}", message.as_ref()))
}

pub(super) fn positive(value: Real, what: &str) -> EResult<Real> {
    finite(value, what)?;
    if value > 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{what} = {value} must be positive.")))
    }
}

pub(super) fn non_negative(value: Real, what: &str) -> EResult<Real> {
    finite(value, what)?;
    if value >= 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{what} = {value} must not be negative.")))
    }
}
