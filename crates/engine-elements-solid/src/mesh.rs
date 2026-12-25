//! Nodes and elements of a body.
use crate::cell::Cell;
use crate::element::face_nodes;
use crate::geometry;
use crate::{invalid, Domain};
use engine_core::{EResult, Real};
use std::collections::BTreeMap;

/// One element of a mesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshCell {
    /// Shape.
    pub cell: Cell,
    /// Indices into [`Mesh::nodes`], in the order of [`Cell`].
    pub nodes: Vec<usize>,
    /// Index into the list of materials of the problem.
    pub material: usize,
}

/// Checked mesh, shared by the solid and scalar problems.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    domain: Domain,
    nodes: Vec<[Real; 3]>,
    cells: Vec<MeshCell>,
}

impl Mesh {
    /// Checks every node and element. ENG-E-0010 for an index out of range, a repeated or
    /// loose node, or a folded element, naming it.
    pub fn new(domain: Domain, nodes: Vec<[Real; 3]>, cells: Vec<MeshCell>) -> EResult<Self> {
        if cells.is_empty() {
            return Err(invalid("The mesh has no elements."));
        }
        let mesh = Self {
            domain,
            nodes,
            cells,
        };
        let mut used = vec![false; mesh.nodes.len()];
        for (i, cell) in mesh.cells.iter().enumerate() {
            let check = || -> EResult<()> {
                for (k, &n) in cell.nodes.iter().enumerate() {
                    if n >= mesh.nodes.len() {
                        return Err(invalid(format!("Node {n} does not exist.")));
                    }
                    if cell.nodes[..k].contains(&n) {
                        return Err(invalid(format!("Node {n} is repeated.")));
                    }
                }
                let coords = mesh.coords(i);
                geometry::check(cell.cell, domain, &coords)?;
                geometry::points(cell.cell, domain, &coords, &cell.cell.full_rule())?;
                Ok(())
            };
            check().map_err(|mut e| {
                e.message = format!("Element {i}: {}", e.message);
                e
            })?;
            cell.nodes.iter().for_each(|&n| used[n] = true);
        }
        if let Some(loose) = used.iter().position(|u| !u) {
            return Err(invalid(format!(
                "Node {loose} belongs to no element: remove it."
            )));
        }
        Ok(mesh)
    }
    /// What the mesh stands for.
    pub fn domain(&self) -> Domain {
        self.domain
    }
    /// Coordinates, m.
    pub fn nodes(&self) -> &[[Real; 3]] {
        &self.nodes
    }
    /// Elements.
    pub fn cells(&self) -> &[MeshCell] {
        &self.cells
    }
    /// Coordinates of the nodes of an element.
    pub(crate) fn coords(&self, cell: usize) -> Vec<[Real; 3]> {
        self.cells[cell]
            .nodes
            .iter()
            .map(|&n| self.nodes[n])
            .collect()
    }
    /// Values of the nodes of an element, from one per node of the mesh.
    pub(crate) fn gather<T: Copy>(&self, cell: usize, values: &[T]) -> Vec<T> {
        self.cells[cell].nodes.iter().map(|&n| values[n]).collect()
    }
    /// Nodes of a face of an element, in the order of [`Cell::faces`].
    /// ENG-E-0010 if either does not exist.
    pub fn face_nodes(&self, cell: usize, face: usize) -> EResult<Vec<usize>> {
        let c = self.cells.get(cell).ok_or_else(|| {
            invalid(format!(
                "Element {cell} does not exist: the mesh has {}.",
                self.cells.len()
            ))
        })?;
        Ok(face_nodes(c.cell, face)?
            .iter()
            .map(|&n| c.nodes[n])
            .collect())
    }
    /// Every face of the mesh by its nodes, sorted, with the `(element, face)` that have it.
    pub(crate) fn shared_faces(&self) -> BTreeMap<Vec<usize>, Vec<(usize, usize)>> {
        let mut found: BTreeMap<Vec<usize>, Vec<(usize, usize)>> = BTreeMap::new();
        for (c, cell) in self.cells.iter().enumerate() {
            for (f, face) in cell.cell.faces().iter().enumerate() {
                let mut key: Vec<usize> = face.iter().map(|&n| cell.nodes[n]).collect();
                key.sort_unstable();
                found.entry(key).or_default().push((c, f));
            }
        }
        found
    }
    /// Faces that belong to one element only, as `(element, face)`: the outline of the
    /// body, holes included.
    pub fn boundary_faces(&self) -> Vec<(usize, usize)> {
        let owners = self.shared_faces().into_values();
        let mut faces: Vec<_> = owners.filter(|f| f.len() == 1).map(|f| f[0]).collect();
        faces.sort_unstable();
        faces
    }
    /// Nodes for which `inside` holds, in increasing order.
    pub fn nodes_where(&self, inside: impl Fn([Real; 3]) -> bool) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|&n| inside(self.nodes[n]))
            .collect()
    }
    /// Outer faces whose nodes all satisfy `inside`, as `(element, face)`.
    pub fn faces_where(&self, inside: impl Fn([Real; 3]) -> bool) -> Vec<(usize, usize)> {
        self.boundary_faces()
            .into_iter()
            .filter(|&(c, f)| {
                self.cells[c].cell.faces()[f]
                    .iter()
                    .all(|&n| inside(self.nodes[self.cells[c].nodes[n]]))
            })
            .collect()
    }
}
