//! Settlement of shallow footings on an elastic half space and on consolidating layers.
//!
//! Units are unprefixed SI: m, N, Pa, and 1/Pa for the coefficient of volume compressibility.
//! A [`StressProfile`](crate::StressProfile) gives kPa; [`Ground`] converts its effective
//! stress to Pa in one place.
//!
//! Axes: `x` and `y` lie on the loaded plane, `z` is depth below it, positive downward.
//! Footings are rectangles with sides along `x` and `y` and a uniform pressure on that plane.
//! A pressure, a stress increase, a strain, and a settlement are positive in compression,
//! that is, downward. Several footings add up, so neighbours load each other.
//!
//! - Stress: Boussinesq's point load integrated over a rectangle, in a form without the
//!   branch jump of the usual corner formula; see [`Footing::stress_at`].
//! - Immediate settlement: Boussinesq's displacement integrated over a rectangle, at the
//!   surface or at any depth. Layers on a rigid base add the strain of the half space,
//!   each with its own modulus; see [`Ground`]. Rigid footings: [`rigid_disc`] is exact,
//!   [`Footing::rigid_settlement`] an estimate.
//! - Primary consolidation, final value only: [`Compressibility`] for the strain, [`Ground`]
//!   for the sum over sublayers. The time history belongs to
//!   [`consolidation`](crate::consolidation), which takes [`LayerSettlement::volume_compressibility`].
//! - [`Ground::flexibility`] tells how the settlements react to the forces, to iterate with the
//!   structure above.
//! - [`Settlement::differential`] gives differential settlement and angular distortion.
//!   No limits: those belong to each code.
//!
//! ```
//! use engine_geo::settlement::{Elastic, Footing};
//! let soil = Elastic { modulus: 20e6, poisson: 0.3 };
//! let footing = Footing { x: 0.0, y: 0.0, width_x: 2.0, width_y: 2.0, pressure: 150e3 };
//! // Centre of a flexible square: 4 asinh(1) / π · q B (1 − ν²) / E.
//! let centre = footing.displacement_at(0.0, 0.0, 0.0, soil)?;
//! let expected = 4.0 * 0.881_373_587_019_543 / std::f64::consts::PI * 150e3 * 2.0 * 0.91 / 20e6;
//! assert!((centre - expected).abs() < 1e-12);
//! // Under the centre at depth B/2 the stress is 70.1 % of the pressure.
//! assert!((footing.stress_at(0.0, 0.0, 1.0)? / 150e3 - 0.700_88).abs() < 1e-5);
//! # Ok::<(), engine_core::EngineError>(())
//! ```

mod ground;
mod influence;
mod load;
mod soil;

pub use ground::{Differential, Ground, LayerSettlement, Settlement, SoilLayer};
pub use load::{rigid_disc, stress_at, Elastic, Footing, PointLoad};
pub use soil::{Compressibility, Preconsolidation};

use engine_core::{EResult, EngineError, Real};

fn finite(value: Real, what: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Settlement: {what} = {value} is not finite; give a finite value or check for overflow."),
        ))
    }
}

fn invalid(message: String) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Settlement: {message}"))
}

fn positive(value: Real, what: &str) -> EResult<Real> {
    finite(value, what)?;
    if value > 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{what} = {value} must be positive.")))
    }
}

fn non_negative(value: Real, what: &str) -> EResult<Real> {
    finite(value, what)?;
    if value >= 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{what} = {value} must not be negative.")))
    }
}
