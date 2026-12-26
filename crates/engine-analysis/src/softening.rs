//! Which stiffness corrects a step of a structure that softens, as concrete that cracks.
//!
//! Where a material softens its tangent is negative, and a correction with it leads anywhere.
//! The steady stiffness of [`Element::steady_tangent`] always leads to less energy, but only nears
//! the answer by a constant factor. So the tangent goes first, the steady stiffness follows when
//! it does not help, and the tangent comes back near the answer.
//!
//! Several patterns of cracks may balance the same displacements. Where the tangent went before
//! it failed would choose one of them at random. So a step with imposed displacements or
//! inertia then starts again from the accepted state with the steady stiffness: that way down
//! leads to the same cracks however short the step is. Derivation in
//! `provenance/ENG-ANL-010.md`.
//!
//! [`Element::steady_tangent`]: engine_contracts::Element::steady_tangent

use crate::newton::NewtonSystem;
use engine_core::Real;
use engine_linalg::LinAlgBackend;

/// Times the iterations of a step that cracks which open one after another may take: there is no
/// equilibrium before the last one, so a shorter step does not help.
pub(crate) const PATIENCE: u32 = 8;
/// Unbalanced force over the greatest one below which a step that starts with the steady
/// stiffness tries the tangent.
const NEAR: Real = 1e-3;
/// The same, over what the tangent left when it failed.
const CLOSER: Real = 0.1;
/// Part of the unbalanced force that a correction with the tangent may leave.
const ENOUGH: Real = 0.5;

/// Choice along the iterations of one step.
pub(crate) struct Softening {
    steady: bool,
    near: Real,
    left: Real,
}

impl Softening {
    /// `None` for a system without elements that soften. `steady` tells how the step starts.
    pub fn of<B: LinAlgBackend>(system: &NewtonSystem<B>, steady: bool) -> Option<Self> {
        system.softens().then_some(Self {
            steady,
            near: if steady { NEAR } else { Real::INFINITY },
            left: Real::INFINITY,
        })
    }

    /// Whether the next correction takes the steady stiffness.
    pub fn steady(&self) -> bool {
        self.steady
    }

    /// Learns from the unbalanced force that a correction left, over the greatest force. Returns
    /// whether the tangent has just failed.
    pub fn learn(&mut self, left: Real) -> bool {
        let failed = !self.steady && left > ENOUGH * self.left;
        if self.steady && left <= self.near {
            self.steady = false;
        } else if failed {
            self.steady = true;
            // Always closer than the last time, or both would go round the same states.
            self.near = CLOSER * left.min(self.near);
        }
        self.left = left;
        failed
    }
}
