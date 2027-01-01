//! Damping: by modes, proportional to mass and stiffness, and localized.

use super::invalid;
use crate::finite;
use engine_assembly::{Constraints, DofMap};
use engine_core::math;
use engine_core::{Dof, DofIndex, EResult, NodeId, Real};
use engine_linalg::DMat;
use std::f64::consts::TAU;

/// Damping proportional to mass and stiffness, `C = mass · M + stiffness · K`.
///
/// A mode of angular frequency ω has the ratio `mass/(2ω) + stiffness · ω/2`: exact at two
/// frequencies, less between them, and more outside. Far above them the ratio passes one and
/// the modes no longer vibrate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rayleigh {
    /// Factor of the mass, 1/s.
    pub mass: Real,
    /// Factor of the stiffness, s.
    pub stiffness: Real,
}

impl Rayleigh {
    /// The one with these ratios at two frequencies, in Hz.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for equal or nonpositive frequencies, negative ratios, or ratios so
    /// different that a factor would be negative and other modes would gain energy.
    pub fn through(frequencies: [Real; 2], ratios: [Real; 2]) -> EResult<Self> {
        finite(&frequencies)?;
        finite(&ratios)?;
        let [a, b] = frequencies.map(|f| f * TAU);
        if a <= 0.0 || b <= 0.0 || a == b || ratios.iter().any(|z| *z < 0.0) {
            return Err(invalid(
                "Rayleigh damping needs two different positive frequencies and ratios that are not negative.",
            ));
        }
        let stiffness = 2.0 * (ratios[1] * b - ratios[0] * a) / (b * b - a * a);
        let mass = 2.0 * a * b * (ratios[0] * b - ratios[1] * a) / (b * b - a * a);
        let result = Self { mass, stiffness };
        result.validate().map_err(|_| {
            invalid("these ratios need a negative Rayleigh factor; bring them or the frequencies closer.")
        })?;
        Ok(result)
    }

    /// Damping ratio at an angular frequency, rad/s.
    pub fn ratio(&self, omega: Real) -> Real {
        self.mass / (2.0 * omega) + self.stiffness * omega / 2.0
    }

    pub(super) fn validate(&self) -> EResult<()> {
        finite(&[self.mass, self.stiffness])?;
        if self.mass < 0.0 || self.stiffness < 0.0 {
            return Err(invalid("the Rayleigh factors must not be negative."));
        }
        Ok(())
    }
}

/// Viscous damping of the modes, which stays uncoupled.
#[derive(Clone, Debug, PartialEq)]
pub enum ModalDamping {
    /// The same ratio in every mode.
    Uniform(Real),
    /// One ratio per requested mode. Equals added to the last one take its ratio.
    PerMode(Vec<Real>),
    /// The ratio of each frequency.
    Rayleigh(Rayleigh),
}

impl ModalDamping {
    /// Ratio of each mode, from its eigenvalue ω².
    pub(super) fn ratios(&self, requested: usize, eigenvalues: &[Real]) -> EResult<Vec<Real>> {
        let ratios: Vec<_> = match self {
            Self::Uniform(ratio) => vec![*ratio; eigenvalues.len()],
            Self::PerMode(ratios) => {
                if ratios.len() != requested || requested == 0 {
                    return Err(invalid("give one damping ratio per requested mode."));
                }
                let last = ratios.len() - 1;
                (0..eigenvalues.len())
                    .map(|i| ratios[i.min(last)])
                    .collect()
            }
            Self::Rayleigh(rayleigh) => {
                rayleigh.validate()?;
                let omega = eigenvalues.iter().map(|v| math::sqrt(*v));
                omega.map(|w| rayleigh.ratio(w)).collect()
            }
        };
        finite(&ratios)?;
        if ratios.iter().any(|z| *z < 0.0) {
            return Err(invalid("a damping ratio must not be negative."));
        }
        Ok(ratios)
    }
}

/// Viscous damper between two nodes, or between a node and the ground.
#[derive(Clone, Debug, PartialEq)]
pub struct Dashpot {
    /// Node where it starts.
    pub node: NodeId,
    /// Node where it ends; `None` is the ground.
    pub other: Option<NodeId>,
    /// Global direction of the damper, normalized.
    pub direction: [Real; 3],
    /// Force per relative velocity along the direction, N·s/m, or moment per relative angular
    /// velocity about it, N·m·s/rad.
    pub coefficient: Real,
    /// Whether it works with the rotations of the nodes about the direction.
    pub rotation: bool,
}

/// Symmetric matrix in global axes, such as the damping of the material of some elements.
#[derive(Clone, Debug)]
pub struct DampingBlock {
    /// Global indices of its rows, all different.
    pub location: Vec<DofIndex>,
    /// Viscous: N·s/m by row and column. Hysteretic: the imaginary stiffness, N/m, which is
    /// the loss factor times the stiffness of the element.
    pub matrix: DMat,
}

/// Viscous damping of the whole matrices, which couples the modes.
#[derive(Clone, Debug, Default)]
pub struct StructuralDamping {
    /// Proportional part.
    pub rayleigh: Rayleigh,
    /// Dampers whose force is also a result.
    pub dashpots: Vec<Dashpot>,
    /// Any other localized damping.
    pub blocks: Vec<DampingBlock>,
}

/// Elongation of a damper as a sum of free displacements.
#[derive(Clone, Debug)]
pub(super) struct Elongation {
    pub coefficient: Real,
    pub terms: Vec<(usize, Real)>,
}

impl Elongation {
    pub fn of(&self, free: &[Real]) -> Real {
        self.terms.iter().map(|&(i, c)| c * free[i]).sum()
    }
}

impl Dashpot {
    pub(super) fn elongation(
        &self,
        map: &DofMap,
        constraints: &Constraints,
    ) -> EResult<Elongation> {
        finite(&self.direction)?;
        finite(&[self.coefficient])?;
        let [x, y, z] = self.direction;
        let length = math::hypot(math::hypot(x, y), z);
        finite(&[length])?;
        if length == 0.0 || self.coefficient < 0.0 || self.other == Some(self.node) {
            return Err(invalid(
                "a damper needs two different nodes, a direction, and a coefficient that is not negative.",
            ));
        }
        let mut terms: Vec<(usize, Real)> = Vec::new();
        let components = if self.rotation {
            [Dof::Rx, Dof::Ry, Dof::Rz]
        } else {
            [Dof::Ux, Dof::Uy, Dof::Uz]
        };
        let ends = [(Some(self.node), -1.0), (self.other, 1.0)];
        for (node, sign) in ends {
            let Some(node) = node else { continue };
            for (dof, component) in components.into_iter().zip(self.direction) {
                if component == 0.0 {
                    continue;
                }
                let global = map.global_index(node, dof)?;
                for &(free, factor) in constraints.free_transformation_row(global)? {
                    let (free, value) = (free.0 as usize, sign * component / length * factor);
                    match terms.iter_mut().find(|t| t.0 == free) {
                        Some(term) => term.1 += value,
                        None => terms.push((free, value)),
                    }
                }
            }
        }
        Ok(Elongation {
            coefficient: self.coefficient,
            terms,
        })
    }
}
