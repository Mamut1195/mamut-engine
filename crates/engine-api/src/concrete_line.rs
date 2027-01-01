//! Members of `concrete_design` in a row that work as one, and which section covers each place.
//!
//! Deflections and capacity shears share it; see [`crate::concrete_members::Check`] for the
//! sections.
use crate::concrete_sections::{Input, Options};
use crate::input::{Execution, Object};
use engine_core::math;
use engine_core::{EResult, EngineError};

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

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] - b[i])
}

/// Direction and length of a vector.
pub(crate) fn unit(v: [f64; 3]) -> ([f64; 3], f64) {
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

/// Local x, y, and z of the member at `index` of the model.
pub(crate) fn axes(e: &Execution, index: usize) -> EResult<[[f64; 3]; 3]> {
    let [a, b] = ends(e, index)?;
    let up = e.elements[index].orientation.unwrap_or([0.0, 0.0, 1.0]);
    Ok(frame(unit(minus(b, a)).0, up))
}

/// Local axes with a given x, and z toward `up`.
pub(crate) fn frame(x: [f64; 3], up: [f64; 3]) -> [[f64; 3]; 3] {
    let along = dot(up, x);
    let (z, _) = unit([0, 1, 2].map(|k| up[k] - along * x[k]));
    [x, cross(z, x), z]
}

/// Puts members on one line, and checks that they work as one.
pub(crate) fn line(e: &Execution, members: &[u32]) -> EResult<Line> {
    let mut places: Vec<Place> = Vec::with_capacity(members.len());
    // Start of the beam, its direction, and its local z.
    let mut first: Option<[[f64; 3]; 3]> = None;
    let mut last = None;
    for (i, &id) in members.iter().enumerate() {
        let index = e.model.members.iter().position(|m| m.id.0 == id);
        let index = index.ok_or_else(|| missing(format!("member {id} is missing.")))?;
        let (member, element) = (&e.model.members[index], &e.elements[index]);
        let [a, b] = ends(e, index)?;
        let [x, _, z] = axes(e, index)?;
        let [start, direction, side] = *first.get_or_insert([a, x, z]);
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
        let inside = [i > 0, i + 1 < members.len()];
        if (inside[0] && turns(&element.release_i)) || (inside[1] && turns(&element.release_j)) {
            return Err(invalid(format!(
                "member {id} has a hinge inside the row: treat each side apart."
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

/// Section of `members` that covers a position x/L of a member and has what is asked.
pub(crate) fn section_at(
    options: &Options,
    member: u32,
    position: f64,
    has: impl Fn(&Input) -> bool,
) -> Option<usize> {
    options.members.iter().position(|Object(check)| {
        let [from, to] = check.range.unwrap_or([0.0, 1.0]);
        let covers = check.members.contains(&member) && from <= position && position <= to;
        // Its tendons change along the member, so it has no single section to give.
        covers
            && check.tendons.is_empty()
            && options
                .sections
                .iter()
                .any(|Object(s)| s.id == check.section && has(s))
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
