//! `raft`: walls and slabs of the model on layered ground. Input, cells, and reference springs.
//!
//! Each shell of the raft is a cell that presses the ground evenly. The structure is solved on
//! reference springs, and [`crate::run`] finds the pressures with [`engine_geo::raft`].
use crate::analysis_input::Analysis;
use crate::foundations::{soil_layers, Layer, Profile};
use crate::input::{Execution, Object};
use crate::shell_beds::Ground;
use crate::shell_sections::{Body, Ready};
use crate::shells::Input as Shell;
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_elements_shell::soil::{Contact, Face, Soil, SoilBed, Spread};
use engine_geo::settlement::{self, Footing, SoilLayer};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Greatest distance of a node from where the raft needs it, over the size of its shell.
const STRAIGHT: f64 = 1e-6;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    /// Rectangles of one or several slabs at the same level.
    pub shells: Vec<u32>,
    /// From the base down; under the last one nothing deforms.
    layers: Vec<Object<Layer>>,
    /// Effective vertical stress at the base before building, Pa.
    #[serde(default)]
    overburden: f64,
    /// Shear stress per sliding, N/m³.
    #[serde(default)]
    friction: f64,
}

impl Options {
    pub fn profile(&self) -> Profile<'_> {
        Profile {
            overburden: self.overburden,
            layers: &self.layers,
        }
    }

    /// Whether the ground lets the raft slide.
    pub fn is_smooth(&self) -> bool {
        self.friction == 0.0
    }

    pub fn layers(&self) -> EResult<Vec<SoilLayer>> {
        soil_layers(&self.layers)
    }
}

fn invalid(text: impl std::fmt::Display) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Raft: {text}"))
}

fn options(e: &Execution) -> Option<&Options> {
    match e.analyses.first() {
        Some(Analysis::Raft { options }) => Some(&options.0),
        _ => None,
    }
}

/// The shells of a raft as cells of the ground.
pub(crate) struct Raft<'a> {
    /// In the order of the input.
    shells: Vec<&'a Shell>,
    /// In horizontal axes along the sides of the first shell.
    pub cells: Vec<Footing>,
    /// Of the reference springs, N/m³.
    pub modulus: f64,
    /// Whether the normal of each shell looks up.
    up: Vec<bool>,
}

