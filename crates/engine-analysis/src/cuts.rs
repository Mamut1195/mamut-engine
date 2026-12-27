//! Everything that reads the model by sections: stories, groups, and strips.
//!
//! The recovery of a case gives [`Cuts`] the end actions of each element once. How each kind
//! of cut chooses its elements and presents their forces is in [`crate::stories`] and
//! [`crate::strips`]; here is only the mechanics that they share.

use crate::edge_moments::EdgeMoments;
use crate::ground::{Bed, BedResult};
use crate::stories::{Stories, StoryResult};
use crate::strips::{StripResult, Strips};
use engine_assembly::DofMap;
use engine_contracts::MemberLoad;
use engine_core::{Dof, EResult, MemberId, NodeId, Real};

/// Cuts of a model, ready to read any of its cases. Empty by default.
#[derive(Clone, Debug, Default)]
pub struct Cuts {
    /// Between heights, with their groups.
    pub stories: Stories,
    /// Along any direction.
    pub strips: Strips,
    /// Ground under slabs and members. It is read from the displacements, not from the elements.
    pub beds: Vec<Bed>,
    /// Rigid links, each slave with its master, in the order of the constraints: the id that
    /// they have as parts of the stories, which no element has.
    pub links: Vec<(MemberId, [NodeId; 2])>,
    /// Walls and slabs whose moments at the corners are corrected.
    pub edges: EdgeMoments,
}

/// What the cuts read in one case.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutResults {
    /// In the order of [`Stories`].
    pub stories: Vec<StoryResult>,
    /// In the order of [`Strips`].
    pub strips: Vec<StripResult>,
    /// In the order of [`Cuts::beds`].
    pub beds: Vec<BedResult>,
}

impl Cuts {
    /// Results with the drifts and the ground, and no forces yet, from `[Ux, Uy, Uz, …]` of each node.
    pub fn start(&self, displacement: impl Fn(NodeId) -> Option<[Real; 6]>) -> EResult<CutResults> {
        Ok(CutResults {
            beds: self
                .beds
                .iter()
                .map(|bed| bed.read(&displacement))
                .collect::<EResult<_>>()?,
            stories: self.stories.drifts(displacement)?,
            strips: self.strips.start(),
        })
    }

    /// Reads again the ground along members, with the displacements that each one sees. Those of
    /// a member that arrived on a moved structure are not those of its nodes.
    pub(crate) fn along(
        &self,
        results: &mut CutResults,
        displacement: impl Fn(MemberId, NodeId) -> Option<[Real; 6]>,
    ) -> EResult<()> {
        for (bed, found) in self.beds.iter().zip(&mut results.beds) {
            if let Some(line) = &bed.line {
                let (force, line) = line.read(&displacement)?;
                (found.force, found.line) = (force, Some(line));
            }
        }
        Ok(())
    }

    /// Whether some cut needs the end actions of a member or surface.
    pub(crate) fn crosses(&self, id: MemberId) -> bool {
        self.stories.crosses(id) || self.strips.crosses(id)
    }

    /// Adds the end actions of a member or surface, `internal − Σ loads` in global axes.
    /// [`crate::results::CaseResults`] does it for every element; other solutions, for each.
    pub fn add(
        &self,
        results: &mut CutResults,
        id: MemberId,
        dofs: &[Dof],
        internal: &[Real],
        loads: &[Vec<Real>],
    ) -> EResult<()> {
        if !self.crosses(id) {
            return Ok(());
        }
        let action = |node: usize| action(node, dofs, internal, loads);
        self.stories.add(&mut results.stories, id, &action)?;
        self.strips.add(&mut results.strips, id, &action)
    }

    /// Adds what the rigid links carry across the levels, from the force of each one on its
    /// slave.
    pub fn add_links(
        &self,
        results: &mut CutResults,
        map: &DofMap,
        forces: &[[Real; 6]],
    ) -> EResult<()> {
        for ((id, [slave, master]), force) in self.links.iter().zip(forces) {
            if !self.stories.crosses(*id) {
                continue;
            }
            let (from, to) = (map.coordinates(*master)?, map.coordinates(*slave)?);
            let received = moved(*force, std::array::from_fn(|i| to[i] - from[i]));
            // What the slave applies on the piece, and what the master does.
            let actions = [force.map(|v| -v), received];
            self.stories
                .add(&mut results.stories, *id, &|node| actions[node])?;
        }
        Ok(())
    }

    /// Whether a plane between the nodes of an element needs [`Self::add_loads`].
    pub fn splits(&self, id: MemberId) -> bool {
        self.strips.splits(id)
    }

    /// Adds to the strips the loads that act beyond a plane between the nodes of a member or
    /// surface, after [`Self::add`]. `corners` are the ends of the loaded part of a member, or
    /// the nodes of a surface in order, whose local z is `normal`.
    pub fn add_loads(
        &self,
        results: &mut CutResults,
        id: MemberId,
        corners: &[[Real; 3]],
        normal: [Real; 3],
        loads: &[MemberLoad],
    ) -> EResult<()> {
        self.strips
            .add_loads(&mut results.strips, id, (corners, normal), loads)
    }
}

/// Force and moment `[Fx, Fy, Fz, Mx, My, Mz]` that a node applies on an element.
fn action(node: usize, dofs: &[Dof], internal: &[Real], loads: &[Vec<Real>]) -> [Real; 6] {
    let mut action = [0.0; 6];
    for (k, dof) in dofs.iter().enumerate() {
        let i = node * dofs.len() + k;
        action[dof.index()] = internal[i] - loads.iter().map(|load| load[i]).sum::<Real>();
    }
    action
}

/// The same force and moment about the point that sees its place at `arm`.
pub(crate) fn moved([fx, fy, fz, mx, my, mz]: [Real; 6], [x, y, z]: [Real; 3]) -> [Real; 6] {
    [
        fx,
        fy,
        fz,
        mx + y * fz - z * fy,
        my + z * fx - x * fz,
        mz + x * fy - y * fx,
    ]
}

/// Components of a force and a moment along three unit vectors.
pub(crate) fn turned(action: [Real; 6], axes: &[[Real; 3]; 3]) -> [Real; 6] {
    std::array::from_fn(|i| dot(&action[i / 3 * 3..][..3], &axes[i % 3]))
}

pub(crate) fn dot(a: &[Real], b: &[Real; 3]) -> Real {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

pub(crate) fn cross(a: [Real; 3], b: [Real; 3]) -> [Real; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
