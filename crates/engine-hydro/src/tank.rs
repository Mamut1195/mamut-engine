//! Tanks and pools: cylindrical and rectangular walls, flotation, and the liquid in an
//! earthquake.
//!
//! - [`Wall`] is a cylindrical wall that works as rings and as vertical strips at once:
//!   [`Wall::solve_uniform`] is the exact solution for a constant thickness and
//!   [`Wall::solve_varying`] a numerical one for any other. Its pressures are
//!   [`Distribution`](engine_geo::earth_pressure::Distribution)s, as those of
//!   [`engine_geo::earth_pressure`], so soil and ground water outside serve too.
//! - [`Cells`] gives what loads each wall and floor of a rectangular tank, cell by cell.
//! - [`flotation`] compares the weight with the water below.
//! - [`Basin`] is the liquid of a tank fixed to the ground: [`housner`] and [`Potential`] give
//!   its impulsive and convective masses, heights and pressures, [`Liquid`] what they do together
//!   under given accelerations, and [`TwoMass`] the modes of an elevated tank.
//!
//! ```
//! use engine_hydro::tank::*;
//! // 5 m of water in a tank of 10 m of radius, fixed at its base.
//! let wall = Wall {
//!     radius: 10.0, height: 5.0, young: 30e9, poisson: 0.2, expansion: 1e-5,
//!     top: Edge::Free, base: Edge::Fixed,
//! };
//! let water = hydrostatic(0.0, 5.0, 9.81e3)?;
//! let forces = wall.solve_uniform(0.25, Some(&water), Temperature::default())?;
//! let foot = forces.at(5.0)?;
//! assert_eq!(foot.displacement, 0.0);
//! assert!(foot.moment < 0.0); // tension on the wet face
//! assert!(forces.at(2.5)?.hoop > 0.0);
//!
//! let liquid = Basin {
//!     plan: BasinPlan::Circular { radius: 10.0 }, depth: 5.0, density: 1000.0, gravity: 9.81,
//! };
//! let lumped = housner(&liquid)?;
//! let exact = Potential::new(&liquid)?;
//! assert!((lumped.convective.period / exact.mode(1)?.lumped.period - 1.0).abs() < 0.002);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
mod basin;
mod bessel;
mod cells;
mod elevated;
mod flotation;
mod housner;
mod peaks;
mod potential;
mod response;
mod varying;
mod wall;

pub use basin::{Basin, BasinPlan, Convective, Impulsive};
pub use cells::{Cells, Filling, Neighbor, PanelLoad, Side};
pub use elevated::{ElevatedMode, TwoMass};
pub use flotation::{flotation, Flotation};
pub use housner::{housner, housner_wave_height, Housner};
pub use peaks::{pressure_at, Peak, WallPeaks};
pub use potential::{Potential, SloshingMode};
pub use response::{Liquid, LiquidForces, LiquidPressure, Motion, Rule};
pub use varying::VaryingWall;
pub use wall::{hydrostatic, Edge, Temperature, UniformWall, Wall, WallForces};
