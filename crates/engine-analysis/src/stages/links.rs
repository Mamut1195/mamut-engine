//! Rigid links while the structure grows: what each one joins, and where it starts.
use super::second_order::Geometric;
use super::solve::{Config, Known, Track};
use super::{Job, Placement};
use crate::cuts::cross;
use engine_assembly::{arm_stiffness, DofMap, Follows, RigidLink};
use engine_core::{Dof, DofIndex, EResult, NodeId, Real};
use engine_linalg::{DMat, LinAlgBackend};

const ALL: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];

/// One slave and its master.
pub(super) struct Link {
    pub rigid: RigidLink,
    slave: NodeId,
    /// What each tied component of the slave follows.
    pub follows: Vec<Follows>,
    /// From the master to the slave, m.
    arm: [Real; 3],
    /// Components of the master and of the slave that exist.
    master: [Option<DofIndex>; 6],
    own: [Option<DofIndex>; 6],
    /// Rotations of the master that exist, and which ones they are.
    turns: Vec<DofIndex>,
    axes: Vec<usize>,
    /// Whether no part ever reaches the slave.
    alone: bool,
}

/// How a link started: what its slave and master had apart then, besides the arm, m, and the
/// rotations that its master already had.
#[derive(Clone, Copy, Debug)]
pub(super) struct Arm {
    apart: [Real; 3],
    turned: [Real; 3],
}

fn at(u: &[Real], index: Option<DofIndex>) -> Real {
    index.map_or(0.0, |i| u[i.0 as usize])
}

impl Link {
    pub(super) fn all(job: &Job<'_>, map: &DofMap) -> EResult<Vec<Self>> {
        let mut all = Vec::new();
        for link in job.links {
            for &slave in &link.slaves {
                let exists = |node| ALL.map(|dof| map.global_index(node, dof).ok());
                let (from, to) = (map.coordinates(link.master)?, map.coordinates(slave)?);
                let master = exists(link.master);
                let turns = (0..3).filter_map(|i| Some((master[3 + i]?, i)));
                let (turns, axes) = turns.unzip();
                all.push(Self {
                    rigid: RigidLink {
                        master: link.master,
                        slaves: vec![slave],
                        dofs: link.dofs.clone(),
                    },
                    slave,
                    follows: link.follows(map, slave)?,
                    arm: std::array::from_fn(|i| to[i] - from[i]),
                    master,
                    own: exists(slave),
                    turns,
                    axes,
                    alone: !job.parts.iter().any(|p| p.nodes.contains(&slave)),
                });
            }
        }
        Ok(all)
    }

    pub(super) fn joins(&self, node: NodeId) -> bool {
        node == self.slave || node == self.rigid.master
    }

    /// Marks the components that the link brings to the structure, and says whether it acts:
    /// whether its slave is there.
    pub(super) fn join(&self, active: &mut [bool]) -> bool {
        let there = |active: &[bool], dofs: &[Option<DofIndex>]| {
            dofs.iter().flatten().any(|i| active[i.0 as usize])
        };
        if self.alone && there(active, &self.master) {
            // Also the ones that it leaves free, so that nothing holds them unnoticed.
            for index in self.own.iter().flatten() {
                active[index.0 as usize] = true;
            }
        }
        if !there(active, &self.own) {
            return false;
        }
        for (slave, terms) in &self.follows {
            if active[slave.0 as usize] {
                for (index, _) in terms {
                    active[index.0 as usize] = true;
                }
            } else if terms.iter().any(|(i, _)| active[i.0 as usize]) {
                active[slave.0 as usize] = true;
            }
        }
        true
    }

    /// Moves the components whose masters are already known. Returns whether it found some.
    pub(super) fn follow(&self, known: &mut [bool], u: &mut [Real]) -> bool {
        let mut found = false;
        for (slave, terms) in &self.follows {
            let slave = slave.0 as usize;
            if !known[slave] && terms.iter().all(|(i, _)| known[i.0 as usize]) {
                u[slave] = terms.iter().map(|(i, a)| a * u[i.0 as usize]).sum();
                known[slave] = true;
                found = true;
            }
        }
        found
    }

    /// The link with the components that [`Self::follow`] could not find.
    pub(super) fn unknown(&self, known: &[bool]) -> Option<RigidLink> {
        let each = self.follows.iter().zip(&self.rigid.dofs);
        let left = each.filter(|((slave, _), _)| !known[slave.0 as usize]);
        let dofs: Vec<_> = left.map(|(_, dof)| *dof).collect();
        (!dofs.is_empty()).then(|| RigidLink {
            dofs,
            ..self.rigid.clone()
        })
    }

    /// How it starts, with the displacements of that moment.
    pub(super) fn arm(&self, placement: Placement, u: &[Real]) -> Arm {
        let turns: [Real; 3] = std::array::from_fn(|i| at(u, self.master[3 + i]));
        // A piece that follows the structure has turned with it; one of the drawings has not.
        let (turned, with) = match placement {
            Placement::Design => (turns, [0.0; 3]),
            Placement::Deformed => ([0.0; 3], cross(turns, self.arm)),
        };
        Arm {
            apart: std::array::from_fn(|i| at(u, self.own[i]) - at(u, self.master[i]) - with[i]),
            turned,
        }
    }
}

impl Known<'_, '_> {
    /// What the forces of the links add on their masters when their arms move, from the forces
    /// that the parts and loads leave on the nodes, without those of the tendons.
    pub(super) fn arms<B: LinAlgBackend>(
        &self,
        config: &Config<B>,
        track: &Track,
        left: &[Real],
    ) -> EResult<Vec<Geometric<'_>>> {
        let mut found = Vec::with_capacity(config.on.len());
        if config.on.is_empty() {
            return Ok(found);
        }
        let mut left = left.to_vec();
        self.push(&mut left, &track.tendons);
        let carried = config.system.constraints().carry(&left)?;
        for (&l, force) in config.on.iter().zip(config.system.link_forces(&carried)?) {
            let link = &self.constant.links[l];
            let (Some(arm), false) = (&track.arms[l], link.turns.is_empty()) else {
                continue;
            };
            let force = [force[0], force[1], force[2]];
            let whole = arm_stiffness(force, link.arm);
            let apart = cross(arm.apart, force);
            let axes = &link.axes;
            let rows = axes.iter().flat_map(|&r| axes.iter().map(move |&c| (r, c)));
            let kg = DMat::new(
                axes.len(),
                axes.len(),
                rows.map(|(r, c)| whole[r][c]).collect(),
            )?;
            let moved: Vec<_> = link
                .turns
                .iter()
                .zip(axes)
                .map(|(i, &axis)| track.u[i.0 as usize] - arm.turned[axis])
                .collect();
            let mut force = super::parts::product(&kg, &moved);
            for (sum, &axis) in force.iter_mut().zip(axes) {
                *sum += apart[axis];
            }
            found.push(Geometric {
                part: None,
                location: &link.turns,
                kg,
                force,
            });
        }
        Ok(found)
    }
}
