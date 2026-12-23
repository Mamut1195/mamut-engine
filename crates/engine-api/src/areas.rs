//! Area loads on floors, roofs, and walls that the model does not mesh.
//!
//! [`engine_loads::area`] says what each edge of a panel carries. Here each edge finds the
//! members along it, or the sides of the shells where there is no member, and its load
//! becomes an ordinary member or nodal load. The rest of the engine does not know that
//! area loads exist.
use crate::{extensions::Beam, shells, ApiError};
use engine_contracts::MemberLoad;
use engine_core::math;
use engine_core::{Dim, Dof, MemberId, NodeId};
use engine_loads::area::{shares, Share, TOLERANCE};
use engine_model::{DofValue, Model, NodalLoad};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Uniform force over a flat convex panel, in global axes.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AreaLoad {
    /// Corners in order around the panel; nodes between two corners are not listed.
    pub nodes: Vec<u32>,
    pub force_per_area: [f64; 3],
    /// Direction that the panel spans; none is two ways.
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub span: Option<[f64; 3]>,
}

type Point = [f64; 3];
pub(crate) const FORCES: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];

/// What holds a stretch of an edge, with positions from its first corner.
#[derive(Clone)]
struct Carrier {
    /// Of both nodes, the first one before the second.
    at: [f64; 2],
    nodes: [u32; 2],
    kind: Kind,
}

#[derive(Clone)]
enum Kind {
    Member {
        id: MemberId,
        /// Whether the member goes from the first node to the second.
        forward: bool,
        /// Of the deformable part, inside the rigid arms.
        flexible: [f64; 2],
    },
    /// Side of a shell, whose displacement is linear.
    Side,
}

struct Frame<'a> {
    points: BTreeMap<u32, Point>,
    /// By each of its nodes: the other node and the member, or none for the side of a shell.
    links: BTreeMap<u32, Vec<(u32, Option<usize>)>>,
    model: &'a Model,
    elements: &'a [Beam],
}

fn invalid(message: String) -> ApiError {
    ApiError::InvalidInput(message)
}

/// Turns the area loads of each case into member loads and nodal loads.
pub(crate) fn expand(
    cases: &[Vec<AreaLoad>],
    model: &mut Model,
    elements: &[Beam],
    shells: &[shells::Input],
    loads: &mut [Vec<(MemberId, MemberLoad)>],
) -> Result<(), ApiError> {
    if cases.iter().all(Vec::is_empty) {
        return Ok(());
    }
    let mut nodal = Vec::with_capacity(cases.len());
    let mut count = 0;
    {
        let frame = Frame::new(model, elements, shells);
        // Neighboring panels and other cases load the same edges.
        let mut known = BTreeMap::new();
        for (case, (records, loads)) in cases.iter().zip(loads).enumerate() {
            let name = &model.cases[case].name;
            let mut nodes = BTreeMap::<u32, [f64; 6]>::new();
            let before = loads.len();
            for (i, load) in records.iter().enumerate() {
                let fail = |message: String| {
                    invalid(format!("Case {name}, area load {}: {message}", i + 1))
                };
                let mut corners = Vec::with_capacity(load.nodes.len());
                for id in &load.nodes {
                    let point = frame.points.get(id);
                    corners.push(*point.ok_or_else(|| fail(format!("missing D3 node {id}")))?);
                }
                for share in shares(&corners, load.span).map_err(|e| fail(e.message))? {
                    let ends = [share.edge, (share.edge + 1) % corners.len()];
                    let ends = ends.map(|i| load.nodes[i]);
                    let edge = known.entry(ends).or_insert_with(|| frame.carriers(ends));
                    let edge = edge.as_ref().map_err(|e| fail(e.clone()))?;
                    edge.carry(&share, load.force_per_area, loads, &mut nodes)
                        .map_err(fail)?;
                }
                if count + loads.len() - before > crate::limits::MAX_LOADS {
                    return Err(crate::limits::exceeded(
                        "MAX_LOADS",
                        crate::limits::MAX_LOADS,
                    ));
                }
            }
            count += loads.len() - before;
            nodal.push(nodes);
        }
    }
    for (case, nodes) in model.cases.iter_mut().zip(nodal) {
        for (id, force) in nodes {
            add(&mut case.loads, NodeId(id), force);
        }
    }
    Ok(())
}

