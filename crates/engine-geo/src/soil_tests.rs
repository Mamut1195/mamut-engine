//! From field and laboratory tests to the data of a calculation.
//!
//! # Units and signs
//!
//! Unprefixed SI: m, Pa, N/m³, m/s and rad. Contents, limits and saturation are fractions, not
//! percentages: a liquid limit of 45 % is 0.45. Stresses are positive in compression.
//!
//! # Pieces
//!
//! - [`phases`]: water, voids, saturation and weights of a sample.
//! - [`classification`]: groups of the unified system and of AASHTO.
//! - [`spt`] and [`cpt`]: corrections of the penetration tests. [`crate::liquefaction`] and
//!   [`crate::pile`] take theirs from here, so each formula is written once.
//! - [`correlations`]: one function for each published correlation, with the name of its authors.
//!   It gives an [`Estimate`], which says where the correlation has data and whether this value
//!   is inside.
//! - [`laboratory`]: lines fitted to an oedometer, a direct shear or a triaxial test.
//!
//! A correlation never fills a missing datum by itself: the caller asks for it by its name. All
//! of them scatter widely, and a local calibration or a test is better.
//!
//! Formulas, sources and limits are in `provenance/ENG-GEO-025.md`.
//!
//! ```
//! use engine_geo::soil_tests::{correlations, spt};
//! // 14 blows with 72 % of the energy, 8 m of rods, under 81 kPa.
//! let n60 = 14.0 * (0.72 / 0.6) * spt::rod_factor(8.0)?;
//! let corrected = n60 * spt::liao_whitman(81e3);
//! let friction = correlations::hatanaka_uchida(corrected)?;
//! assert!((friction.value.to_degrees() - 36.5).abs() < 0.1);
//! assert_eq!(friction.in_range, Some(true));
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use engine_core::{EResult, EngineError, Real};

pub mod classification;
pub mod correlations;
pub mod cpt;
pub mod laboratory;
pub mod phases;
pub mod spt;

/// Reference stress of the penetration tests, Pa: one atmosphere, rounded as its authors do.
pub const REFERENCE: Real = 100e3;

/// Property that a correlation estimates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantity {
    /// Peak friction angle in effective stresses, rad.
    FrictionAngle,
    /// Undrained shear strength, Pa.
    UndrainedStrength,
    /// Relative density, fraction.
    RelativeDensity,
    /// Shear wave velocity, m/s.
    ShearWaveVelocity,
    /// Shear modulus at small strain, Pa.
    ShearModulus,
    /// Drained Young's modulus, Pa.
    YoungModulus,
    /// Constrained modulus, `1/mv`, Pa.
    ConstrainedModulus,
    /// Preconsolidation stress, Pa.
    Preconsolidation,
    /// Compression index `Cc`.
    CompressionIndex,
    /// Swelling or recompression index.
    RecompressionIndex,
    /// Total unit weight, N/m³.
    UnitWeight,
    /// Blows per 0.3 m at 60 % of the energy.
    Blows,
}

/// Value from a correlation, with what its source says about where it holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// What it is; it gives the unit.
    pub quantity: Quantity,
    /// The value, SI.
    pub value: Real,
    /// Authors, year, and the soils and values with data.
    pub range: &'static str,
    /// Whether the data are inside that range; `None` if the source read gives no limit.
    pub in_range: Option<bool>,
}

fn invalid(message: impl std::fmt::Display) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Soil test: {message}"))
}

fn finite(value: Real, name: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Soil test: {name} is not finite; give a finite value or check for overflow."),
        ))
    }
}

fn positive(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? > 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{name} must be positive, not {value}.")))
    }
}

fn not_negative(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? >= 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{name} must not be negative, as {value}.")))
    }
}

fn fraction(value: Real, name: &str) -> EResult<Real> {
    if (0.0..=1.0).contains(&finite(value, name)?) {
        Ok(value)
    } else {
        Err(invalid(format!(
            "{name} is a fraction from 0 to 1, not {value}; divide a percentage by 100."
        )))
    }
}
