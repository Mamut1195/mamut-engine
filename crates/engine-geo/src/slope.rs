//! Stability of slopes in two dimensions by limit equilibrium, per metre of slope.
//!
//! # Units and signs
//!
//! Unprefixed SI: m, Pa, N/m (force per metre), N/m³ and rad. Points are `[x, y]` with y upward.
//! The mass slides toward the lower end of its slip surface, to either side; nothing depends on
//! which side the slope faces. Nothing is factored: factor the strengths or the loads first.
//!
//! # Pieces
//!
//! - [`Ground`] is made of closed polygons, one or more for each [`Soil`], without holes or
//!   overlaps. [`Slope`] adds water, surcharges, anchors, a tension crack and an earthquake.
//! - [`SlipSurface`] is an arc or a polyline. [`Slope::body`] cuts the mass above it into slices,
//!   with exact weights and centroids: the ends of a slice lie where a layer, the water or a load
//!   changes, so the number of slices only affects the sums along the base.
//! - Each method is one function of [`Body`], and its documentation says when it is unsafe:
//!   [`Body::fellenius`], [`Body::bishop`], [`Body::janbu`], [`Body::spencer`] and
//!   [`Body::morgenstern_price`].
//! - [`Slope::critical_circle`] searches circles and [`Slope::refine`] improves a polyline.
//! - [`Slope::stages`] is the rapid drawdown of Duncan, Wright and Wong, for a slope with what it
//!   [`Consolidated`] under. [`Slope::solve`], the searches and the critical acceleration use it.
//! - [`InfiniteSlope`] is closed. [`Slope::critical_acceleration`] and [`newmark_displacement`]
//!   turn an earthquake into a displacement.
//!
//! Every solution carries its [`Warning`]s: a factor of safety from forces that the ground cannot
//! have is not a result. Formulas, sources and limits are in `provenance/ENG-GEO-018.md`.
//!
//! ```
//! use engine_geo::slope::*;
//! // Cut 10 m high at 1:2 in clay with c = 3 kPa and φ = 19.6°: problem 1(a) of the ACADS survey.
//! let soil = Soil::new(20e3, Strength::MohrCoulomb {
//!     cohesion: 3e3,
//!     friction_angle: 19.6_f64.to_radians(),
//! });
//! let outline = vec![[20.0, 20.0], [70.0, 20.0], [70.0, 35.0], [50.0, 35.0], [30.0, 25.0], [20.0, 25.0]];
//! let slope = Slope::new(Ground::new(vec![Region { outline, soil }])?);
//! let search = CircleSearch { toe: [22.0, 40.0], crest: [45.0, 65.0], ..CircleSearch::default() };
//! let critical = slope.critical_circle(&search, &Method::Bishop)?;
//! assert!((critical.factor - 1.0).abs() < 0.02); // the referee of the survey gives 1.00
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use engine_core::{EResult, EngineError, Real};

mod body;
mod complete;
mod drawdown;
mod ground;
mod infinite;
mod loads;
mod newmark;
mod refine;
mod root;
mod search;
mod simplified;
mod solution;
mod surface;

pub use body::Body;
pub use complete::SideForce;
pub use drawdown::{Consolidated, Stages, Undrained};
pub use ground::{DepthFrom, Ground, PorePressure, Region, Soil, Strength};
pub use infinite::{seepage_pressure, InfiniteSlope};
pub use loads::{
    rankine_crack_depth, Action, Anchor, Bond, Crack, Limit, Pull, Surcharge, Water, WaterPressure,
};
pub use newmark::{newmark_displacement, Displacement};
pub use refine::{Refined, Refinement};
pub use search::{CircleSearch, CriticalCircle};
pub use solution::{BaseForce, SideForces, Solution, Warning};
pub use surface::SlipSurface;

use crate::earth_pressure::Seismic;

/// Point of the section, `[x, y]` in m, y upward.
pub type Point = [Real; 2];

