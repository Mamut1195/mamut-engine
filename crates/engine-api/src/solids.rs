//! `solids`: bodies of finite elements, for seepage, heat, and stresses on the same mesh.
//!
//! Here are the mesh, its places, and what the three problems share. [`seepage`], [`heat`], and
//! [`stress`] have the input of each one, and [`crate::run`] solves them with
//! [`engine_elements_solid`]. The method needs no structure.
pub(crate) mod heat;
pub(crate) mod seepage;
pub(crate) mod stress;

use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::retaining_walls::{invalid, missing};
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_elements_solid::{Block, Cell, Conductivity, Domain, Mesh, MeshCell};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Largest mesh, in nodes: the time and memory measured in `provenance/ENG-ELM-014.md`.
const MAX_PLANE_NODES: usize = 50_000;
/// The same in space, where each node costs much more.
const MAX_SPACE_NODES: usize = 16_000;
/// Distance to a line or a box, relative to the size of the body, at which a node is in it.
const NEAR: f64 = 1e-6;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    mesh: Object<MeshInput>,
    #[serde(default, deserialize_with = "optional")]
    pub seepage: Option<Object<seepage::Seepage>>,
    #[serde(default, deserialize_with = "optional")]
    pub heat: Option<Object<heat::Heat>>,
    #[serde(default, deserialize_with = "optional")]
    pub stress: Option<Object<stress::Stress>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MeshInput {
    domain: String,
    #[serde(default, deserialize_with = "optional")]
    thickness: Option<f64>,
    #[serde(default)]
    nodes: Vec<Vec<f64>>,
    #[serde(default)]
    cells: Vec<Object<Cells>>,
    #[serde(default)]
    blocks: Vec<Object<BlockInput>>,
    #[serde(default)]
    places: Vec<Object<Place>>,
}

/// Elements of one shape and one material.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cells {
    shape: String,
    #[serde(deserialize_with = "nonempty")]
    material: String,
    nodes: Vec<Vec<usize>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockInput {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    shape: String,
    #[serde(deserialize_with = "nonempty")]
    material: String,
    corners: Vec<Vec<f64>>,
    divisions: Vec<usize>,
}

/// Part of the mesh with a name.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    #[serde(default, deserialize_with = "optional")]
    nodes: Option<Vec<usize>>,
    #[serde(default, deserialize_with = "optional")]
    line: Option<[Vec<f64>; 2]>,
    #[serde(default, rename = "box", deserialize_with = "optional")]
    range: Option<[Vec<f64>; 2]>,
}

/// Element of the mesh and one of its faces.
pub(crate) type Face = (usize, usize);

/// Nodes of a place, and the faces of the outline that have all of theirs in it.
struct Found {
    nodes: Vec<usize>,
    faces: Vec<Face>,
}

/// The mesh with its places, ready for any of the problems.
pub(crate) struct Body {
    pub mesh: Mesh,
    /// The engine made the nodes, so the results must say where they are.
    pub generated: bool,
    /// Names of the materials, by the index that the mesh has.
    pub materials: Vec<String>,
    places: BTreeMap<String, Found>,
}

/// Numbers that must be as many as the axes of the mesh; the third one is zero in the plane.
pub(crate) fn vector(name: &str, values: &[f64], dim: usize) -> EResult<[f64; 3]> {
    if values.len() != dim {
        return Err(invalid(format!(
            "`{name}` needs {dim} numbers in this domain, not {}.",
            values.len()
        )));
    }
    Ok(std::array::from_fn(|k| {
        values.get(k).copied().unwrap_or(0.0)
    }))
}

