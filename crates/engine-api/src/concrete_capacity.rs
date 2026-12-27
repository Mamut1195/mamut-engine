//! What `concrete_design` checks once hinges form: shear of members, and joints.
//!
//! Here are the inputs and the geometry around a joint; see [`crate::run`] for the calculation
//! and `engine_design::capacity` for the mechanics.
use crate::analysis_input::Analysis;
use crate::concrete_line::{axes, changes, cross, dot, line, section_at, unit};
use crate::concrete_members::named;
use crate::concrete_sections::{Input, Options};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_core::{Dim, EResult, EngineError};
use serde::Deserialize;
use std::collections::BTreeSet;

/// Members in a row, with a hinge at each end when the structure sways.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sway {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// In order, from its start to its end.
    pub members: Vec<u32>,
    pub axis: Axis,
    /// Cases and combinations that give the axial force and the loads along the row.
    pub strength: Vec<String>,
    /// Adds the torsion of the analysis to the shear.
    #[serde(default)]
    pub torsion: bool,
    /// Gives the moments of every hinge, in both senses and in every case.
    #[serde(default)]
    pub hinge_moments: bool,
}

/// Local axis about which a member bends.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Axis {
    Y,
    Z,
}

impl Axis {
    /// Place of its moment in `[My, Mz]`.
    pub fn moment(self) -> usize {
        self as usize
    }

    /// Place in `[Vy, Vz]` of the shear that goes with it.
    pub fn shear(self) -> usize {
        1 - self.moment()
    }
}

/// Node where columns and beams meet.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Joint {
    pub node: u32,
    /// Cases and combinations that give the axial forces.
    pub strength: Vec<String>,
    pub directions: Vec<Object<Direction>>,
}

/// Horizontal direction toward which the structure sways, and back.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Direction {
    pub toward: [f64; 3],
    /// Shear that the joint resists that way, N; without it, its shear is not calculated.
    #[serde(default, deserialize_with = "optional")]
    pub shear_strength: Option<f64>,
}

/// Member that holds a joint with bending.
pub(crate) struct Side {
    pub id: u32,
    /// Position in the list of members of the model.
    pub index: usize,
    /// Which of its ends meets the joint.
    pub end: usize,
    pub column: bool,
    /// Between nodes, m.
    pub length: f64,
    axes: [[f64; 3]; 3],
}

impl Side {
    /// Position x/L of its end in the joint.
    pub fn position(&self) -> f64 {
        self.end as f64
    }

    /// Internal `[My, Mz]` when the member turns the joint about `axis`, and the share of its
    /// moment that does it; `None` if the member only twists.
    pub fn bending(&self, axis: [f64; 3]) -> Option<([f64; 2], f64)> {
        // Internal forces are those on the face away from the first node.
        let sign = if self.end == 0 { 1.0 } else { -1.0 };
        let across = [dot(axis, self.axes[1]), dot(axis, self.axes[2])];
        let share = engine_core::math::hypot(across[0], across[1]);
        (share > 1e-6).then(|| (across.map(|c| sign * c / share), share))
    }
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: String) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

pub(crate) fn hinges(section: &Input) -> bool {
    section.hinge.is_some()
}

pub(crate) fn resists(section: &Input) -> bool {
    section.strength.is_some()
}

/// Whether the member turns freely at an end.
pub(crate) fn free(e: &Execution, index: usize, end: usize) -> bool {
    let element = &e.elements[index];
    let release = [&element.release_i, &element.release_j][end];
    element.kind.starts_with("truss") || release.as_ref().is_some_and(|r| r.bends())
}

impl Joint {
    fn up(&self, e: &Execution) -> EResult<[f64; 3]> {
        let node = e.model.nodes.iter().find(|n| n.id.0 == self.node);
        let node = node.ok_or_else(|| missing(format!("node {} is missing.", self.node)))?;
        Ok(match node.dim {
            Dim::D2 => [0.0, 1.0, 0.0],
            Dim::D3 => [0.0, 0.0, 1.0],
        })
    }

    /// Axis about which the joint turns when the structure sways in a direction.
    pub fn turn(&self, e: &Execution, direction: &Direction) -> EResult<[f64; 3]> {
        let up = self.up(e)?;
        let (toward, size) = unit(direction.toward);
        if size == 0.0 || dot(toward, up).abs() > 1e-9 {
            return Err(invalid("`toward` needs a horizontal direction."));
        }
        Ok(cross(up, toward))
    }

