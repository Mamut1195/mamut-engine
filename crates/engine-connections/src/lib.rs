#![forbid(unsafe_code)]
//! Mechanics of steel connections and base plates, shared by every code of practice.
//!
//! Each module takes forces that act at the same time and gives the force that reaches each
//! piece, a strength, or a stiffness. The crate does not depend on the analysis, and it names
//! no code: stresses, load-deformation curves, and reductions come from the caller, already
//! factored.
//!
//! | Module | Gives |
//! | --- | --- |
//! | [`model`] | Shared geometry: [`Plate`], [`Bolt`], [`Weld`], [`Axes`], [`Action`] |
//! | [`group`] | Bolts and welds: elastic forces and stiffness, and instantaneous center |
//! | [`contact`] | Rigid plate that presses on one side and is held by bolts or anchors |
//! | [`base_plate`] | Bending of a plate under that pressure and those anchors |
//! | [`anchorage`] | Shear of a base plate, and limits of its anchors, lugs, and concrete |
//! | [`tee`] | Prying of a T-stub: plastic mechanisms and elastic stiffness |
//! | [`yield_line`] | Mechanisms of end plates, tube faces, and bolts near an edge |
//! | [`block_shear`], [`bearing`], [`whitmore`] | Plate limits that depend on its holes |
//! | [`shares`] | Forces in flanges and web, and the piece that governs |
//! | [`shear`], [`splice`], [`bracing`], [`panel`] | Forces in whole connections |
//! | [`web`], [`tube_joint`] | Concentrated force on a web, and joints of rectangular tubes |
//! | [`round_tube`], [`overlap`] | Joints of round tubes, and branches that overlap |
//! | [`buckling`], [`net`] | Plates that buckle, and sections with holes |
//! | [`balance`] | What the forces at a node leave without balance |
//! | [`layout`] | Distances among bolts, welds, and edges |
//! | [`plastic_hinge`] | Beam that yields away from its column |
//! | [`components`] | Springs in series and parallel, and moment against rotation |
//!
//! # Units, axes, and signs
//!
//! N, m, Pa, and rad. The plane of the connection has axes x and y; z comes out of it. Moments
//! follow the right-hand rule. A positive `z` force separates the connected parts, so tension
//! is positive.
//!
//! ```
//! use engine_connections::group::{Elastic, Stiffness};
//! use engine_connections::{Action, Bolt};
//! // Four bolts, 80 kN down at 0.2 m from their center.
//! let bolts = Bolt::grid([2, 2], [0.1, 0.1], 0.02, 0.022)?;
//! let group = Elastic::new().with_bolts(&bolts, Stiffness { shear: 1e8, axial: 1e8 })?;
//! let state = group.solve(&Action::in_plane([0.0, -80e3], [0.2, 0.0]))?;
//! let total: f64 = state.bolts.iter().map(|f| f[1]).sum();
//! assert!((total + 80e3).abs() < 1e-6);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
#![deny(missing_docs)]

use engine_core::{EResult, EngineError, Real};

pub mod anchorage;
pub mod balance;
pub mod base_plate;
pub mod bearing;
pub mod block_shear;
pub mod bracing;
pub mod buckling;
pub mod components;
pub mod contact;
pub mod group;
pub mod layout;
pub mod model;
pub mod net;
pub mod overlap;
pub mod panel;
pub mod plastic_hinge;
pub mod round_tube;
pub mod shares;
pub mod shear;
pub mod splice;
pub mod tee;
pub mod tube_joint;
pub mod web;
pub mod whitmore;
pub mod yield_line;

mod polygon;
mod search;

pub use model::{Action, Axes, Bolt, Motion, Plate, Point, Slot, Weld};

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message.into())
}

fn unsolved(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0007", message.into())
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
    if finite(value, name)? < 0.0 {
        Err(invalid(format!("{name} cannot be negative.")))
    } else {
        Ok(value)
    }
}

/// Unit vector along `direction`.
fn unit(direction: Point, name: &str) -> EResult<Point> {
    finite(direction[0], name)?;
    finite(direction[1], name)?;
    let length = engine_core::math::hypot(direction[0], direction[1]);
    if length == 0.0 {
        return Err(invalid(format!("{name} cannot be zero.")));
    }
    Ok(direction.map(|v| v / length))
}