/// From a point to a segment; its ends may be the same.
fn distance(x: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let along: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
    let size: f64 = along.iter().map(|v| v * v).sum();
    let t: f64 = (0..3).map(|k| (x[k] - a[k]) * along[k]).sum();
    let t = if size > 0.0 {
        (t / size).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let off: [f64; 3] = std::array::from_fn(|k| x[k] - a[k] - t * along[k]);
    math::hypot(math::hypot(off[0], off[1]), off[2])
}

fn shape(name: &str) -> EResult<Cell> {
    Ok(match name {
        "quad4" => Cell::Quad4,
        "quad8" => Cell::Quad8,
        "quad8_reduced" => Cell::Quad8Reduced,
        "tri6" => Cell::Tri6,
        "hex8" => Cell::Hex8,
        "tet10" => Cell::Tet10,
        other => {
            return Err(invalid(format!(
                "`shape` {other} is not quad4, quad8, quad8_reduced, tri6, hex8, or tet10."
            )))
        }
    })
}

impl MeshInput {
    fn domain(&self) -> EResult<Domain> {
        let thickness = self.thickness;
        match self.domain.as_str() {
            "plane_stress" => Ok(Domain::PlaneStress {
                thickness: thickness
                    .ok_or_else(|| missing("a mesh in plane_stress needs `thickness`."))?,
            }),
            // The usual slice of one meter.
            "plane_strain" => Ok(Domain::PlaneStrain {
                thickness: thickness.unwrap_or(1.0),
            }),
            "axisymmetric" | "solid" if thickness.is_some() => Err(invalid(
                "`thickness` is only for plane_stress and plane_strain.",
            )),
            "axisymmetric" => Ok(Domain::Axisymmetric),
            "solid" => Ok(Domain::Solid),
            other => Err(invalid(format!(
                "`domain` {other} is not plane_stress, plane_strain, axisymmetric, or solid."
            ))),
        }
    }

    /// Nodes that the mesh will have, or a few more.
    fn size(&self) -> usize {
        let blocks = self.blocks.iter().map(|b| b.0.count().0);
        blocks.fold(self.nodes.len(), usize::saturating_add)
    }

    fn build(&self) -> EResult<Body> {
        let domain = self.domain()?;
        let dim = domain.dim();
        if self.blocks.is_empty() == self.cells.is_empty()
            || self.nodes.is_empty() != self.cells.is_empty()
        {
            return Err(invalid("give `nodes` and `cells`, or only `blocks`."));
        }
        let most = if dim == 2 {
            MAX_PLANE_NODES
        } else {
            MAX_SPACE_NODES
        };
        if self.size() > most {
            return Err(invalid(format!(
                "about {} nodes, and the most is {most}: make larger elements.",
                self.size()
            )));
        }
        let mut materials: Vec<String> = Vec::new();
        let mut index = |name: &String| match materials.iter().position(|m| m == name) {
            Some(found) => found,
            None => {
                materials.push(name.clone());
                materials.len() - 1
            }
        };
        let mesh = if self.blocks.is_empty() {
            let nodes = self.nodes.iter().enumerate();
            let nodes = nodes.map(|(n, x)| {
                vector("nodes", x, dim).map_err(within(format!("node {n}, counted from 0")))
            });
            let nodes = nodes.collect::<EResult<_>>()?;
            let mut cells = Vec::new();
            for Object(group) in &self.cells {
                let (cell, material) = (shape(&group.shape)?, index(&group.material));
                cells.extend(group.nodes.iter().map(|nodes| MeshCell {
                    cell,
                    nodes: nodes.clone(),
                    material,
                }));
            }
            Mesh::new(domain, nodes, cells)?
        } else {
            unique("block", self.blocks.iter().map(|b| &b.0.id))?;
            let blocks = self.blocks.iter().map(|Object(block)| {
                let place = within(format!("block {}", block.id));
                let corners = block.corners.iter().map(|x| vector("corners", x, dim));
                Ok(Block {
                    cell: shape(&block.shape).map_err(&place)?,
                    material: index(&block.material),
                    corners: corners.collect::<EResult<_>>().map_err(&place)?,
                    divisions: block.divisions.clone(),
                })
            });
            Mesh::from_blocks(domain, &blocks.collect::<EResult<Vec<_>>>()?)?
        };
        unique("place", self.places.iter().map(|p| &p.0.id))?;
        let outline = mesh.boundary_faces();
        let mut places = BTreeMap::new();
        for Object(place) in &self.places {
            let found = place.find(&mesh, &outline);
            let found = found.map_err(within(format!("place {}", place.id)))?;
            places.insert(place.id.clone(), found);
        }
        Ok(Body {
            mesh,
            generated: !self.blocks.is_empty(),
            materials,
            places,
        })
    }
}

impl BlockInput {
    fn count(&self) -> (usize, usize) {
        let cell = shape(&self.shape).unwrap_or(Cell::Quad4);
        Block {
            cell,
            material: 0,
            corners: Vec::new(),
            divisions: self.divisions.clone(),
        }
        .count()
    }
}

impl Place {
    fn find(&self, mesh: &Mesh, outline: &[Face]) -> EResult<Found> {
        let dim = mesh.domain().dim();
        let nodes = mesh.nodes();
        let extent = |k: usize| {
            let values = nodes.iter().map(|x| x[k]);
            let (low, high) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
                (l.min(v), h.max(v))
            });
            high - low
        };
        let near = NEAR * (0..3).map(extent).fold(0.0, f64::max);
        let ends = |name: &str, ends: &[Vec<f64>; 2]| -> EResult<_> {
            Ok((vector(name, &ends[0], dim)?, vector(name, &ends[1], dim)?))
        };
        let found = match (&self.nodes, &self.line, &self.range) {
            (Some(given), None, None) => {
                if let Some(n) = given.iter().find(|&&n| n >= nodes.len()) {
                    return Err(invalid(format!(
                        "node {n} does not exist: they go from 0 to {}.",
                        nodes.len() - 1
                    )));
                }
                let mut given = given.clone();
                given.sort_unstable();
                given.dedup();
                given
            }
            (None, Some(line), None) => {
                let (a, b) = ends("line", line)?;
                if a == b {
                    return Err(invalid("both ends of `line` are the same point."));
                }
                // Between two nodes, a part of the side would be left out without notice.
                for end in [a, b].iter().filter(|_| dim == 2) {
                    let mut on_side = false;
                    for &(c, f) in outline {
                        let side = mesh.face_nodes(c, f)?;
                        on_side |= distance(*end, nodes[side[0]], nodes[side[1]]) <= near;
                    }
                    if on_side && !nodes.iter().any(|x| distance(*x, *end, *end) <= near) {
                        return Err(invalid(format!(
                            "its line ends at ({}, {}), between two nodes: move that end, or divide the mesh there.",
                            end[0], end[1]
                        )));
                    }
                }
                mesh.nodes_where(|x| distance(x, a, b) <= near)
            }
            (None, None, Some(range)) => {
                let (a, b) = ends("box", range)?;
                mesh.nodes_where(|x| {
                    (0..3).all(|k| (a[k].min(b[k]) - near..=a[k].max(b[k]) + near).contains(&x[k]))
                })
            }
            _ => return Err(invalid("give one of `nodes`, `line`, or `box`.")),
        };
        if found.is_empty() {
            return Err(invalid("no node of the mesh is there."));
        }
        let inside = |&(c, f): &Face| {
            let face = mesh.face_nodes(c, f)?;
            Ok(face.iter().all(|n| found.binary_search(n).is_ok()))
        };
        let mut faces = Vec::new();
        for face in outline {
            if inside(face)? {
                faces.push(*face);
            }
        }
        Ok(Found {
            nodes: found,
            faces,
        })
    }
}

