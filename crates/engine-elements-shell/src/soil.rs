//! Elastic ground under slabs, as elements that share the nodes of the shells.
//!
//! - [`SoilBed`]: under a whole [`Shell`](crate::Shell) or [`Triangle`](crate::Triangle), one
//!   modulus or one per node (Winkler), with friction, with the shear stiffness of the ground
//!   (Pasternak, Vlasov), or without tension.
//! - [`SoilEdge`] and [`SoilCorner`]: with shear stiffness, the ground beyond the border of the
//!   slab also resists. [`border`] finds the sides and corners of a mesh that need them.
//! - [`Founded`]: a slab and its ground as one element.
//!
//! Moduli are pressures per displacement, N/m³. The shear stiffness `G` of the second
//! parameter is in N/m: the ground presses with `k w − G ∇²w`. Pressures are positive in
//! compression.
//!
//! Derivations in `provenance/ENG-ELM-015.md`.
mod bed;
mod border;
mod contact;
mod founded;
mod outside;

pub use bed::{Contact, Face, PressureRow, Soil, SoilBed, SoilReaction, Spread};
pub use border::{border, Border, BorderSide, Corner};
pub use founded::Founded;
pub use outside::{SoilCorner, SoilEdge};

use crate::invalid;
use engine_core::{EngineError, Real};
use engine_linalg::DMat;

const DOFS: [engine_core::Dof; 6] = [
    engine_core::Dof::Ux,
    engine_core::Dof::Uy,
    engine_core::Dof::Uz,
    engine_core::Dof::Rx,
    engine_core::Dof::Ry,
    engine_core::Dof::Rz,
];

/// Adds `factor · row rowᵀ` to the lower triangle of a square matrix stored by rows.
fn add_square(k: &mut [Real], row: &[Real], factor: Real) {
    for (i, target) in k.chunks_exact_mut(row.len()).enumerate() {
        let left = factor * row[i];
        if left != 0.0 {
            for (sum, right) in target.iter_mut().zip(row).take(i + 1) {
                *sum += left * right;
            }
        }
    }
}

/// Copies the lower triangle on the upper one.
fn mirrored(mut k: Vec<Real>, size: usize) -> engine_core::EResult<DMat> {
    for i in 0..size {
        for j in 0..i {
            k[size * j + i] = k[size * i + j];
        }
    }
    crate::finite(&k)?;
    DMat::new(size, size, k)
}

fn no_loads() -> EngineError {
    EngineError::new(
        "ENG-E-0013",
        "Soil: the ground takes no loads; apply them to the slab.",
    )
}

fn no_stations() -> EngineError {
    EngineError::new(
        "ENG-E-0013",
        "Soil: it has no stations; ask for the reaction of the bed.",
    )
}

/// Checks that values are not negative.
fn not_negative(values: &[Real], what: &str) -> engine_core::EResult<()> {
    crate::finite(values)?;
    if values.iter().any(|v| *v < 0.0) {
        return Err(invalid(&format!("Soil: {what} must not be negative.")));
    }
    Ok(())
}
