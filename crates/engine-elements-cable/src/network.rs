//! Net of cables and bars in space, with its nodes, supports, and loads.
//!
//! Every load is `constant + λ variable`, with λ the load factor of [`equilibrium`]. Loads keep
//! their direction. The unknowns are the free displacements, node by node, in `x`, `y`, `z`.
//!
//! [`equilibrium`]: crate::equilibrium
use crate::bar::{tangent, Bar};
use crate::catenary::{Cable, Catenary};
use crate::equilibrium::{Evaluation, Problem};
use crate::vector::{add, finite_vector, greatest, norm, scale, sub, Matrix, Vector};
use crate::{finite, invalid, positive};
use engine_core::{EResult, Real};
use engine_linalg::{SparseMatrix, SymMatrix, Triplet};

/// Joint of the net.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Node {
    /// Position in the model, m.
    pub position: [Real; 3],
    /// Displacements that a support holds, along x, y, and z.
    pub fixed: [bool; 3],
    /// Displacement of the support from `position`, m; zero in the free directions.
    pub settlement: [Real; 3],
    /// Force that does not change, N.
    pub constant_load: [Real; 3],
    /// Force multiplied by the load factor, N.
    pub variable_load: [Real; 3],
}

impl Node {
    /// Node free in the three directions and without load.
    pub fn free(position: [Real; 3]) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }

    /// Node held in the three directions.
    pub fn support(position: [Real; 3]) -> Self {
        Self {
            fixed: [true; 3],
            ..Self::free(position)
        }
    }
}

/// What joins two nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// Straight bar.
    Bar(Bar),
    /// Cable with its exact curve.
    Cable(Cable),
    /// Constant force, N, whatever the length: a tensioned cable whose length is still free, as
    /// when the shape is being sought, or a jack.
    Force(Real),
}

/// Part between two nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Member {
    /// Indices of the first and second nodes.
    pub nodes: [usize; 2],
    /// What it is.
    pub part: Part,
    /// Load per unstressed length multiplied by the load factor, N/m, besides that of the part.
    /// Zero for [`Part::Force`].
    pub variable_load: [Real; 3],
}

impl Member {
    /// Member without variable load.
    pub fn new(nodes: [usize; 2], part: Part) -> Self {
        Self {
            nodes,
            part,
            variable_load: [0.0; 3],
        }
    }
}

/// Forces of one member.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemberForces {
    /// Tension at the first and second ends, N, as vectors from the first node to the second. In
    /// a bar in compression they point the other way.
    pub tensions: [[Real; 3]; 2],
    /// Axial force at each end, N, positive in tension.
    pub axial: [Real; 2],
    /// Curve of a cable, for its sag or any of its points.
    pub curve: Option<Catenary>,
}

/// Least scale of the residual over the stiffness of a member. The force of a member is known to
/// `EA` times rounding, so with the usual tolerance of 1e-10 a net without force is still in
/// equilibrium.
const RESOLUTION: Real = 1e-5;

/// Validated net.
#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    nodes: Vec<Node>,
    members: Vec<Member>,
    /// Unknown of each direction of each node.
    unknowns: Vec<[Option<usize>; 3]>,
    order: usize,
}

/// Forces of a member and, if asked, its derivatives.
struct Response {
    ends: [Vector; 2],
    stiffness: Matrix,
    /// Derivatives of `ends` with respect to the load factor.
    rates: [Vector; 2],
    /// Of a cable.
    curve: Option<Catenary>,
}

/// Residual and what scales it.
pub(crate) struct Balance {
    pub residual: Vec<Real>,
    pub scale: Real,
}

impl Network {
    /// Checks nodes and members.
    ///
    /// `ENG-E-0010` for a member that joins a node to itself or to one that does not exist, a
    /// free node without members, or a settlement in a free direction. With no free direction there
    /// is nothing to solve: [`Self::forces`] and [`Self::reactions`] take no displacements.
    pub fn new(nodes: Vec<Node>, members: Vec<Member>) -> EResult<Self> {
        let mut joined = vec![false; nodes.len()];
        for (i, member) in members.iter().enumerate() {
            let [a, b] = member.nodes;
            if a == b || a.max(b) >= nodes.len() {
                return Err(invalid(format!(
                    "Member {i}: it must join two different nodes of the net."
                )));
            }
            finite_vector(member.variable_load, "Variable load of a member (N/m)")?;
            if let Part::Force(force) = member.part {
                finite(force, "Constant force of a member (N)")?;
                if member.variable_load != [0.0; 3] {
                    return Err(invalid(format!(
                        "Member {i}: a constant force has no length to load; load its nodes."
                    )));
                }
            }
            joined[a] = true;
            joined[b] = true;
        }
        let mut order = 0;
        let mut unknowns = Vec::with_capacity(nodes.len());
        for (i, node) in nodes.iter().enumerate() {
            finite_vector(node.position, "Position of a node (m)")?;
            finite_vector(node.settlement, "Settlement of a node (m)")?;
            finite_vector(node.constant_load, "Load of a node (N)")?;
            finite_vector(node.variable_load, "Load of a node (N)")?;
            let mut own = [None; 3];
            for (axis, unknown) in own.iter_mut().enumerate() {
                if node.fixed[axis] {
                    continue;
                }
                if !joined[i] || node.settlement[axis] != 0.0 {
                    return Err(invalid(format!(
                        "Node {i}: a free direction needs a member and no settlement."
                    )));
                }
                *unknown = Some(order);
                order += 1;
            }
            unknowns.push(own);
        }
        Ok(Self {
            nodes,
            members,
            unknowns,
            order,
        })
    }

