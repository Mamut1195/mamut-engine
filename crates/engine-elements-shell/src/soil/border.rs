//! Border of a mesh of slabs.
use crate::geometry::{cross, dot, norm};
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};
use std::collections::BTreeMap;

/// Side of an element that no other one shares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorderSide {
    /// Index of the element.
    pub slab: usize,
    /// Side of it, from the node `side` to the next one, counted from zero.
    pub side: usize,
    /// Its two nodes, with the slab on the left when the normal points at the viewer.
    pub nodes: [usize; 2],
}

/// Node where the border changes direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    /// The node.
    pub node: usize,
    /// Angle that the border turns, rad: positive at a convex corner, negative at a concave
    /// one.
    pub turn: Real,
    /// Mean normal of the two elements whose sides meet there, not of unit length.
    pub normal: [Real; 3],
}

/// Border of a mesh, for [`SoilEdge`](super::SoilEdge) and [`SoilCorner`](super::SoilCorner).
#[derive(Clone, Debug, PartialEq)]
pub struct Border {
    /// Sides, in the order of the elements.
    pub sides: Vec<BorderSide>,
    /// Corners, in the order of the nodes. A turn below 1e-6 rad is not a corner.
    pub corners: Vec<Corner>,
}

/// Finds the border of a mesh of slabs: `slabs` lists the nodes of each element, three or
/// four, as indices of `nodes`. Openings have a border too.
///
/// # Errors
/// `ENG-E-0008` for coordinates that are not finite. `ENG-E-0010` for elements without three
/// or four nodes, nodes that do not exist, neighbours whose normals look to opposite sides,
/// sides shared by more than two elements, or a border that touches itself at a node.
pub fn border(nodes: &[[Real; 3]], slabs: &[Vec<usize>]) -> EResult<Border> {
    finite(nodes.as_flattened())?;
    // Each side as its element goes along it.
    let mut going: BTreeMap<[usize; 2], (usize, usize)> = BTreeMap::new();
    let mut normals = Vec::with_capacity(slabs.len());
    for (slab, list) in slabs.iter().enumerate() {
        if !(3..=4).contains(&list.len()) || list.iter().any(|n| *n >= nodes.len()) {
            return Err(invalid(&format!(
                "Soil: the slab {slab} needs three or four nodes that exist."
            )));
        }
        let at = |i: usize| nodes[list[i]];
        let between = |a: [Real; 3], b: [Real; 3]| std::array::from_fn(|i| b[i] - a[i]);
        normals.push(cross(
            between(at(0), at(2)),
            between(at(1), at(list.len() - 1)),
        ));
        for side in 0..list.len() {
            let ends = [list[side], list[(side + 1) % list.len()]];
            if going.insert(ends, (slab, side)).is_some() {
                return Err(invalid(&format!(
                    "Soil: two slabs go along the side of nodes {} and {} in the same direction; \
                     list the nodes of all of them turning the same way.",
                    ends[0], ends[1]
                )));
            }
        }
    }
    let mut sides = Vec::new();
    let mut leaving: BTreeMap<usize, BorderSide> = BTreeMap::new();
    for (nodes, (slab, side)) in &going {
        if going.contains_key(&[nodes[1], nodes[0]]) {
            continue;
        }
        let side = BorderSide {
            slab: *slab,
            side: *side,
            nodes: *nodes,
        };
        sides.push(side);
        if leaving.insert(nodes[0], side).is_some() {
            return Err(invalid(&format!(
                "Soil: the border of the slabs touches itself at the node {}; join or separate \
                 the slabs there.",
                nodes[0]
            )));
        }
    }
    let mut corners = Vec::new();
    for arriving in &sides {
        let node = arriving.nodes[1];
        // The border is closed: as many sides arrive at a node as leave it.
        let Some(next) = leaving.get(&node) else {
            continue;
        };
        let along = |side: &BorderSide| -> [Real; 3] {
            std::array::from_fn(|i| nodes[side.nodes[1]][i] - nodes[side.nodes[0]][i])
        };
        let (a, b) = (along(arriving), along(next));
        let normal: [Real; 3] =
            std::array::from_fn(|i| normals[arriving.slab][i] + normals[next.slab][i]);
        let size = norm(normal);
        if size == 0.0 || norm(a) == 0.0 || norm(b) == 0.0 {
            return Err(invalid(&format!(
                "Soil: the slabs around the node {node} enclose no area."
            )));
        }
        let turn = math::atan2(dot(cross(a, b), normal) / size, dot(a, b));
        if turn.abs() > 1e-6 {
            corners.push(Corner { node, turn, normal });
        }
    }
    sides.sort_by_key(|s| (s.slab, s.side));
    corners.sort_by_key(|c| c.node);
    Ok(Border { sides, corners })
}