impl<'a> Raft<'a> {
    pub fn new(e: &'a Execution, o: &Options) -> EResult<Self> {
        if o.shells.is_empty() {
            return Err(invalid("list its `shells`."));
        }
        if o.shells.len() > crate::limits::MAX_RAFT_SHELLS {
            return Err(invalid(format!(
                "it has {} shells, and the most is {}; use larger ones.",
                o.shells.len(),
                crate::limits::MAX_RAFT_SHELLS
            )));
        }
        for (name, value) in [("overburden", o.overburden), ("friction", o.friction)] {
            if value < 0.0 {
                return Err(invalid(format!("`{name}` cannot be negative.")));
            }
        }
        let all: BTreeMap<_, _> = e.shells.iter().map(|s| (s.id, s)).collect();
        let nodes = e.model.nodes.iter();
        let points: BTreeMap<_, _> = nodes.map(|n| (n.id.0, n.coordinates)).collect();
        let mut seen = BTreeSet::new();
        let mut raft = Self {
            shells: Vec::with_capacity(o.shells.len()),
            cells: Vec::with_capacity(o.shells.len()),
            modulus: 0.0,
            up: Vec::with_capacity(o.shells.len()),
        };
        // Direction of the first side, and level of the first node.
        let mut frame: Option<([f64; 2], f64)> = None;
        for id in &o.shells {
            let missing =
                |what: String| EngineError::new("ENG-E-0003", format!("Raft: {what} is missing."));
            let shell = *all.get(id).ok_or_else(|| missing(format!("shell {id}")))?;
            if !seen.insert(*id) {
                return Err(invalid(format!("shell {id} is twice in `shells`.")));
            }
            let &[a, b, c, d] = shell.nodes.as_slice() else {
                return Err(invalid(format!(
                    "shell {id} has {} nodes; the shells on layered ground must be rectangles of \
                     four nodes.",
                    shell.nodes.len()
                )));
            };
            let mut corners = [[0.0; 3]; 4];
            for (corner, node) in corners.iter_mut().zip([a, b, c, d]) {
                let point = points.get(&node);
                *corner = *point.ok_or_else(|| missing(format!("node {node}")))?;
            }
            let side = [0, 1].map(|k| corners[1][k] - corners[0][k]);
            let length = math::hypot(side[0], side[1]);
            if length == 0.0 {
                return Err(invalid(format!(
                    "shell {id} is not horizontal: nodes {a} and {b} are on one vertical line."
                )));
            }
            let (along, level) =
                *frame.get_or_insert_with(|| (straight(side.map(|v| v / length)), corners[0][2]));
            let local =
                corners.map(|[x, y, _]| [x * along[0] + y * along[1], y * along[0] - x * along[1]]);
            let range = |k: usize| {
                let values = local.map(|p| p[k]);
                let least = values.into_iter().fold(f64::INFINITY, f64::min);
                (least, values.into_iter().fold(f64::NEG_INFINITY, f64::max))
            };
            let ((x1, x2), (y1, y2)) = (range(0), range(1));
            let slack = STRAIGHT * (x2 - x1).max(y2 - y1);
            for (corner, node) in corners.iter().zip(&shell.nodes) {
                if (corner[2] - level).abs() > slack {
                    return Err(invalid(format!(
                        "node {node} of shell {id} is at Z = {} m, and node {} of shell {} is at \
                         {level} m; all the shells must be at the same level.",
                        corner[2],
                        raft_first(&raft, shell).nodes[0],
                        raft_first(&raft, shell).id
                    )));
                }
            }
            for (i, node) in shell.nodes.iter().enumerate() {
                let ([x, y], [u, v]) = (local[i], local[(i + 1) % 4]);
                let off = |value: f64, low: f64, high: f64| {
                    (value - low).abs().min((value - high).abs()) > slack
                };
                let next = shell.nodes[(i + 1) % 4];
                // Each side goes along one axis, from end to end.
                let across = ((u - x).abs() - (x2 - x1)).abs() <= slack && (v - y).abs() <= slack;
                let up = ((v - y).abs() - (y2 - y1)).abs() <= slack && (u - x).abs() <= slack;
                if off(x, x1, x2) || off(y, y1, y2) || !(across || up) {
                    let along = match raft.shells.first() {
                        Some(first) => format!(" with its sides along those of shell {}", first.id),
                        None => String::new(),
                    };
                    return Err(invalid(format!(
                        "shell {id} is not a rectangle{along}: look at its side from node {node} \
                         to node {next}. Layered ground needs a mesh of rectangles, all turned \
                         the same; for other meshes use `shell_beds`."
                    )));
                }
            }
            let turn = side[0] * (corners[3][1] - corners[0][1])
                - side[1] * (corners[3][0] - corners[0][0]);
            raft.up.push(turn > 0.0);
            raft.shells.push(shell);
            raft.cells.push(Footing {
                x: (x1 + x2) / 2.0,
                y: (y1 + y2) / 2.0,
                width_x: x2 - x1,
                width_y: y2 - y1,
                pressure: 0.0,
            });
        }
        raft.apart()?;
        raft.modulus = raft.reference(&o.layers()?)?;
        settlement::Ground::new(o.layers()?, &o.profile(), 0.0).map_err(named)?;
        Ok(raft)
    }

