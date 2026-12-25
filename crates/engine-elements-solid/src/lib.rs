//! Solid finite elements for dams, massive concrete, and soil: plane stress, plane strain,
//! axisymmetric, and three-dimensional. Linear or nonlinear laws, small displacements.
//!
//! - [`SolidElement`] is one element, usable alone: stiffness, internal force with history,
//!   mass, and loads. [`Cell`] lists the shapes and says when each one is right.
//! - [`SolidLaw`] is the contract of the materials; [`Elastic`] is linear, isotropic or
//!   orthotropic; [`MohrCoulomb`] and [`DruckerPrager`] yield by friction and cohesion.
//! - [`Mesh::from_blocks`] divides rectangles and other straight [`Block`]s into elements.
//! - [`Mesh`] and [`SolidProblem`] assemble a body, find its equilibrium in stages, its
//!   vibration modes, and smooth stresses with an estimate of their error.
//! - [`SolidProblem::strength_reduction`] gives the safety factor of a slope or any body held
//!   by the strength of its material.
//! - [`seepage`] and [`heat`] solve the head of the water and the temperature on the same
//!   meshes; their pore pressure and temperature change load the solid.
//!
//! SI units. Tension is positive in stresses; pressures, of pores and on faces, are positive
//! in compression. Components go `[xx, yy, zz, xy, yz, zx]` with engineering shear strains,
//! also in two dimensions, where `zz` is the direction out of the plane (the hoop in a body
//! of revolution). Y is vertical in two dimensions and Z in three.
//!
//! These elements are not in the frame model of the engine yet: `provenance/ENG-ELM-014.md`
//! says what its contracts lack.
//!
//! ```
//! use engine_elements_solid::*;
//! use std::sync::Arc;
//! // A block 2 m wide and 1 m high under 1 MPa on top, free to widen.
//! let mesh = Mesh::new(
//!     Domain::PlaneStress { thickness: 0.5 },
//!     vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
//!     vec![MeshCell { cell: Cell::Quad4, nodes: vec![0, 1, 2, 3], material: 0 }],
//! )?;
//! let concrete = SolidMaterial::new(Arc::new(Elastic::isotropic(20e9, 0.2)?), 2400.0, 1e-5)?;
//! let fixed = |node, axis| Support { node, axis, displacement: 0.0 };
//! let problem = SolidProblem::new(mesh, &[concrete], &[fixed(0, 0), fixed(0, 1), fixed(1, 1)])?;
//! let loads = SolidLoads {
//!     faces: vec![(0, 2, FaceLoad::Pressure(vec![1e6]))],
//!     ..Default::default()
//! };
//! let done = problem.advance(&problem.initial_state(), &loads, &Default::default())?;
//! assert!((done.state.displacements[5] + 1e6 / 20e9).abs() < 1e-15);
//! assert!((done.state.points[0][0].stress[1] + 1e6).abs() < 1e-3);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod blocks;
mod cell;
mod dense;
mod drucker_prager;
mod elastic;
mod element;
mod enhanced;
mod geometry;
mod krylov;
mod law;
mod load;
mod mesh;
mod mohr_coulomb;
mod plastic;
mod principal;
mod problem;
mod quadrature;
mod recovery;
mod scalar;
mod strength_reduction;
mod system;
mod voigt;

pub use blocks::Block;
pub use cell::Cell;
pub use drucker_prager::{Cone, DruckerPrager};
pub use elastic::{Elastic, Orthotropic};
pub use element::{Fields, PointState, Response, SolidElement};
pub use engine_contracts::MassKind;
pub use geometry::Domain;
pub use law::{LawResponse, SolidLaw, SolidMaterial};
pub use load::FaceLoad;
pub use mesh::{Mesh, MeshCell};
pub use mohr_coulomb::MohrCoulomb;
pub use plastic::Strength;
pub use principal::principal_stresses;
pub use problem::{
    Advance, NewtonSettings, SolidLoads, SolidModes, SolidProblem, SolidState, Support,
};
pub use recovery::SmoothStress;
pub use scalar::{heat, seepage, Conductivity, FlowPoint};
pub use strength_reduction::{ReductionSettings, StrengthReduction, Trial};
pub use voigt::{Tangent, Voigt};

use engine_core::{EResult, EngineError, Real};

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}
fn finite(values: &[Real], name: &str) -> EResult<()> {
    if values.iter().all(|v| v.is_finite()) {
        return Ok(());
    }
    Err(EngineError::new(
        "ENG-E-0008",
        format!("{name}: a value is not finite; check the input and its units."),
    ))
}
fn size(actual: usize, expected: usize, name: &str) -> EResult<()> {
    if actual == expected {
        return Ok(());
    }
    Err(invalid(format!(
        "{name}: {actual} values given and {expected} needed."
    )))
}
