//! Fields with one value per node: hydraulic head and temperature.
//!
//! Both follow `div(k · grad v) + source = capacity · dv/dt` on the same meshes and shapes as
//! the solid. [`seepage`] is steady flow of water, confined or with a free surface;
//! [`heat`] is temperature, steady or in time, with the heat of hydration. Their nodal
//! results load a [`crate::SolidProblem`] on the same mesh.
pub mod heat;
pub mod seepage;

mod element;
mod linear;

use crate::law::frame;
use crate::{finite, invalid, Domain};
use engine_core::{EResult, Real};

/// Conductivity tensor in global directions: hydraulic in m/s, thermal in W/(m·K).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conductivity {
    k: [[Real; 3]; 3],
}

impl Conductivity {
    /// The same in every direction; greater than zero.
    pub fn isotropic(k: Real) -> EResult<Self> {
        Self::principal([k; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
    }
    /// Different along three perpendicular directions: the first one along `axis`, the second
    /// in the plane of `axis` and `in_plane`. Layered ground conducts more along the layers.
    pub fn principal(k: [Real; 3], axis: [Real; 3], in_plane: [Real; 3]) -> EResult<Self> {
        finite(&k, "Conductivity")?;
        if k.iter().any(|&k| k <= 0.0) {
            return Err(invalid("Conductivity must be greater than zero."));
        }
        let axes = frame(axis, in_plane)?;
        Ok(Self {
            k: std::array::from_fn(|i| {
                std::array::from_fn(|j| (0..3).map(|a| k[a] * axes[a][i] * axes[a][j]).sum())
            }),
        })
    }
    /// Flow per area for a gradient, against it.
    fn flow(&self, gradient: [Real; 3]) -> [Real; 3] {
        std::array::from_fn(|i| -(0..3).map(|j| self.k[i][j] * gradient[j]).sum::<Real>())
    }
    fn check(&self, domain: Domain) -> EResult<()> {
        let size = self.k[0][0].max(self.k[1][1]);
        if domain.dim() == 2 && (0..2).any(|i| self.k[i][2].abs() > 1e-9 * size) {
            return Err(invalid(
                "In two dimensions one of the principal directions of the conductivity must be Z.",
            ));
        }
        Ok(())
    }
}

/// Gradient and flow at one integration point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlowPoint {
    /// Position, m.
    pub position: [Real; 3],
    /// Change of the field per meter in each global direction.
    pub gradient: [Real; 3],
    /// Flow per area: velocity of Darcy in m/s, or heat flux in W/m².
    pub flow: [Real; 3],
}