/// Ground with everything that acts on it. The fields other than the ground are optional.
#[derive(Clone, Debug, PartialEq)]
pub struct Slope {
    /// Soils and their geometry.
    pub ground: Ground,
    /// Groundwater and any water standing on the ground.
    pub water: Option<Water>,
    /// Vertical loads on the surface.
    pub surcharges: Vec<Surcharge>,
    /// Anchors and nails.
    pub anchors: Vec<Anchor>,
    /// Vertical crack where the slip surface ends uphill.
    pub crack: Option<Crack>,
    /// Pseudostatic coefficients. They multiply the weight of the soil, water in it included, and
    /// neither the surcharges nor the water standing on the ground. `kh` pushes the mass downhill.
    pub seismic: Option<Seismic>,
    /// What the ground consolidated under, if part of it had no time to drain since. Then
    /// [`Slope::solve`] goes by the three stages of [`Slope::stages`].
    pub consolidated: Option<Consolidated>,
}

impl Slope {
    /// Only the ground: no water, loads, crack or earthquake.
    pub const fn new(ground: Ground) -> Self {
        Self {
            ground,
            water: None,
            surcharges: Vec::new(),
            anchors: Vec::new(),
            crack: None,
            seismic: None,
            consolidated: None,
        }
    }

    /// Horizontal seismic coefficient that brings the factor of safety of a slip surface to 1,
    /// with the vertical coefficient of [`Slope::seismic`]. Times gravity, it is the critical
    /// acceleration of [`newmark_displacement`].
    ///
    /// The strengths are those of the slope: reduce them first if the earthquake weakens the soil.
    ///
    /// # Errors
    /// Those of [`Slope::body`] and of the method, and `ENG-E-0010` if the slip surface fails
    /// without earthquake or does not fail with a coefficient of 10.
    pub fn critical_acceleration(
        &self,
        surface: &SlipSurface,
        slices: usize,
        method: &Method,
    ) -> EResult<Real> {
        let mut slope = self.clone();
        let vertical = self.seismic.map_or(0.0, |s| s.vertical);
        let mut factor = |horizontal: Real| {
            slope.seismic = Some(Seismic {
                horizontal,
                vertical,
            });
            Ok(slope.solve(surface, slices, method)?.factor)
        };
        if factor(0.0)? <= 1.0 {
            return Err(invalid(
                "the slip surface already fails without earthquake; there is no critical \
                 acceleration.",
            ));
        }
        // With no solution under a strong push, the mass is taken to slide: the bracket shrinks
        // toward the coefficients that have one, and the last check rejects a false crossing.
        let mut slack = |k: Real| Some(factor(k).map_or(1.0, |f| 1.0 - f));
        root::first(&mut slack, 0.05, 10.0)
            .filter(|k| slack(*k).is_some_and(|s| s.abs() < 1e-6))
            .ok_or_else(|| {
                invalid(
                    "the factor of safety does not reach 1 with a horizontal coefficient below \
                     10; there is no critical acceleration to give.",
                )
            })
    }
}

/// Method for a search. Each one is also a function of [`Body`], where its limits are explained.
#[derive(Clone, Debug, PartialEq)]
pub enum Method {
    /// [`Body::fellenius`].
    Fellenius,
    /// [`Body::bishop`].
    Bishop,
    /// [`Body::janbu`], without its correction.
    Janbu,
    /// [`Body::spencer`].
    Spencer,
    /// [`Body::morgenstern_price`] with this distribution of side forces.
    MorgensternPrice(SideForce),
}

pub(crate) fn invalid(message: impl std::fmt::Display) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Slope: {message}"))
}

fn finite(value: Real, name: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Slope: {name} must be finite."),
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

fn friction_angle(value: Real) -> EResult<Real> {
    if not_negative(value, "friction angle (rad)")? < std::f64::consts::FRAC_PI_2 {
        Ok(value)
    } else {
        Err(invalid(
            "the friction angle must be in [0, π/2); give it in radians.",
        ))
    }
}
