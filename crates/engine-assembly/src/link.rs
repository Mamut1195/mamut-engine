//! Nodes tied to another one as if a rigid piece joined them.
//!
//! For `r = x_slave − x_master`, each tied component of the slave follows the motion of the piece:
//! `u_s = u_m + θ_m × r` and `θ_s = θ_m`. The components left out stay independent. There is no
//! artificial stiffness: the tied components leave the system, and their forces, with the moment
//! that they make, go to the master. See `provenance/ENG-ASM-002.md`.
//!
//! A master may follow another link or a [`crate::RigidDiaphragm`], and a slave may be a node of
//! a floor, as long as each component follows only one of them and there is no cycle.
use crate::diaphragm::Relations;
use crate::{error, finite, DofMap};
use engine_core::{Dof, DofIndex, EResult, EngineError, EntityRef, NodeId, Real};
use engine_linalg::Triplet;

/// Rigid piece between a master and other nodes, for small rotations.
#[derive(Clone, Debug, PartialEq)]
pub struct RigidLink {
    /// Node that defines the motion.
    pub master: NodeId,
    /// Nodes that follow it.
    pub slaves: Vec<NodeId>,
    /// Components of the slaves that follow it, in global axes. Every slave must have them, and
    /// the master, those that their motion needs, also the rotations of the arms.
    pub dofs: Vec<Dof>,
}

/// Component of a slave, and what it is of those of its master: `u = Σ coefficient · u_i`.
pub type Follows = (DofIndex, Vec<(DofIndex, Real)>);

impl RigidLink {
    /// What each component of one of the slaves follows, in the order of `dofs`.
    ///
    /// # Errors
    /// ENG-E-0003 for a missing node; ENG-E-0011 for a component that a node does not have.
    pub fn follows(&self, map: &DofMap, slave: NodeId) -> EResult<Vec<Follows>> {
        let (origin, place) = (map.coordinates(self.master)?, map.coordinates(slave)?);
        let arm: [Real; 3] = std::array::from_fn(|i| place[i] - origin[i]);
        let mut all = Vec::with_capacity(self.dofs.len());
        for &dof in &self.dofs {
            let index = map.global_index(slave, dof)?;
            let mut terms = vec![(map.global_index(self.master, dof)?, 1.0)];
            if dof.index() < 3 {
                let turns = [Dof::Rx, Dof::Ry, Dof::Rz].into_iter();
                for (turn, a) in turns.zip(turned(dof.index(), arm)) {
                    if a != 0.0 {
                        terms.push((map.global_index(self.master, turn)?, a));
                    }
                }
            }
            all.push((index, terms));
        }
        Ok(all)
    }
}

/// Stiffness of a force on the end of an arm that turns, by the rotations of its start. The end
/// also moves `½ θ × (θ × r)`, and the force `λ` works on it: `½(λrᵀ + rλᵀ) − (λ·r) I`.
pub fn arm_stiffness(force: [Real; 3], arm: [Real; 3]) -> [[Real; 3]; 3] {
    let work: Real = force.iter().zip(&arm).map(|(f, a)| f * a).sum();
    std::array::from_fn(|row| {
        std::array::from_fn(|col| {
            let mut value = (force[row] * arm[col] + arm[row] * force[col]) / 2.0;
            if row == col {
                value -= work;
            }
            value
        })
    })
}

/// What the floors and rigid links of a model transmit in one state, N and N·m.
#[derive(Clone, Debug, PartialEq)]
pub struct TieForces {
    /// Sum of their actions on every global DOF: with it, each node is in equilibrium.
    pub actions: Vec<Real>,
    /// `[Fx, Fy, Fz, Mx, My, Mz]` of each link on each of its slaves, in their order.
    pub links: Vec<[Real; 6]>,
}

/// Component that follows others: `u = Σ coefficient · u_i`.
#[derive(Clone, Debug)]
pub(crate) struct Tie {
    pub slave: DofIndex,
    pub terms: Vec<(DofIndex, Real)>,
}

/// Arm of a tied translation, for the second-order moments.
#[derive(Clone, Debug)]
pub(crate) struct Arm {
    slave: DofIndex,
    axis: usize,
    arm: [Real; 3],
    /// Rotations of the master that exist.
    turns: [Option<DofIndex>; 3],
}

/// Links ready to use, the ties of the floors among them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ties {
    /// Each one after those that it follows.
    ordered: Vec<Tie>,
    arms: Vec<Arm>,
}

/// Rows of the motion of a rigid piece: translations by rotations.
fn turned(axis: usize, arm: [Real; 3]) -> [Real; 3] {
    let [x, y, z] = arm;
    [[0.0, z, -y], [-z, 0.0, x], [y, -x, 0.0]][axis]
}

fn wrong(code: &'static str, message: &str, node: NodeId) -> EngineError {
    let mut e = error(code, message);
    e.entities.push(EntityRef::Node(node));
    e
}

