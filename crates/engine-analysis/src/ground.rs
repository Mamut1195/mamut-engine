//! Pressure and force of the ground under slabs, read from the displacements of a case.
//!
//! Ground that pushes and pulls gives values that are sums of displacements with constant
//! factors. Whoever builds its elements gives the factors, and every analysis combines the
//! values like any other response.
use crate::finite;
use engine_core::{EResult, EngineError, NodeId, Real};

/// Value that is a sum over nodes of `factors · [Ux, Uy, Uz, Rx, Ry, Rz]`.
pub type Reading = Vec<(NodeId, [Real; 6])>;

/// Ground under one or more slabs.
#[derive(Clone, Debug, PartialEq)]
pub struct Bed {
    /// Name of the results.
    pub id: String,
    /// Pressure at each node, Pa, positive where the ground pushes the slab.
    pub pressures: Vec<(NodeId, Reading)>,
    /// Components of the force of the ground on the slabs along the global axes, N.
    pub force: [Reading; 3],
}

/// What the ground does in one case.
#[derive(Clone, Debug, PartialEq)]
pub struct BedResult {
    /// Name of the bed.
    pub id: String,
    /// Pressure at each node, Pa, in the order of [`Bed::pressures`].
    pub pressures: Vec<(NodeId, Real)>,
    /// Force of the ground on the slabs, global axes, N.
    pub force: [Real; 3],
}

impl Bed {
    pub(crate) fn read(
        &self,
        displacement: impl Fn(NodeId) -> Option<[Real; 6]>,
    ) -> EResult<BedResult> {
        let sum = |reading: &Reading| -> EResult<Real> {
            let mut sum = 0.0;
            for (node, factors) in reading {
                let u = displacement(*node).ok_or_else(|| {
                    EngineError::new("ENG-E-0003", "Ground: a node has no displacements.")
                })?;
                sum += factors.iter().zip(u).map(|(f, u)| f * u).sum::<Real>();
            }
            finite(&[sum])?;
            Ok(sum)
        };
        let mut pressures = Vec::with_capacity(self.pressures.len());
        for (node, reading) in &self.pressures {
            pressures.push((*node, sum(reading)?));
        }
        let [x, y, z] = &self.force;
        Ok(BedResult {
            id: self.id.clone(),
            pressures,
            force: [sum(x)?, sum(y)?, sum(z)?],
        })
    }
}

impl BedResult {
    /// Visits every value, always in the same order.
    pub(crate) fn visit(&mut self, visit: &mut dyn FnMut(&mut Real)) {
        self.pressures.iter_mut().for_each(|(_, p)| visit(p));
        self.force.iter_mut().for_each(visit);
    }

    /// Whether both have the same nodes.
    pub(crate) fn matches(&self, other: &Self) -> bool {
        let nodes = |bed: &Self| bed.pressures.iter().map(|(n, _)| *n).collect::<Vec<_>>();
        self.id == other.id && nodes(self) == nodes(other)
    }
}