    /// Nodes in the order given.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// Members in the order given.
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// Unknown of a direction (0, 1, 2) of a node. `None` if it is held or does not exist.
    pub fn unknown(&self, node: usize, axis: usize) -> Option<usize> {
        *self.unknowns.get(node)?.get(axis)?
    }

    /// Displacement of every node, m, from the free ones.
    pub fn displacements(&self, free: &[Real]) -> EResult<Vec<[Real; 3]>> {
        if free.len() != self.order {
            return Err(invalid(format!(
                "Net: {} free displacements were given and it has {}.",
                free.len(),
                self.order
            )));
        }
        let of = |(node, own): (&Node, &[Option<usize>; 3])| {
            let mut out = node.settlement;
            for (value, unknown) in out.iter_mut().zip(own) {
                if let Some(i) = unknown {
                    *value = free[*i];
                }
            }
            finite_vector(out, "Displacement of a node (m)")
        };
        self.nodes.iter().zip(&self.unknowns).map(of).collect()
    }

    /// Forces of every member for the free displacements and the load factor.
    pub fn forces(&self, free: &[Real], load_factor: Real) -> EResult<Vec<MemberForces>> {
        let moved = self.displacements(free)?;
        let of = |member: &Member| {
            let Response { ends, curve, .. } = self.respond(member, &moved, load_factor, false)?;
            let [a, b] = member.nodes;
            let chord = sub(
                add(self.nodes[b].position, moved[b]),
                add(self.nodes[a].position, moved[a]),
            );
            // Only a bar can push; the load of its ends does not change that.
            let axial = match member.part {
                Part::Cable(_) => ends.map(norm),
                _ => ends.map(|t| crate::vector::dot(&t, &chord) / norm(chord)),
            };
            Ok(MemberForces {
                tensions: ends,
                axial,
                curve,
            })
        };
        self.members.iter().map(of).collect()
    }

    /// Force of the supports on every node, N; zero in the free directions of a net in
    /// equilibrium, where it is the residual with the sign changed.
    pub fn reactions(&self, free: &[Real], load_factor: Real) -> EResult<Vec<[Real; 3]>> {
        let moved = self.displacements(free)?;
        let mut out: Vec<Vector> = self
            .nodes
            .iter()
            .map(|n| {
                scale(
                    add(n.constant_load, scale(n.variable_load, load_factor)),
                    -1.0,
                )
            })
            .collect();
        for member in &self.members {
            let [start, end] = self.respond(member, &moved, load_factor, false)?.ends;
            let [a, b] = member.nodes;
            out[a] = sub(out[a], start);
            out[b] = add(out[b], end);
        }
        Ok(out)
    }

    /// Forces of a member, and its derivatives if asked.
    fn respond(
        &self,
        member: &Member,
        moved: &[Vector],
        load_factor: Real,
        derivatives: bool,
    ) -> EResult<Response> {
        let [a, b] = member.nodes;
        let chord = sub(self.nodes[b].position, self.nodes[a].position);
        let relative = sub(moved[b], moved[a]);
        let variable = scale(member.variable_load, load_factor);
        let zero = [0.0; 3];
        match member.part {
            Part::Cable(cable) => {
                let cable = cable.with_load(add(cable.load(), variable))?;
                let hung = cable.hang(add(chord, relative))?;
                let (mut stiffness, mut rates) = ([zero; 3], [zero; 2]);
                if derivatives {
                    stiffness = hung.stiffness();
                    if member.variable_load != zero {
                        let middle = hung.load_rate(member.variable_load);
                        let half = scale(member.variable_load, cable.unstressed_length() / 2.0);
                        rates = [add(middle, half), sub(middle, half)];
                    }
                }
                Ok(Response {
                    ends: hung.end_tensions(),
                    stiffness,
                    rates,
                    curve: Some(hung),
                })
            }
            Part::Bar(bar) => {
                let state = bar.place(chord, relative)?;
                let force = scale(state.direction, state.force);
                let half = bar.unstressed_length() / 2.0;
                let load = scale(add(bar.load(), variable), half);
                let rate = scale(member.variable_load, half);
                Ok(Response {
                    ends: [add(force, load), sub(force, load)],
                    stiffness: state.stiffness,
                    rates: [rate, scale(rate, -1.0)],
                    curve: None,
                })
            }
            Part::Force(force) => {
                let now = add(chord, relative);
                let length = positive(norm(now), "Length of a member of constant force (m)")?;
                let direction = now.map(|v| v / length);
                Ok(Response {
                    ends: [scale(direction, force); 2],
                    stiffness: tangent(0.0, force, length, direction),
                    rates: [zero; 2],
                    curve: None,
                })
            }
        }
    }

