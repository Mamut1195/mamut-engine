//! Meshes of straight blocks, each one divided into equal parts.
use crate::cell::Cell;
use crate::geometry;
use crate::mesh::{Mesh, MeshCell};
use crate::{finite, invalid, Domain};
use engine_core::math;
use engine_core::{EResult, Real};
use std::collections::BTreeMap;

/// Distance, relative to the shortest side of an element, at which two nodes are the same.
const SAME: Real = 1e-6;

/// Quadrilateral or hexahedron with straight edges, divided into elements.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// Shape of its elements: [`Cell::Quad4`], [`Cell::Quad8`], [`Cell::Quad8Reduced`], or
    /// [`Cell::Hex8`].
    pub cell: Cell,
    /// Index into the list of materials of the problem.
    pub material: usize,
    /// Four corners counterclockwise, or eight in the order of [`Cell::Hex8`], m.
    pub corners: Vec<[Real; 3]>,
    /// Elements from the first corner to the second, from the second to the third, and in
    /// three dimensions from the first to the fifth.
    pub divisions: Vec<usize>,
}

impl Block {
    fn check(&self) -> EResult<()> {
        let (corners, dim) = match self.cell {
            Cell::Quad4 | Cell::Quad8 | Cell::Quad8Reduced => (4, 2),
            Cell::Hex8 => (8, 3),
            Cell::Tri6 | Cell::Tet10 => {
                return Err(invalid(
                    "A block is divided into quadrilaterals or hexahedra: triangles and tetrahedra need a mesh of nodes and elements.",
                ))
            }
        };
        if self.corners.len() != corners || self.divisions.len() != dim {
            return Err(invalid(format!(
                "It needs {corners} corners and {dim} divisions, not {} and {}.",
                self.corners.len(),
                self.divisions.len()
            )));
        }
        finite(self.corners.as_flattened(), "Corners")?;
        if self.divisions.contains(&0) {
            return Err(invalid("Every division must be 1 or more."));
        }
        Ok(())
    }
    /// Upper bound of the nodes and elements that it adds, without making them.
    pub fn count(&self) -> (usize, usize) {
        let product = |more: usize| {
            self.divisions
                .iter()
                .fold(1, |n: usize, d| n.saturating_mul(d.saturating_add(more)))
        };
        let (corners, cells) = (product(1), product(0));
        match self.cell {
            Cell::Quad8 | Cell::Quad8Reduced => {
                // One more node in the middle of each side.
                (corners.saturating_add(corners.saturating_mul(2)), cells)
            }
            _ => (corners, cells),
        }
    }
    /// Point at fractions of the block along its divisions.
    fn at(&self, [r, s, t]: [Real; 3]) -> [Real; 3] {
        let plane = [(1.0 - r) * (1.0 - s), r * (1.0 - s), r * s, (1.0 - r) * s];
        std::array::from_fn(|k| {
            let layer = |first: usize| -> Real {
                (0..4).map(|i| plane[i] * self.corners[first + i][k]).sum()
            };
            if self.corners.len() == 4 {
                layer(0)
            } else {
                (1.0 - t) * layer(0) + t * layer(4)
            }
        })
    }
    /// Places of the nodes of an element in half divisions from its first corner.
    fn places(&self) -> &'static [[usize; 3]] {
        const HEX: [[usize; 3]; 8] = [
            [0, 0, 0],
            [2, 0, 0],
            [2, 2, 0],
            [0, 2, 0],
            [0, 0, 2],
            [2, 0, 2],
            [2, 2, 2],
            [0, 2, 2],
        ];
        const QUAD: [[usize; 3]; 8] = [
            [0, 0, 0],
            [2, 0, 0],
            [2, 2, 0],
            [0, 2, 0],
            [1, 0, 0],
            [2, 1, 0],
            [1, 2, 0],
            [0, 1, 0],
        ];
        match self.cell {
            Cell::Hex8 => &HEX,
            Cell::Quad4 => &QUAD[..4],
            _ => &QUAD,
        }
    }
}

/// Nodes found so far, by the box of a fine grid in which they are.
struct Nodes {
    tolerance: Real,
    found: Vec<[Real; 3]>,
    boxes: BTreeMap<[i64; 3], usize>,
}