/// Adds to the load that the node already has: a case accepts each component once.
fn add(loads: &mut Vec<NodalLoad>, node: NodeId, force: [f64; 6]) {
    for (dof, value) in FORCES.into_iter().zip(force) {
        if value == 0.0 {
            continue;
        }
        let found = loads
            .iter_mut()
            .filter(|l| l.node == node)
            .flat_map(|l| &mut l.values)
            .find(|v| v.dof == dof);
        match found {
            Some(found) => found.value += value,
            None => loads.push(NodalLoad {
                node,
                values: vec![DofValue { dof, value }],
            }),
        }
    }
}

struct Edge {
    direction: Point,
    ends: [u32; 2],
    carriers: Vec<Carrier>,
}

impl<'a> Frame<'a> {
    fn new(model: &'a Model, elements: &'a [Beam], shells: &[shells::Input]) -> Self {
        let nodes = model.nodes.iter().filter(|n| n.dim == Dim::D3);
        let mut links = BTreeMap::<u32, Vec<_>>::new();
        let mut join = |[a, b]: [u32; 2], member| {
            links.entry(a).or_default().push((b, member));
            links.entry(b).or_default().push((a, member));
        };
        for (i, member) in model.members.iter().enumerate() {
            join(member.nodes.map(|n| n.0), Some(i));
        }
        let mut sides = BTreeSet::new();
        for shell in shells {
            for i in 0..4 {
                let [a, b] = [shell.nodes[i], shell.nodes[(i + 1) % 4]];
                if sides.insert([a.min(b), a.max(b)]) {
                    join([a, b], None);
                }
            }
        }
        Self {
            points: nodes.map(|n| (n.id.0, n.coordinates)).collect(),
            links,
            model,
            elements,
        }
    }

    /// Follows the edge from its first corner, link by link.
    fn carriers(&self, ends: [u32; 2]) -> Result<Edge, String> {
        let [from, to] = ends.map(|id| self.points[&id]);
        let line: Point = std::array::from_fn(|i| to[i] - from[i]);
        let length = math::hypot(math::hypot(line[0], line[1]), line[2]);
        let direction = line.map(|v| v / length);
        // Position along the edge, or none away from it.
        let place = |id: u32| {
            let p = self.points.get(&id)?;
            let r: Point = std::array::from_fn(|i| p[i] - from[i]);
            let along = (0..3).map(|i| r[i] * direction[i]).sum::<f64>();
            let away = (0..3)
                .map(|i| (r[i] - along * direction[i]).abs())
                .fold(0.0, f64::max);
            let inside = (-TOLERANCE..=length + TOLERANCE).contains(&along);
            (inside && away <= TOLERANCE).then_some(along)
        };
        let mut carriers = Vec::new();
        let (mut node, mut at) = (ends[0], 0.0);
        // Nodes without a link along the edge are passed over; their gaps show up later.
        while length - at > TOLERANCE {
            let ahead = self.links.get(&node).into_iter().flatten();
            let ahead: Vec<_> = ahead
                .filter_map(|&(other, member)| Some((other, member, place(other)?)))
                .filter(|(_, _, end)| *end > at + TOLERANCE)
                .collect();
            let members: Vec<_> = ahead.iter().filter(|(_, m, _)| m.is_some()).collect();
            if members.len() > 1 {
                return Err(format!(
                    "more than one member leaves node {node} along the edge {}-{}",
                    ends[0], ends[1]
                ));
            }
            let side = || ahead.iter().min_by(|a, b| a.2.total_cmp(&b.2));
            let Some(&(other, member, end)) = members.first().copied().or_else(side) else {
                let next = self.points.keys().filter_map(|&id| Some((id, place(id)?)));
                let next = next
                    .filter(|(id, p)| *p > at + TOLERANCE && self.links.contains_key(id))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                match next {
                    Some(next) => (node, at) = next,
                    None => break,
                }
                continue;
            };
            let kind = match member {
                None => Kind::Side,
                Some(i) => {
                    let member = &self.model.members[i];
                    let forward = member.nodes[0].0 == node;
                    let mut arms = self.elements[i]
                        .offsets
                        .map(|arm| (0..3).map(|axis| arm[axis] * direction[axis]).sum::<f64>());
                    if !forward {
                        arms.swap(0, 1);
                    }
                    Kind::Member {
                        id: member.id,
                        forward,
                        flexible: [at + arms[0], end + arms[1]],
                    }
                }
            };
            carriers.push(Carrier {
                at: [at, end],
                nodes: [node, other],
                kind,
            });
            (node, at) = (other, end);
        }
        Ok(Edge {
            direction,
            ends,
            carriers,
        })
    }
}

