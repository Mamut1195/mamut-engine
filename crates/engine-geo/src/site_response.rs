//! Response of horizontal layers of soil to an earthquake that comes up from the rock, by the
//! equivalent linear method.
//!
//! # Units and signs
//!
//! Unprefixed SI: m, s, kg/m³, m/s, Pa and Hz. Accelerations keep the unit of the record: use
//! m/s² for the strains and stresses to be right. Shear strains are engineering ones, `γ = du/dz`,
//! as a fraction, not a percentage. Damping is a fraction of the critical one.
//!
//! # Pieces
//!
//! - [`Column`] is made of [`ColumnLayer`]s over a [`Rock`]. Each layer takes from the caller a
//!   [`Curve`] of modulus and damping with the strain; [`Curve::linear`] does not change.
//! - [`Column::response`] looks for the modulus and damping that go with the strain of each
//!   layer, and gives a [`Response`]: strains, stresses, and the motion anywhere.
//! - The waves are solved exactly in frequency, by the recursion of Haskell and Thomson, so a
//!   thick layer is as exact as many thin ones. Divide it because its strain changes with
//!   depth, not because of the waves.
//!
//! # When it is not safe
//!
//! Each layer has one modulus and one damping during the whole earthquake. The method loses the
//! high frequencies, that shake little but are damped as if they shook much, and it knows
//! neither pore pressure nor permanent displacement. Do not trust it with strains near 1 % or
//! with soils that liquefy. The waves only go up and down: basins and slopes are outside.
//!
//! Formulas, sources and limits are in `provenance/ENG-GEO-018.md`.
//!
//! ```
//! use engine_core::math;
//! use engine_geo::site_response::*;
//! // 20 m of soil at 200 m/s: its first frequency is 200/(4·20) = 2.5 Hz.
//! let column = Column {
//!     layers: vec![ColumnLayer {
//!         thickness: 20.0,
//!         density: 1900.0,
//!         velocity: 200.0,
//!         curve: Curve::linear(0.05)?,
//!     }],
//!     rock: Rock::Elastic { density: 2400.0, velocity: 1200.0, damping: 0.01 },
//! };
//! let shake = |i: i32| math::sin(2.0 * std::f64::consts::PI * 2.5 * 0.01 * f64::from(i));
//! let record = Record { acceleration: (0..500).map(shake).collect(), step: 0.01 };
//! let response = column.response(&record, Input::Outcrop, &Iteration::default())?;
//! let peak = response.peak_acceleration(0)?;
//! assert!(peak > 4.0 && peak < 5.0); // the record has 1
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

mod complex;
mod fourier;
mod response;
mod waves;

pub use response::{Iteration, LayerResponse, Response};

/// Change of the shear modulus and the damping of a soil with its shear strain.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    points: Vec<CurvePoint>,
}

/// Point of a [`Curve`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvePoint {
    /// Amplitude of the shear strain, as a fraction.
    pub strain: Real,
    /// Secant shear modulus over the one at small strain, in (0, 1].
    pub modulus: Real,
    /// Damping, in `[0, 0.7]`.
    pub damping: Real,
}

impl Curve {
    /// Points by increasing strain, joined by straight lines in the logarithm of the strain.
    /// Outside them the curve is flat.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for no points, strains that
    /// do not increase from above zero, or a modulus or damping out of range.
    pub fn new(points: Vec<CurvePoint>) -> EResult<Self> {
        let mut last = 0.0;
        for p in &points {
            if positive(p.strain, "strain of a curve")? <= last {
                return Err(invalid("give the points of a curve by increasing strain."));
            }
            last = p.strain;
            if positive(p.modulus, "modulus ratio of a curve")? > 1.0 {
                return Err(invalid("the modulus ratio of a curve must not be above 1."));
            }
            check_damping(p.damping)?;
        }
        if points.is_empty() {
            return Err(invalid("a curve needs at least one point."));
        }
        Ok(Self { points })
    }

    /// Soil that keeps its modulus and this damping.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a damping out of `[0, 0.7]`.
    pub fn linear(damping: Real) -> EResult<Self> {
        Self::new(vec![CurvePoint {
            strain: 1.0,
            modulus: 1.0,
            damping,
        }])
    }

    /// Modulus ratio and damping for a strain.
    pub fn at(&self, strain: Real) -> (Real, Real) {
        let i = self.points.partition_point(|p| p.strain <= strain);
        let last = self.points.len() - 1;
        if i == 0 || i > last {
            let p = self.points[i.min(last)];
            return (p.modulus, p.damping);
        }
        let (a, b) = (self.points[i - 1], self.points[i]);
        let t = math::ln(strain / a.strain) / math::ln(b.strain / a.strain);
        (
            a.modulus + t * (b.modulus - a.modulus),
            a.damping + t * (b.damping - a.damping),
        )
    }
}

/// Horizontal layer of soil.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnLayer {
    /// Thickness, m.
    pub thickness: Real,
    /// Total density, kg/m³.
    pub density: Real,
    /// Shear wave velocity at small strain, m/s.
    pub velocity: Real,
    /// Its modulus and damping with the strain.
    pub curve: Curve,
}

/// What there is under the layers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rock {
    /// Rock without end, that takes away the waves that go down.
    Elastic {
        /// Density, kg/m³.
        density: Real,
        /// Shear wave velocity, m/s.
        velocity: Real,
        /// Damping, in `[0, 0.7]`.
        damping: Real,
    },
    /// Base that moves as the record whatever the soil does: no wave leaves the soil.
    Rigid,
}

/// Where the record of the rock was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// On rock at the surface, without soil on it, as most records and spectra. The motion under
    /// the soil is smaller.
    Outcrop,
    /// At the top of the rock under this same soil, as in a borehole. Over a [`Rock::Rigid`]
    /// both are the same.
    Within,
}

/// Accelerations at a constant step.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// Accelerations, m/s².
    pub acceleration: Vec<Real>,
    /// Time step, s.
    pub step: Real,
}

/// Layers of soil from the surface down, and the rock.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// Layers in order.
    pub layers: Vec<ColumnLayer>,
    /// Rock under them.
    pub rock: Rock,
}

impl Column {
    /// Checks the layers and the rock, as [`Self::response`] does.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for no layers or data out of
    /// range.
    pub fn check(&self) -> EResult<()> {
        if self.layers.is_empty() {
            return Err(invalid("give at least one layer of soil."));
        }
        for layer in &self.layers {
            positive(layer.thickness, "thickness (m)")?;
            positive(layer.density, "density (kg/m³)")?;
            positive(layer.velocity, "shear wave velocity (m/s)")?;
        }
        if let Rock::Elastic {
            density,
            velocity,
            damping,
        } = self.rock
        {
            positive(density, "density of the rock (kg/m³)")?;
            positive(velocity, "shear wave velocity of the rock (m/s)")?;
            check_damping(damping)?;
        }
        Ok(())
    }
}

fn check_damping(value: Real) -> EResult<()> {
    if (0.0..=0.7).contains(&finite(value, "damping")?) {
        Ok(())
    } else {
        Err(invalid(
            "the damping must be a fraction from 0 to 0.7, not a percentage.",
        ))
    }
}

fn invalid(message: impl std::fmt::Display) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Site response: {message}"))
}

fn finite(value: Real, name: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Site response: {name} must be finite."),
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