impl Nodes {
    fn index(&mut self, x: [Real; 3]) -> usize {
        // Much smaller than an element, so a box has one node at most, and much larger than
        // the tolerance, so a node is seldom near another box.
        let size = 1e3 * self.tolerance;
        let in_box = |x: [Real; 3], shift: Real| x.map(|v| ((v + shift) / size).floor() as i64);
        let (low, high) = (in_box(x, -self.tolerance), in_box(x, self.tolerance));
        for i in low[0]..=high[0] {
            for j in low[1]..=high[1] {
                for k in low[2]..=high[2] {
                    if let Some(&n) = self.boxes.get(&[i, j, k]) {
                        if distance(self.found[n], x) <= self.tolerance {
                            return n;
                        }
                    }
                }
            }
        }
        let n = self.found.len();
        self.found.push(x);
        self.boxes.insert(in_box(x, 0.0), n);
        n
    }
}

fn minus(a: [Real; 3], b: [Real; 3]) -> [Real; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn length(v: [Real; 3]) -> Real {
    math::hypot(math::hypot(v[0], v[1]), v[2])
}
fn distance(a: [Real; 3], b: [Real; 3]) -> Real {
    length(minus(a, b))
}
fn inner(a: [Real; 3], b: [Real; 3]) -> Real {
    (0..3).map(|k| a[k] * b[k]).sum()
}

impl Mesh {
    /// Mesh of blocks that touch along whole sides with the same divisions: they share the
    /// nodes there. Nodes and elements go block after block, along the first division, then the
    /// second.
    /// ENG-E-0010 naming the block, counted from zero, or the place where two blocks overlap
    /// or touch with different divisions.
    pub fn from_blocks(domain: Domain, blocks: &[Block]) -> EResult<Self> {
        let mut side = Real::INFINITY;
        for (b, block) in blocks.iter().enumerate() {
            let shape = || {
                block.check()?;
                if block.cell.dim() != domain.dim() {
                    return Err(invalid("The shape of its elements is not of this domain."));
                }
                // The whole block as one element.
                let whole: Vec<_> = block
                    .places()
                    .iter()
                    .map(|p| block.at(p.map(|v| v as Real / 2.0)))
                    .collect();
                geometry::check(block.cell, domain, &whole)?;
                geometry::points(block.cell, domain, &whole, &block.cell.full_rule())
            };
            shape().map_err(|e| in_block(b, e))?;
            for &(i, j, _) in &block.cell.edges().collect::<Vec<_>>() {
                let axis = match (i.min(j), i.max(j)) {
                    (0, 1) | (2, 3) | (4, 5) | (6, 7) => 0,
                    (a, c) if c == a + 4 => 2,
                    _ => 1,
                };
                let whole = distance(block.corners[i], block.corners[j]);
                side = side.min(whole / block.divisions[axis] as Real);
            }
        }
        if blocks.is_empty() || side <= 0.0 {
            return Err(invalid(
                "Blocks: give one or more, with sides longer than zero.",
            ));
        }
        let mut nodes = Nodes {
            tolerance: SAME * side,
            found: Vec::new(),
            boxes: BTreeMap::new(),
        };
        let mut cells = Vec::new();
        for block in blocks {
            let divisions: [usize; 3] =
                std::array::from_fn(|k| block.divisions.get(k).copied().unwrap_or(0));
            // Nodes by rows, at half divisions from the first corner.
            let row = 2 * divisions[0] + 1;
            let layer = row * (2 * divisions[1] + 1);
            let place = |[i, j, k]: [usize; 3]| i + row * j + layer * k;
            let mut indices = vec![usize::MAX; layer * (2 * divisions[2] + 1)];
            let middles = usize::from(block.places().len() == 8 && block.cell != Cell::Hex8);
            for k in (0..=2 * divisions[2]).step_by(2) {
                for j in 0..=2 * divisions[1] {
                    for i in 0..=2 * divisions[0] {
                        if i % 2 + j % 2 <= middles {
                            let at = [i, j, k];
                            let x = block.at(std::array::from_fn(|a| {
                                at[a] as Real / (2 * divisions[a]).max(1) as Real
                            }));
                            indices[place(at)] = nodes.index(x);
                        }
                    }
                }
            }
            for k in 0..divisions[2].max(1) {
                for j in 0..divisions[1] {
                    for i in 0..divisions[0] {
                        let first = [2 * i, 2 * j, 2 * k];
                        let own = block.places().iter();
                        let own =
                            own.map(|p| indices[place(std::array::from_fn(|a| first[a] + p[a]))]);
                        cells.push(MeshCell {
                            cell: block.cell,
                            nodes: own.collect(),
                            material: block.material,
                        });
                    }
                }
            }
        }
        let tolerance = nodes.tolerance;
        let mesh = Self::new(domain, nodes.found, cells)?;
        mesh.check_joints(tolerance)?;
        Ok(mesh)
    }

    /// ENG-E-0010 if a face belongs to more than two elements, or if a node of the outline
    /// lies on a face of the outline that does not have it.
    fn check_joints(&self, tolerance: Real) -> EResult<()> {
        let place = |n: usize| {
            let x = &self.nodes()[n][..self.domain().dim()];
            let x: Vec<String> = x.iter().map(|v| format!("{v}")).collect();
            x.join(", ")
        };
        let mut faces = Vec::new();
        for (face, owners) in self.shared_faces() {
            match owners.len() {
                1 => faces.push(self.face_nodes(owners[0].0, owners[0].1)?),
                2 => {}
                _ => {
                    return Err(invalid(format!(
                        "Blocks: two of them overlap at ({}).",
                        place(face[0])
                    )))
                }
            }
        }
        let mut outline: Vec<usize> = faces.iter().flatten().copied().collect();
        outline.sort_unstable();
        outline.dedup();
        // Only the nodes in the range of a face along the longest axis are compared.
        let range = |k: usize| {
            let values = outline.iter().map(|&n| self.nodes()[n][k]);
            let (low, high) = values.fold((Real::INFINITY, Real::NEG_INFINITY), |(l, h), v| {
                (l.min(v), h.max(v))
            });
            high - low
        };
        let axis = (0..3).fold(0, |a, k| if range(k) > range(a) { k } else { a });
        let along = |n: usize| self.nodes()[n][axis];
        outline.sort_by(|&a, &b| along(a).total_cmp(&along(b)));
        for face in &faces {
            let low = face
                .iter()
                .map(|&n| along(n))
                .fold(Real::INFINITY, Real::min);
            let high = face
                .iter()
                .map(|&n| along(n))
                .fold(Real::NEG_INFINITY, Real::max);
            let start = outline.partition_point(|&n| along(n) < low - tolerance);
            for &n in outline[start..]
                .iter()
                .take_while(|&&n| along(n) <= high + tolerance)
            {
                if !face.contains(&n) && self.touches(face, n, tolerance) {
                    return Err(invalid(format!(
                        "Blocks: two of them touch at ({}) with different divisions; give the same ones along the whole side that they share.",
                        place(n)
                    )));
                }
            }
        }
        Ok(())
    }

    /// Whether a node lies on a face of straight edges.
    fn touches(&self, face: &[usize], node: usize, tolerance: Real) -> bool {
        let x = |n: usize| self.nodes()[n];
        let point = x(node);
        if self.domain().dim() == 2 {
            let (a, along) = (x(face[0]), minus(x(face[1]), x(face[0])));
            let t = (inner(minus(point, a), along) / inner(along, along)).clamp(0.0, 1.0);
            return distance(point, std::array::from_fn(|k| a[k] + t * along[k])) <= tolerance;
        }
        [[0, 1, 2], [0, 2, 3]].iter().any(|t| {
            let a = x(face[t[0]]);
            let (u, v, p) = (
                minus(x(face[t[1]]), a),
                minus(x(face[t[2]]), a),
                minus(point, a),
            );
            let (uu, uv, vv) = (inner(u, u), inner(u, v), inner(v, v));
            let (pu, pv) = (inner(p, u), inner(p, v));
            let size = uu * vv - uv * uv;
            let (r, s) = ((vv * pu - uv * pv) / size, (uu * pv - uv * pu) / size);
            let off = length(std::array::from_fn(|k| p[k] - r * u[k] - s * v[k]));
            r >= -SAME && s >= -SAME && r + s <= 1.0 + SAME && off <= tolerance
        })
    }
}

fn in_block(b: usize, mut e: engine_core::EngineError) -> engine_core::EngineError {
    e.message = format!("Block {b}: {}", e.message);
    e
}