    /// Two cells cannot press the same ground.
    fn apart(&self) -> EResult<()> {
        let mut order: Vec<usize> = (0..self.cells.len()).collect();
        let left = |i: usize| self.cells[i].x - self.cells[i].width_x / 2.0;
        order.sort_by(|a, b| left(*a).total_cmp(&left(*b)));
        for (place, i) in order.iter().enumerate() {
            let a = &self.cells[*i];
            for j in &order[place + 1..] {
                let b = &self.cells[*j];
                let slack = STRAIGHT * (a.width_x + a.width_y);
                if left(*j) > a.x + a.width_x / 2.0 - slack {
                    break;
                }
                if (a.y - b.y).abs() < (a.width_y + b.width_y) / 2.0 - slack {
                    let [a, b] = [self.shells[*i.min(j)].id, self.shells[*i.max(j)].id];
                    return Err(invalid(format!(
                        "shells {a} and {b} are one over the other, and only one can press the \
                         ground."
                    )));
                }
            }
        }
        Ok(())
    }

    /// Springs of the order of the ground, so that few digits are lost: the layers down to
    /// twice the side of a square as large as the raft.
    fn reference(&self, layers: &[SoilLayer]) -> EResult<f64> {
        let area: f64 = self.cells.iter().map(Footing::area).sum();
        let mut left = 2.0 * math::sqrt(area);
        let mut flexibility = 0.0;
        for layer in layers {
            let part = layer.thickness.min(left);
            flexibility += part / layer.elastic.modulus;
            left -= part;
        }
        let modulus = 1.0 / flexibility;
        if modulus.is_finite() && modulus > 0.0 {
            Ok(modulus)
        } else {
            Err(invalid(
                "its `layers` need positive `thickness` and `modulus`.",
            ))
        }
    }

    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.shells.iter().map(|s| s.id)
    }
}

/// The shell that gives the axes: the first one, or `shell` when it is that one.
fn raft_first<'a>(raft: &Raft<'a>, shell: &'a Shell) -> &'a Shell {
    raft.shells.first().copied().unwrap_or(shell)
}

/// A direction almost along X or Y is that one, so that a grid keeps its equal cells.
fn straight(along: [f64; 2]) -> [f64; 2] {
    match along.map(|v| v.abs() < 1e-9) {
        [_, true] => [along[0].signum(), 0.0],
        [true, _] => [0.0, along[1].signum()],
        _ => along,
    }
}

fn named(mut error: EngineError) -> EngineError {
    if !error.message.starts_with("Raft") {
        error.message = format!("Raft: {}", error.message);
    }
    error
}

/// Adds the reference springs under the shells of the raft.
pub(crate) fn springs(
    e: &Execution,
    sections: &BTreeMap<&str, Ready>,
    grounds: &mut BTreeMap<u32, Ground>,
) -> EResult<()> {
    let Some(o) = options(e) else { return Ok(()) };
    let raft = Raft::new(e, o)?;
    for (shell, up) in raft.shells.iter().zip(&raft.up) {
        let face = if *up { Face::Negative } else { Face::Positive };
        let soil = Soil {
            normal: vec![raft.modulus; 4],
            tangential: if o.friction == 0.0 {
                vec![]
            } else {
                vec![o.friction; 4]
            },
            shear: 0.0,
            face,
            depth: Body::of(shell, sections)?.reach(face == Face::Positive)?,
            contact: Contact::Bonded,
            spread: Spread::Mean,
        };
        let ground = Ground::of(SoilBed::new(soil)?);
        if grounds.insert(shell.id, ground).is_some() {
            return Err(invalid(format!(
                "shell {} already rests on a bed of `shell_beds`; leave it in one of them.",
                shell.id
            )));
        }
    }
    Ok(())
}

/// What the construction of the shells does not check.
pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(o) = options(e) else { return Ok(()) };
    if e.model.combinations.is_empty() {
        return Err(invalid(
            "it solves each combination on its own, and there is none; add at least one to \
             `combinations`.",
        ));
    }
    Raft::new(e, o).map(|_| ())
}
