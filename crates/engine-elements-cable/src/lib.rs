#![forbid(unsafe_code)]
//! Cables and bars with large displacements in space.
//!
//! The base of guyed masts, power lines, cable nets, and reticulated domes. SI units; tension
//! is positive; strains are small and displacements are not limited. Each part stands alone:
//!
//! | Module | What it answers |
//! | --- | --- |
//! | [`catenary`] | Exact elastic cable under a uniform load: end forces, sag, tangent, length. |
//! | [`bar`] | Straight bar, also only in tension or only in compression, and pretension. |
//! | [`network`] | Nodes joined by those parts: residual, tangent, reactions. |
//! | [`equilibrium`] | Newton under control of load, displacement, or arc length; limit and bifurcation points. |
//! | [`force_density`] | Shape of a net from its force densities, also with imposed lengths or forces. |
//! | [`relaxation`] | Shape or equilibrium by dynamic relaxation with kinetic damping. |
//! | [`mod@line`] | Conductors of power lines: change of state, ruling span, and suspension strings. |
//! | [`element`] | The cable and the bar as `element/1`, to join them to frames. |
//!
//! `equilibrium` only knows the trait [`equilibrium::Problem`], not cables.
//!
//! No code of practice is named and no coefficient of any is included: drag, ice, and limits of
//! tension come from the caller. Errors: `ENG-E-0008` for values that are not finite,
//! `ENG-E-0010` for invalid data, `ENG-E-0006` for a singular stiffness, and `ENG-E-0007`
//! without convergence. Results are deterministic.
//!
//! ```
//! use engine_elements_cable::catenary::Cable;
//! // 100 m between supports at the same level, 102 m of cable, 20 N/m, EA = 30 MN.
//! let cable = Cable::new(102.0, 30e6, [0.0, 0.0, -20.0])?;
//! let hung = cable.hang([100.0, 0.0, 0.0])?;
//! let [start, end] = hung.end_tensions();
//! assert!((start[2] + end[2]).abs() < 1e-9); // Level supports share the weight,
//! assert!((end[2] - start[2] - 2040.0).abs() < 1e-9); // which is 102 m × 20 N/m.
//! assert!((hung.sag().unwrap().depth - 8.743).abs() < 0.001);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
#![deny(missing_docs)]

pub mod bar;
pub mod catenary;
pub mod element;
pub mod equilibrium;
pub mod force_density;
pub mod line;
pub mod network;
pub mod relaxation;
mod vector;

use engine_core::{EResult, EngineError, Real};

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn finite(value: Real, name: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("{name} must be finite."),
        ))
    }
}

fn positive(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? > 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{name} must be greater than zero.")))
    }
}

fn not_negative(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? >= 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{name} must not be negative.")))
    }
}