impl Ties {
    /// Adds the links to the relations of the floors, which it leaves in terms of independent
    /// components.
    pub fn new(map: &DofMap, relations: &mut Relations, links: &[RigidLink]) -> EResult<Self> {
        if links.is_empty() {
            return Ok(Self::default());
        }
        let own = |i: usize, row: &[(DofIndex, Real)]| row == [(DofIndex(i as u32), 1.0)];
        let mut tied: Vec<bool> = relations
            .iter()
            .enumerate()
            .map(|(i, row)| !own(i, row))
            .collect();
        let mut arms = Vec::new();
        for link in links {
            for &node in std::iter::once(&link.master).chain(&link.slaves) {
                if !map.contains_node(node) {
                    return Err(wrong(
                        "ENG-E-0003",
                        "A node of a rigid link does not exist.",
                        node,
                    ));
                }
            }
            let (dim, origin) = map.geometry(link.master)?;
            if link.slaves.is_empty() || link.dofs.is_empty() {
                return Err(wrong(
                    "ENG-E-0010",
                    "A rigid link needs slaves and components.",
                    link.master,
                ));
            }
            for &slave in &link.slaves {
                let (other, place) = map.geometry(slave)?;
                if slave == link.master || other != dim {
                    return Err(wrong(
                        "ENG-E-0010",
                        "A rigid link joins different nodes of the same dimension.",
                        slave,
                    ));
                }
                let arm: [Real; 3] = std::array::from_fn(|i| place[i] - origin[i]);
                finite(&arm)?;
                for (&dof, (index, terms)) in link.dofs.iter().zip(link.follows(map, slave)?) {
                    if std::mem::replace(&mut tied[index.0 as usize], true) {
                        return Err(wrong(
                            "ENG-E-0010",
                            &format!("{dof} of this node already follows another one."),
                            slave,
                        ));
                    }
                    let axis = dof.index();
                    if axis < 3 {
                        arms.push(Arm {
                            slave: index,
                            axis,
                            arm,
                            turns: [Dof::Rx, Dof::Ry, Dof::Rz]
                                .map(|turn| map.global_index(link.master, turn).ok()),
                        });
                    }
                    relations[index.0 as usize] = terms;
                }
            }
        }
        let ordered = order(map, relations, &tied)?;
        // Each master is already in terms of independent components.
        for tie in &ordered {
            let mut whole: Vec<(DofIndex, Real)> = Vec::new();
            for &(i, a) in &tie.terms {
                for &(j, b) in &relations[i.0 as usize] {
                    match whole.iter_mut().find(|(k, _)| *k == j) {
                        Some((_, sum)) => *sum += a * b,
                        None => whole.push((j, a * b)),
                    }
                }
            }
            whole.retain(|(_, a)| *a != 0.0);
            finite(&whole.iter().map(|(_, a)| *a).collect::<Vec<_>>())?;
            relations[tie.slave.0 as usize] = whole;
        }
        Ok(Self { ordered, arms })
    }

    /// Forces that the ties transmit: on each slave, all that its own tie gives it, with what
    /// others bring to it, and on each master the sum of what it has and what it receives.
    pub fn carry(&self, residual: &[Real]) -> Vec<Real> {
        let mut carried = residual.to_vec();
        for tie in self.ordered.iter().rev() {
            let force = carried[tie.slave.0 as usize];
            for &(i, a) in &tie.terms {
                carried[i.0 as usize] += a * force;
            }
        }
        carried
    }

    /// Actions of all the ties on the nodes, from the forces of [`Self::carry`].
    pub fn actions(&self, carried: &[Real]) -> Vec<Real> {
        let mut actions = vec![0.0; carried.len()];
        for tie in &self.ordered {
            let force = carried[tie.slave.0 as usize];
            actions[tie.slave.0 as usize] += force;
            for &(i, a) in &tie.terms {
                actions[i.0 as usize] -= a * force;
            }
        }
        actions
    }

    /// [`arm_stiffness`] of the forces of the links, on the rotations of the masters.
    pub fn geometric(&self, carried: &[Real]) -> Vec<Triplet> {
        let mut all = Vec::new();
        for arm in &self.arms {
            let mut force = [0.0; 3];
            force[arm.axis] = carried[arm.slave.0 as usize];
            for (row, values) in arm_stiffness(force, arm.arm).into_iter().enumerate() {
                for (col, value) in values.into_iter().enumerate() {
                    if let (Some(r), Some(c), true) = (arm.turns[row], arm.turns[col], value != 0.0)
                    {
                        all.push(Triplet {
                            row: r.0 as usize,
                            col: c.0 as usize,
                            value,
                        });
                    }
                }
            }
        }
        all
    }
}

/// The ties so that each one comes after those that it follows.
fn order(map: &DofMap, relations: &Relations, tied: &[bool]) -> EResult<Vec<Tie>> {
    let mut waits: Vec<usize> = vec![0; relations.len()];
    let mut followers: Vec<Vec<usize>> = vec![Vec::new(); relations.len()];
    for (i, row) in relations.iter().enumerate().filter(|(i, _)| tied[*i]) {
        for (master, _) in row.iter().filter(|(m, _)| tied[m.0 as usize]) {
            waits[i] += 1;
            followers[master.0 as usize].push(i);
        }
    }
    let mut ready: Vec<usize> = (0..relations.len())
        .filter(|&i| tied[i] && waits[i] == 0)
        .collect();
    let mut next = 0;
    while next < ready.len() {
        for &i in &followers[ready[next]] {
            waits[i] -= 1;
            if waits[i] == 0 {
                ready.push(i);
            }
        }
        next += 1;
    }
    if let Some(i) = (0..relations.len()).find(|&i| tied[i] && waits[i] > 0) {
        let (node, _) = map.label(DofIndex(i as u32))?;
        return Err(wrong(
            "ENG-E-0010",
            "The rigid links go around: a master follows one of its slaves.",
            node,
        ));
    }
    Ok(ready
        .into_iter()
        .map(|i| Tie {
            slave: DofIndex(i as u32),
            terms: relations[i].clone(),
        })
        .collect())
}