/// Part of a share between two positions, with its widths; none if it is empty.
fn clip(share: &Share, [low, high]: [f64; 2]) -> Option<([f64; 2], [f64; 2])> {
    let [start, end] = share.range;
    let (a, b) = (start.max(low), end.min(high));
    let width = |s: f64| {
        let x = (s - start) / (end - start);
        share.width[0] + (share.width[1] - share.width[0]) * x
    };
    (b - a > 1e-9 * (1.0 + end.abs())).then(|| ([a, b], [width(a), width(b)]))
}

/// The ends of a member exactly, without the rounding of the geometry.
fn snap(x: f64) -> f64 {
    match x {
        _ if x < 1e-12 => 0.0,
        _ if x > 1.0 - 1e-12 => 1.0,
        _ => x,
    }
}

/// Integral of a linear width, and that of the width by the distance from `origin`.
fn moments([a, b]: [f64; 2], [p, q]: [f64; 2], origin: f64) -> [f64; 2] {
    let length = b - a;
    let total = (p + q) / 2.0 * length;
    [
        total,
        total * (a - origin) + length * length * (p + 2.0 * q) / 6.0,
    ]
}

impl Edge {
    /// ENG-E-0010 in words where nothing holds the load.
    fn carry(
        &self,
        share: &Share,
        force: Point,
        loads: &mut Vec<(MemberId, MemberLoad)>,
        nodes: &mut BTreeMap<u32, [f64; 6]>,
    ) -> Result<(), String> {
        let mut covered = share.range[0];
        let gap = |from: f64, to: f64| {
            // A panel slightly out of square leaves a trace on the edges along its span.
            to - from > TOLERANCE && share.width.iter().any(|w| *w > TOLERANCE)
        };
        for carrier in &self.carriers {
            let mut stretch = carrier.at;
            // The tolerance of the last node must not leave out the end of the edge.
            if share.range[1] - stretch[1] <= TOLERANCE {
                stretch[1] = stretch[1].max(share.range[1]);
            }
            let Some((range, _)) = clip(share, stretch) else {
                continue;
            };
            if gap(covered, range[0]) {
                break;
            }
            covered = range[1];
            match &carrier.kind {
                Kind::Side => {
                    let [a, b] = carrier.at;
                    let Some((range, width)) = clip(share, stretch) else {
                        continue;
                    };
                    let [total, first] = moments(range, width, a);
                    let far = first / (b - a);
                    for (node, part) in carrier.nodes.into_iter().zip([total - far, far]) {
                        let sum = nodes.entry(node).or_default();
                        for axis in 0..3 {
                            sum[axis] += part * force[axis];
                        }
                    }
                }
                Kind::Member {
                    id,
                    forward,
                    flexible,
                } => {
                    let [start, end] = *flexible;
                    // On a rigid arm the load goes to its node, with its moment.
                    for (node, at, arm) in [
                        (carrier.nodes[0], carrier.at[0], [stretch[0], start]),
                        (carrier.nodes[1], carrier.at[1], [end, stretch[1]]),
                    ] {
                        let Some((range, width)) = clip(share, arm) else {
                            continue;
                        };
                        let [total, first] = moments(range, width, at);
                        let sum = nodes.entry(node).or_default();
                        let arm = self.direction.map(|d| d * first);
                        for axis in 0..3 {
                            let (j, k) = ((axis + 1) % 3, (axis + 2) % 3);
                            sum[axis] += total * force[axis];
                            sum[3 + axis] += arm[j] * force[k] - arm[k] * force[j];
                        }
                    }
                    let inside = [start.max(stretch[0]), end.min(stretch[1])];
                    let Some((range, width)) = clip(share, inside) else {
                        continue;
                    };
                    let mut at = range.map(|s| snap((s - start) / (end - start)));
                    let mut q = width.map(|w| force.map(|f| f * w));
                    if !forward {
                        at = [1.0 - at[1], 1.0 - at[0]];
                        q.swap(0, 1);
                    }
                    let load =
                        if at == [0.0, 1.0] && (width[0] - width[1]).abs() <= 1e-12 * width[0] {
                            MemberLoad::Uniform {
                                force_per_length: q[0],
                                moment_per_length: [0.0; 3],
                            }
                        } else {
                            MemberLoad::Trapezoidal {
                                start: at[0],
                                end: at[1],
                                force_per_length_start: q[0],
                                force_per_length_end: q[1],
                            }
                        };
                    loads.push((*id, load));
                }
            }
        }
        if gap(covered, share.range[1]) {
            return Err(format!(
                "the edge {}-{} has no member or shell along all its loaded length; add it or change the span",
                self.ends[0], self.ends[1]
            ));
        }
        Ok(())
    }
}