impl Body {
    fn place(&self, id: &str) -> EResult<&Found> {
        let found = self.places.get(id);
        found.ok_or_else(|| missing(format!("place {id} is missing in `mesh.places`.")))
    }
    pub fn nodes(&self, place: &str) -> EResult<&[usize]> {
        Ok(&self.place(place)?.nodes)
    }
    /// Faces of a place on the outline of the body, if it has some.
    pub fn some_faces(&self, place: &str) -> EResult<&[Face]> {
        Ok(&self.place(place)?.faces)
    }
    /// The same, when something acts on them.
    pub fn faces(&self, place: &str) -> EResult<&[Face]> {
        let faces = self.some_faces(place)?;
        if faces.is_empty() {
            return Err(invalid(format!(
                "place {place} has no whole side of an element on the outline of the mesh, and this acts on sides."
            )));
        }
        Ok(faces)
    }
    /// One thing for each material of the mesh, in its order.
    pub fn per_material<T, B>(
        &self,
        list: &[Object<T>],
        name: fn(&T) -> &String,
        build: impl Fn(&T) -> EResult<B>,
    ) -> EResult<Vec<B>> {
        unique("material", list.iter().map(|m| name(&m.0)))?;
        let each = self.materials.iter().map(|id| {
            let found = list.iter().find(|m| name(&m.0) == id);
            let Object(found) = found
                .ok_or_else(|| missing(format!("material {id} of the mesh has no data here.")))?;
            build(found).map_err(within(format!("material {id}")))
        });
        each.collect()
    }
    pub fn dim(&self) -> usize {
        self.mesh.domain().dim()
    }
}

/// Conductivity of the water or of the heat, equal or not in every direction.
pub(crate) struct Directions<'a> {
    pub conductivity: Option<f64>,
    pub conductivities: Option<&'a Vec<f64>>,
    pub axis: Option<&'a Vec<f64>>,
    pub in_plane: Option<&'a Vec<f64>>,
}

