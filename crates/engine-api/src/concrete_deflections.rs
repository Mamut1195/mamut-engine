//! Beams whose deflection `concrete_design` calculates, and the line that they follow.
//!
//! A beam can be several members in a row, as when others frame into it. Its sections are
//! those of [`crate::concrete_members::Check`]; see [`crate::run`] for the calculation.
use crate::analysis_input::Analysis;
use crate::concrete_sections::Options;
use crate::extensions::nonempty;
use crate::input::{Execution, Object};
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_design::member::Reference;
use serde::Deserialize;

/// Members in a row that deflect as one beam.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Beam {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// In order, from its start to its end.
    pub members: Vec<u32>,
    /// Cases and combinations; each one gives a deflection.
    pub service: Vec<String>,
    #[serde(default)]
    pub reference: From,
}

/// Line from which the deflection is measured.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum From {
    #[default]
    Chord,
    Start,
    End,
}

impl From {
    pub fn reference(self) -> Reference {
        match self {
            Self::Chord => Reference::Chord,
            Self::Start => Reference::Start,
            Self::End => Reference::End,
        }
    }
}

/// Deformable part of a member along the line of its beam.
pub(crate) struct Place {
    pub id: u32,
    /// Position in the list of members of the model.
    pub index: usize,
    /// Distance from the start of the beam to both ends of the part, m.
    pub from: f64,
    pub to: f64,
}

pub(crate) struct Line {
    pub places: Vec<Place>,
    pub length: f64,
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: String) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] - b[i])
}

/// Direction and length of a vector.
fn unit(v: [f64; 3]) -> ([f64; 3], f64) {
    let length = math::sqrt(dot(v, v));
    (v.map(|c| c / length), length)
}

/// Ends of the deformable part of the member at `index` of the model.
pub(crate) fn ends(e: &Execution, index: usize) -> EResult<[[f64; 3]; 2]> {
    let member = &e.model.members[index];
    let mut ends = [[0.0; 3]; 2];
    for (i, end) in ends.iter_mut().enumerate() {
        let node = e.model.nodes.iter().find(|n| n.id == member.nodes[i]);
        let node =
            node.ok_or_else(|| missing(format!("Node {} is missing.", member.nodes[i].0)))?;
        let offset = e.elements[index].offsets[i];
        *end = [0, 1, 2].map(|k| node.coordinates[k] + offset[k]);
    }
    Ok(ends)
}

impl Beam {
    /// Puts the members on one line, and checks that they are one beam.
    pub fn line(&self, e: &Execution) -> EResult<Line> {
        let mut places: Vec<Place> = Vec::with_capacity(self.members.len());
        // Start of the beam, its direction, and its local z.
        let mut axes: Option<[[f64; 3]; 3]> = None;
        let mut last = None;
        for (i, &id) in self.members.iter().enumerate() {
            let index = e.model.members.iter().position(|m| m.id.0 == id);
            let index = index.ok_or_else(|| missing(format!("member {id} is missing.")))?;
            let (member, element) = (&e.model.members[index], &e.elements[index]);
            let [a, b] = ends(e, index)?;
            let (x, _) = unit(minus(b, a));
            let up = element.orientation.unwrap_or([0.0, 0.0, 1.0]);
            let along = dot(up, x);
            let (z, _) = unit([0, 1, 2].map(|k| up[k] - along * x[k]));
            let [start, direction, side] = *axes.get_or_insert([a, x, z]);
            let same = |p: [f64; 3], q: [f64; 3]| 1.0 - dot(p, q) < 1e-9;
            if !same(x, direction) || !same(z, side) || last.is_some_and(|n| n != member.nodes[0]) {
                return Err(invalid(format!(
                    "member {id} does not follow the one before in the same line, direction, and local axes."
                )));
            }
            last = Some(member.nodes[1]);
            let bar = element.kind.starts_with("truss");
            let turns = |release: &Option<crate::extensions::Release>| {
                bar || release.as_ref().is_some_and(|r| r.bends())
            };
            let inside = [i > 0, i + 1 < self.members.len()];
            if (inside[0] && turns(&element.release_i)) || (inside[1] && turns(&element.release_j))
            {
                return Err(invalid(format!(
                    "member {id} has a hinge inside the beam: give each side its own deflection."
                )));
            }
            places.push(Place {
                id,
                index,
                from: dot(minus(a, start), direction),
                to: dot(minus(b, start), direction),
            });
        }
        let length = places.last().map_or(0.0, |p| p.to);
        Ok(Line { places, length })
    }
}

/// Section of `members` that covers a position x/L of a member, with what a deflection needs.
pub(crate) fn section_at(options: &Options, member: u32, position: f64) -> Option<usize> {
    options.members.iter().position(|Object(check)| {
        let [from, to] = check.range.unwrap_or([0.0, 1.0]);
        let covers = check.members.contains(&member) && from <= position && position <= to;
        covers
            && options.sections.iter().any(|Object(s)| {
                let curvature = s.service.as_ref().is_some_and(|s| s.0.curvature.is_some());
                s.id == check.section && curvature
            })
    })
}

/// Where the section of a member can change, x/L, with both of its ends.
pub(crate) fn changes(options: &Options, member: u32) -> Vec<f64> {
    let checks = options.members.iter().map(|c| &c.0);
    let ranges = checks.filter(|c| c.members.contains(&member));
    let mut all: Vec<f64> = ranges.flat_map(|c| c.range.unwrap_or([0.0, 1.0])).collect();
    all.extend([0.0, 1.0]);
    all.sort_by(f64::total_cmp);
    all.dedup();
    all
}

pub(crate) fn validate(e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
    for (i, Object(beam)) in options.deflections.iter().enumerate() {
        let place = |text: String| format!("concrete_design.deflections[{i}]: {text}");
        let mut before = options.deflections[..i].iter();
        if before.any(|b| b.0.id == beam.id) {
            let text = place(format!("duplicate id {}.", beam.id));
            return Err(EngineError::new("ENG-E-0002", text));
        }
        if matches!(e.analyses.first(), Some(Analysis::Spectrum { .. })) {
            let text = "the maxima of a spectrum do not act together and give no deflection.";
            return Err(invalid(place(text.into())));
        }
        if beam.members.is_empty() || beam.service.is_empty() {
            let text = "it needs at least one member and one name in `service`.";
            return Err(invalid(place(text.into())));
        }
        beam.line(e)
            .map_err(|error| EngineError::new(error.code, place(error.message.clone())))?;
        for &id in &beam.members {
            for pair in changes(options, id).windows(2) {
                if section_at(options, id, (pair[0] + pair[1]) / 2.0).is_none() {
                    let text = format!(
                        "no section of `members` with `service.curvature` covers member {id} from x/L {} to {}.",
                        pair[0], pair[1]
                    );
                    return Err(missing(place(text)));
                }
            }
        }
        crate::concrete_members::named(known, &beam.service)
            .map_err(|text| missing(place(text)))?;
    }
    Ok(())
}
