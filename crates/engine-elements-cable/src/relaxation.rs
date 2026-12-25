//! Dynamic relaxation with kinetic damping.
//!
//! The net moves without damping from any shape, with fictitious masses that make the step
//! stable. Each time its kinetic energy passes a peak, near a minimum of the potential energy,
//! it stops there and starts again. It needs no stiffness matrix and does not fail with slack
//! parts, but it takes many more steps than Newton: it is for a start far from equilibrium, or
//! for finding a shape with parts of constant force. It only finds stable states.
use crate::network::Network;
use crate::vector::{dot, greatest};
use crate::{finite, invalid, positive};
use engine_core::{EResult, EngineError, Real};

/// When the relaxation ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Relaxation {
    /// Greatest residual over the greatest force of a member or a load.
    pub tolerance: Real,
    /// Steps before it fails.
    pub max_steps: u32,
}

impl Default for Relaxation {
    fn default() -> Self {
        Self {
            tolerance: 1e-8,
            max_steps: 200_000,
        }
    }
}

/// Shape in equilibrium.
#[derive(Clone, Debug, PartialEq)]
pub struct Relaxed {
    /// Free displacements, in the order of the net, m.
    pub displacements: Vec<Real>,
    /// Greatest residual over the greatest force.
    pub residual: Real,
    /// Steps taken.
    pub steps: u32,
    /// Times that the motion was stopped at a peak of kinetic energy.
    pub peaks: u32,
}

impl Relaxation {
    /// Relaxes a net from the shape `from` with its loads at `load_factor`.
    ///
    /// `ENG-E-0007` if it does not settle in the steps allowed.
    pub fn run(&self, network: &Network, from: &[Real], load_factor: Real) -> EResult<Relaxed> {
        positive(self.tolerance, "Tolerance of the relaxation")?;
        finite(load_factor, "Load factor")?;
        let mut u = from.to_vec();
        let mut mass = masses(network, &u, load_factor)?;
        let mut speed = vec![0.0; u.len()];
        let mut energy = 0.0;
        let mut peaks = 0;
        // The first step from rest advances half an acceleration.
        let mut resting = true;
        for steps in 0..=self.max_steps {
            let at = network.balance(&u, load_factor)?;
            let size = if at.scale > 0.0 { at.scale } else { 1.0 };
            let residual = greatest(&at.residual) / size;
            if residual <= self.tolerance {
                return Ok(Relaxed {
                    displacements: u,
                    residual,
                    steps,
                    peaks,
                });
            }
            let part = if resting { 0.5 } else { 1.0 };
            for ((v, r), m) in speed.iter_mut().zip(&at.residual).zip(&mass) {
                *v += part * r / m;
            }
            resting = false;
            let weighted: Vec<Real> = speed.iter().zip(&mass).map(|(v, m)| v * m).collect();
            let now = dot(&speed, &weighted);
            if now < energy {
                // The peak was about half a step before the last position.
                for (((u, v), r), m) in u.iter_mut().zip(&mut speed).zip(&at.residual).zip(&mass) {
                    let before = *v - r / m;
                    *u -= 0.5 * before;
                    *v = 0.0;
                }
                mass = masses(network, &u, load_factor)?;
                energy = 0.0;
                resting = true;
                peaks += 1;
            } else {
                energy = now;
                for (u, v) in u.iter_mut().zip(&speed) {
                    *u += v;
                }
            }
        }
        Err(EngineError::new(
            "ENG-E-0007",
            format!(
                "Dynamic relaxation: it did not settle in {} steps; allow more, or check that the \
                 loads can be held.",
                self.max_steps
            ),
        ))
    }
}

/// Masses for a unit time step. The highest frequency satisfies `ω² ≤ 2 Σk/m`, and the step is
/// stable with `ω < 2`; `m = Σk` leaves a margin for the stiffness that appears on the way.
fn masses(network: &Network, u: &[Real], load_factor: Real) -> EResult<Vec<Real>> {
    let bounds = network.stiffness_bounds(u, load_factor)?;
    if bounds.iter().any(|k| *k <= 0.0) {
        return Err(invalid(
            "Dynamic relaxation: a free node only has members without force or stiffness.",
        ));
    }
    Ok(bounds)
}