/// Two directions that place the axes of a material; X and Y unless given.
pub(crate) fn axes(
    axis: Option<&Vec<f64>>,
    in_plane: Option<&Vec<f64>>,
    dim: usize,
) -> EResult<[[f64; 3]; 2]> {
    let (given, second) = (
        axis.map(|a| vector("axis", a, dim)).transpose()?,
        in_plane.map(|a| vector("in_plane", a, dim)).transpose()?,
    );
    match (given, second) {
        (None, None) => Ok([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
        // In the plane the second axis is at a right angle.
        (Some(a), None) if dim == 2 => Ok([a, [-a[1], a[0], 0.0]]),
        (Some(a), Some(b)) => Ok([a, b]),
        _ => Err(missing(
            "it needs both `axis` and `in_plane`; in two dimensions, `axis` alone.",
        )),
    }
}

impl Directions<'_> {
    pub fn build(&self, dim: usize) -> EResult<Conductivity> {
        match (self.conductivity, self.conductivities) {
            (Some(k), None) if self.axis.is_none() && self.in_plane.is_none() => {
                Conductivity::isotropic(k)
            }
            (None, Some(k)) => {
                let k = vector("conductivities", k, dim)?;
                // Nothing flows out of the plane.
                let k = if dim == 2 { [k[0], k[1], k[0]] } else { k };
                let [axis, in_plane] = axes(self.axis, self.in_plane, dim)?;
                Conductivity::principal(k, axis, in_plane)
            }
            _ => Err(invalid(
                "give `conductivity`, or `conductivities` with their `axis`.",
            )),
        }
    }
}

impl Options {
    pub fn body(&self) -> EResult<Body> {
        self.mesh.0.build().map_err(within("mesh".into()))
    }

    /// Rows that the results will have, for the limit on their memory. Each one stands for the
    /// displacements and the stress of a node.
    pub fn rows(&self) -> usize {
        let Object(mesh) = &self.mesh;
        let nodes = mesh.size();
        let cells = mesh.cells.iter().map(|c| c.0.nodes.len());
        let cells = cells.chain(mesh.blocks.iter().map(|b| b.0.count().1));
        // Up to nine points in the plane, and eight in a hexahedron.
        let points = cells.fold(0, usize::saturating_add).saturating_mul(9);
        let results = |shown: bool, each: usize, times: usize| {
            let points = if shown { points } else { 0 };
            each.saturating_add(points).saturating_mul(times)
        };
        let flows = self
            .seepage
            .as_ref()
            .map_or(0, |Object(s)| results(s.points, nodes / 4, s.flows.len()));
        let heat = self
            .heat
            .as_ref()
            .map_or(0, |Object(h)| results(h.points, nodes / 8, h.states()));
        let stress = self.stress.as_ref().map_or(0, |Object(s)| {
            let reductions = nodes.saturating_mul(s.strength_reductions.len());
            results(s.points, nodes, s.stages.len()).saturating_add(reductions)
        });
        flows.saturating_add(heat).saturating_add(stress)
    }

    fn check(&self) -> EResult<()> {
        if self.seepage.is_none() && self.heat.is_none() && self.stress.is_none() {
            return Err(invalid("give `seepage`, `heat`, `stress`, or several."));
        }
        let body = self.body()?;
        if let Some(Object(seepage)) = &self.seepage {
            seepage.check(&body).map_err(within("seepage".into()))?;
        }
        if let Some(Object(heat)) = &self.heat {
            heat.check(&body).map_err(within("heat".into()))?;
        }
        if let Some(Object(stress)) = &self.stress {
            stress.check(&body, self).map_err(within("stress".into()))?;
        }
        Ok(())
    }
}

/// Value that changes in time, straight between points and constant outside them.
pub(crate) enum Curve {
    Constant(f64),
    History(Vec<[f64; 2]>),
}

impl Curve {
    /// From a value or its history; `name` is the field of the value.
    pub fn new(name: &str, value: Option<f64>, history: Option<&Vec<[f64; 2]>>) -> EResult<Self> {
        match (value, history) {
            (Some(value), None) => Ok(Self::Constant(value)),
            (None, Some(points)) => {
                if points.is_empty() || points.windows(2).any(|w| w[1][0] <= w[0][0]) {
                    return Err(invalid(
                        "`history` needs points `[time, value]` with increasing times.",
                    ));
                }
                Ok(Self::History(points.clone()))
            }
            _ => Err(invalid(format!(
                "give `{name}` or `history`, and not both."
            ))),
        }
    }
    pub fn at(&self, time: f64) -> f64 {
        match self {
            Self::Constant(value) => *value,
            Self::History(points) => {
                let k = points.partition_point(|p| p[0] <= time);
                if k == 0 {
                    return points[0][1];
                }
                let [t0, v0] = points[k - 1];
                points
                    .get(k)
                    .map_or(v0, |[t1, v1]| v0 + (v1 - v0) * (time - t0) / (t1 - t0))
            }
        }
    }
    pub fn is_constant(&self) -> bool {
        matches!(self, Self::Constant(_))
    }
}

pub(crate) fn validate(e: &Execution) -> Result<(), EngineError> {
    let Some(Analysis::Solids {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    e.without_structure("solids")?;
    options.check().map_err(within("solids".into()))
}