    /// Adds `sign · value` to the free directions of a node.
    fn gather(&self, out: &mut [Real], node: usize, value: Vector, sign: Real) {
        for (unknown, value) in self.unknowns[node].iter().zip(value) {
            if let Some(i) = unknown {
                out[*i] += sign * value;
            }
        }
    }

    /// External less internal forces, and the greatest force of a member or a load, or their
    /// resolution if greater.
    pub(crate) fn balance(&self, free: &[Real], load_factor: Real) -> EResult<Balance> {
        let moved = self.displacements(free)?;
        let (mut residual, mut size) = self.external(load_factor);
        for member in &self.members {
            let ends = self.respond(member, &moved, load_factor, false)?.ends;
            size = self.add_ends(&mut residual, member, ends, size);
        }
        Ok(Balance {
            residual,
            scale: size,
        })
    }

    fn external(&self, load_factor: Real) -> (Vec<Real>, Real) {
        let mut residual = vec![0.0; self.order];
        let mut size: Real = 0.0;
        for (i, node) in self.nodes.iter().enumerate() {
            let load = add(node.constant_load, scale(node.variable_load, load_factor));
            self.gather(&mut residual, i, load, 1.0);
            size = size.max(greatest(&load));
        }
        (residual, size)
    }

    fn add_ends(
        &self,
        residual: &mut [Real],
        member: &Member,
        ends: [Vector; 2],
        size: Real,
    ) -> Real {
        self.gather(residual, member.nodes[0], ends[0], 1.0);
        self.gather(residual, member.nodes[1], ends[1], -1.0);
        let resolution = match member.part {
            Part::Bar(bar) => RESOLUTION * bar.ea(),
            Part::Cable(cable) => RESOLUTION * cable.ea(),
            Part::Force(_) => 0.0,
        };
        size.max(resolution)
            .max(greatest(&ends[0]))
            .max(greatest(&ends[1]))
    }

    /// Stiffness that no displacement exceeds by much, summed at every node, N/m.
    pub(crate) fn stiffness_bounds(&self, free: &[Real], load_factor: Real) -> EResult<Vec<Real>> {
        let moved = self.displacements(free)?;
        let mut out = vec![0.0; self.order];
        for member in &self.members {
            let [a, b] = member.nodes;
            let ends = self.respond(member, &moved, load_factor, false)?.ends;
            let chord = sub(
                add(self.nodes[b].position, moved[b]),
                add(self.nodes[a].position, moved[a]),
            );
            let elastic = match member.part {
                Part::Bar(bar) => bar.ea() / bar.unstressed_length(),
                Part::Cable(cable) => cable.ea() / cable.unstressed_length(),
                Part::Force(_) => 0.0,
            };
            let turn = norm(ends[0]).max(norm(ends[1])) / norm(chord);
            let k = if turn.is_finite() {
                elastic + turn
            } else {
                elastic
            };
            for node in member.nodes {
                self.gather(&mut out, node, [k; 3], 1.0);
            }
        }
        Ok(out)
    }
}

impl Problem for Network {
    fn order(&self) -> usize {
        self.order
    }

    fn evaluate(&self, displacements: &[Real], load_factor: Real) -> EResult<Evaluation> {
        let moved = self.displacements(displacements)?;
        let (mut residual, mut size) = self.external(load_factor);
        let mut load = vec![0.0; self.order];
        for (i, node) in self.nodes.iter().enumerate() {
            self.gather(&mut load, i, node.variable_load, 1.0);
        }
        let mut entries = Vec::with_capacity(self.members.len() * 21 + self.order);
        // Every diagonal entry exists, also where nothing is stiff.
        for i in 0..self.order {
            entries.push(Triplet {
                row: i,
                col: i,
                value: 0.0,
            });
        }
        for member in &self.members {
            let response = self.respond(member, &moved, load_factor, true)?;
            size = self.add_ends(&mut residual, member, response.ends, size);
            self.gather(&mut load, member.nodes[0], response.rates[0], 1.0);
            self.gather(&mut load, member.nodes[1], response.rates[1], -1.0);
            for (p, a) in member.nodes.into_iter().enumerate() {
                for (q, b) in member.nodes.into_iter().enumerate() {
                    let sign = if p == q { 1.0 } else { -1.0 };
                    for (i, row) in self.unknowns[a].iter().enumerate() {
                        for (j, col) in self.unknowns[b].iter().enumerate() {
                            if let (Some(row), Some(col)) = (*row, *col) {
                                if col <= row {
                                    entries.push(Triplet {
                                        row,
                                        col,
                                        value: sign * response.stiffness[i][j],
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        let lower = SparseMatrix::from_triplets(self.order, self.order, &entries)?;
        Ok(Evaluation {
            residual,
            tangent: SymMatrix::from_lower(lower)?,
            load,
            scale: size,
        })
    }
}