    /// Members that meet in the joint, except those that turn freely there. One closer to the
    /// vertical than to the horizontal is a column.
    pub fn sides(&self, e: &Execution) -> EResult<Vec<Side>> {
        let up = self.up(e)?;
        let mut sides = Vec::new();
        for (index, member) in e.model.members.iter().enumerate() {
            for end in 0..2 {
                if member.nodes[end].0 != self.node || free(e, index, end) {
                    continue;
                }
                let axes = axes(e, index)?;
                let at = |i: usize| e.model.nodes.iter().find(|n| n.id == member.nodes[i]);
                let (Some(a), Some(b)) = (at(0), at(1)) else {
                    return Err(missing(format!("member {} has no nodes.", member.id.0)));
                };
                let along = [0, 1, 2].map(|k| b.coordinates[k] - a.coordinates[k]);
                sides.push(Side {
                    id: member.id.0,
                    index,
                    end,
                    column: 2.0 * dot(axes[0], up) * dot(axes[0], up) > 1.0,
                    length: unit(along).1,
                    axes,
                });
            }
        }
        Ok(sides)
    }

    fn check(&self, e: &Execution, options: &Options) -> EResult<()> {
        let sides = self.sides(e)?;
        if self.strength.is_empty() || self.directions.is_empty() {
            return Err(invalid(
                "it needs at least one name in `strength` and one of `directions`.",
            ));
        }
        let sheared = self.directions.iter().any(|d| d.0.shear_strength.is_some());
        for column in [true, false] {
            if !sides.iter().any(|s| s.column == column) {
                let what = if column { "column" } else { "beam" };
                return Err(invalid(format!(
                    "node {} has no {what} that holds it with bending.",
                    self.node
                )));
            }
        }
        for side in &sides {
            let at = |has: fn(&Input) -> bool| {
                section_at(options, side.id, side.position(), has).is_some()
            };
            let lacks = if !at(resists) {
                "strength"
            } else if sheared && !side.column && !at(hinges) {
                "hinge"
            } else {
                continue;
            };
            return Err(missing(format!(
                "no section of `members` with `{lacks}` covers the end of member {} in node {}.",
                side.id, self.node
            )));
        }
        for Object(direction) in &self.directions {
            self.turn(e, direction)?;
            if direction.shear_strength.is_some_and(|v| v <= 0.0) {
                return Err(invalid("`shear_strength` must be strictly positive."));
            }
        }
        Ok(())
    }
}

impl Sway {
    fn check(&self, e: &Execution, options: &Options) -> EResult<()> {
        if matches!(e.analyses.first(), Some(Analysis::Spectrum { .. })) {
            return Err(invalid(
                "the maxima of a spectrum do not act together: use the combinations of linearStatic.",
            ));
        }
        if self.members.is_empty() || self.strength.is_empty() {
            return Err(invalid(
                "it needs at least one member and one name in `strength`.",
            ));
        }
        let line = line(e, &self.members)?;
        let ends = [(line.places.first(), 0), (line.places.last(), 1)];
        let mut held = false;
        for (place, end) in ends {
            let Some(place) = place else { continue };
            if free(e, place.index, end) {
                continue;
            }
            held = true;
            if section_at(options, place.id, end as f64, hinges).is_none() {
                return Err(missing(format!(
                    "no section of `members` with `hinge` covers the end of member {}.",
                    place.id
                )));
            }
        }
        if !held {
            return Err(invalid("both of its ends turn freely: it has no hinges."));
        }
        let shears = |s: &Input| {
            s.resists_shear(self.axis.shear()) && (!self.torsion || s.resists_torsion())
        };
        let what = if self.torsion {
            "`shear` that resists torsion and the force"
        } else {
            "`shear`"
        };
        for &id in &self.members {
            for pair in changes(options, id).windows(2) {
                if section_at(options, id, (pair[0] + pair[1]) / 2.0, shears).is_none() {
                    return Err(missing(format!(
                        "no section of `members` with {what} along local {} covers member {id} from x/L {} to {}.",
                        ["y", "z"][self.axis.shear()],
                        pair[0],
                        pair[1]
                    )));
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
    let place = |list: &str, i: usize| {
        let place = format!("concrete_design.{list}[{i}]");
        crate::concrete_sections::within(place)
    };
    let mut seen = BTreeSet::new();
    for (i, Object(sway)) in options.capacity_shears.iter().enumerate() {
        let place = place("capacity_shears", i);
        if !seen.insert(&sway.id) {
            let text = format!("duplicate id {}.", sway.id);
            return Err(place(EngineError::new("ENG-E-0002", text)));
        }
        sway.check(e, options).map_err(&place)?;
        named(known, &sway.strength).map_err(|text| place(missing(text)))?;
    }
    let mut seen = BTreeSet::new();
    for (i, Object(joint)) in options.joints.iter().enumerate() {
        let place = place("joints", i);
        if !seen.insert(joint.node) {
            let text = format!("node {} appears twice.", joint.node);
            return Err(place(EngineError::new("ENG-E-0002", text)));
        }
        joint.check(e, options).map_err(&place)?;
        named(known, &joint.strength).map_err(|text| place(missing(text)))?;
    }
    Ok(())
}
