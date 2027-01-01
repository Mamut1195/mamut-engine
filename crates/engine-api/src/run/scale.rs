//! Warnings for values that suggest a unit mistake. They never change a result.
use super::*;
use engine_core::math;
use engine_model::Parameter;
use std::collections::{BTreeMap, BTreeSet};

// Between normalized examples (E = 200) and structural materials (wood is near 1e10).
const SUSPICIOUS_MODULUS: std::ops::Range<f64> = 1e4..1e9;
// Osmium, the densest element: 22 590 kg/m³.
const GREATEST_DENSITY: f64 = 22_600.0;
// Ten times the gravity of the Earth, far below 9806.65 mm/s².
const GREATEST_GRAVITY: f64 = 100.0;

// Liquid gases and loose soils with their coefficient are above 1000 N/m³.
const LEAST_UNIT_WEIGHT: f64 = 1e3;

fn value(parameters: &[Parameter], name: &str) -> f64 {
    let found = parameters.iter().find(|p| p.name == name);
    found.map_or(0.0, |p| p.value)
}

/// Diagonal of the box around the nodes, m.
fn size(e: &input::Execution) -> f64 {
    let mut squares = 0.0;
    for axis in 0..3 {
        let along = || e.model.nodes.iter().map(|n| n.coordinates[axis]);
        let extent = along().fold(f64::MIN, f64::max) - along().fold(f64::MAX, f64::min);
        squares += extent * extent;
    }
    math::sqrt(squares)
}

/// Materials, sections, and gravity of the members and shells.
pub(super) fn inputs(e: &input::Execution) -> Vec<Diagnostic> {
    let mut found = vec![];
    let mut warn = |cause| found.push(diagnostic("API-W-INPUT-SCALE", "warning", cause));
    let members = &e.model.members;
    // A spring reads its law as force and displacement, not in Pa.
    let used: BTreeSet<&str> = members
        .iter()
        .map(|m| m.law.as_str())
        .chain(e.shells.iter().map(|s| s.law.as_str()))
        .collect();
    // The weight of a fiber section has its own density.
    let elastic = members.iter().zip(&e.elements);
    let elastic = elastic.filter(|(_, beam)| !crate::fibers::is(&beam.kind));
    let weighed: BTreeSet<&str> = elastic
        .map(|(m, _)| m.law.as_str())
        .chain(e.shells.iter().map(|s| s.law.as_str()))
        .filter(|_| e.self_weight.iter().any(Option::is_some))
        .collect();
    for law in e.model.laws.iter().filter(|l| used.contains(&*l.name)) {
        let (modulus, density) = (value(&law.parameters, "E"), value(&law.parameters, "rho"));
        if SUSPICIOUS_MODULUS.contains(&modulus) {
            warn(format!(
                "Law {}: E = {modulus:e} Pa is far below any structural material (wood is near 1e10 Pa). Check that it is in Pa, not in kPa, MPa, or kgf/cm².",
                law.name
            ));
        }
        if density == 0.0 && weighed.contains(&*law.name) {
            warn(format!(
                "Law {}: self_weight finds no density rho in it, so its members and shells weigh nothing.",
                law.name
            ));
        }
        if density > GREATEST_DENSITY {
            warn(format!(
                "Law {}: rho = {density} kg/m³ is denser than any material. Check that it is a mass in kg/m³, not a weight in N/m³.",
                law.name
            ));
        }
    }
    for (case, own) in e.model.cases.iter().zip(&e.self_weight) {
        let Some(own) = own else { continue };
        let gravity = own.iter().fold(0.0_f64, |most, g| most.max(g.abs()));
        if gravity == 1.0 || gravity > GREATEST_GRAVITY {
            warn(format!(
                "Case {}: self_weight = {gravity} m/s². It is an acceleration, 9.80665 on the Earth, not a multiplier of the weight.",
                case.name
            ));
        }
    }
    for (case, loads) in e.model.cases.iter().zip(&e.pressure_loads) {
        let weight = |l: &crate::shells::PressureLoad| l.unit_weight.abs();
        let mut light = loads.iter().map(weight);
        if let Some(weight) = light.find(|w| *w > 0.0 && *w < LEAST_UNIT_WEIGHT) {
            warn(format!(
                "Case {}: unit_weight = {weight} N/m³ is lighter than any liquid or soil. Water is 9806.65 N/m³; check that it is not in kN/m³ or kg/m³.",
                case.name
            ));
        }
    }
    let size = size(e);
    let used: BTreeSet<&str> = members.iter().map(|m| m.section.as_str()).collect();
    for section in e.model.sections.iter().filter(|s| used.contains(&*s.id)) {
        let area = value(&section.properties, "A");
        let inertia = ["I", "Iy", "Iz"]
            .iter()
            .map(|name| value(&section.properties, name))
            .fold(0.0, f64::max);
        let radius = math::sqrt(inertia / area);
        if size > 0.0 && radius.is_finite() && radius > size {
            warn(format!(
                "Section {}: its area and inertia need a depth of {:.3e} m or more, and the model measures {size:.3e} m. Check that A is in m² and I in m⁴.",
                section.id,
                2.0 * radius
            ));
        }
    }
    found
}

/// Rotations, rad, where the sideways displacements of small rotations have an error of 1 and
/// of 5 %: measured against exact curves in provenance/ENG-ANL-019.md.
const TURNS: [f64; 2] = [0.1, 0.23];

/// Straight line between two nodes.
struct Line {
    kind: &'static str,
    id: u32,
    ends: [u32; 2],
    along: [f64; 3],
    square: f64,
}

/// What turns when the structure moves: its nodes, and the lines between some of them.
pub(super) struct Turns(Vec<Line>);

/// A rotation, rad, and what turns.
pub(super) struct Turn {
    pub angle: f64,
    pub kind: &'static str,
    pub id: u64,
}

impl Turns {
    fn new(
        e: &input::Execution,
        lines: impl Iterator<Item = (&'static str, u32, [u32; 2])>,
    ) -> Self {
        let nodes = e.model.nodes.iter();
        let places: BTreeMap<_, _> = nodes.map(|n| (n.id.0, n.coordinates)).collect();
        let lines = lines.filter_map(|(kind, id, ends)| {
            let [Some(a), Some(b)] = ends.map(|n| places.get(&n)) else {
                return None;
            };
            let along: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
            let square: f64 = along.iter().map(|v| v * v).sum();
            (square > 0.0).then_some(Line {
                kind,
                id,
                ends,
                along,
                square,
            })
        });
        Self(lines.collect())
    }

    /// The members and the sides of the shells. Springs and isolators are left out: a short one
    /// moves sideways as much as its length without a rotation that matters.
    pub fn of_structure(e: &input::Execution) -> Self {
        let shells = e.shells.iter().flat_map(|s| {
            let next = s.nodes.iter().cycle().skip(1);
            let sides = s.nodes.iter().zip(next);
            sides.map(|(a, b)| ("shell", s.id, [*a, *b]))
        });
        Self::new(e, members(e).chain(shells))
    }

    /// The greatest rotation above `least` in a response, the first one on ties.
    pub fn greatest(&self, response: &Value, least: f64) -> Option<Turn> {
        let mut found = None;
        let mut greatest = least;
        let mut see = |angle: f64, kind: &'static str, id: u64| {
            if angle > greatest {
                greatest = angle;
                found = Some(Turn { angle, kind, id });
            }
        };
        let mut moved = BTreeMap::new();
        for node in response["nodes"].as_array().into_iter().flatten() {
            let u: [f64; 6] =
                std::array::from_fn(|i| node["displacements"][i].as_f64().unwrap_or(0.0));
            let id = node["id"].as_u64().unwrap_or(0);
            let turn = math::sqrt(u[3] * u[3] + u[4] * u[4] + u[5] * u[5]);
            see(turn, "node", id);
            moved.insert(id, u);
        }
        for line in &self.0 {
            let [Some(a), Some(b)] = line.ends.map(|n| moved.get(&u64::from(n))) else {
                continue;
            };
            let apart: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
            let share = (0..3).map(|i| apart[i] * line.along[i]).sum::<f64>() / line.square;
            let side: f64 = (0..3)
                .map(|i| {
                    let across = apart[i] - share * line.along[i];
                    across * across
                })
                .sum();
            see(
                math::sqrt(side / line.square),
                line.kind,
                u64::from(line.id),
            );
        }
        found
    }
}

fn members(e: &input::Execution) -> impl Iterator<Item = (&'static str, u32, [u32; 2])> + '_ {
    let members = e.model.members.iter();
    members.map(|m| ("member", m.id.0, m.nodes.map(|n| n.0)))
}

/// Greatest rotation of a node, or of the line between the ends of a member or spring, in a
/// method of small rotations.
pub(super) fn rotations(e: &input::Execution, document: &Value) -> Option<Diagnostic> {
    let list = |key: &str| document[key].as_array().into_iter().flatten();
    let springs = e.springs.iter().filter_map(|s| match s.nodes[..] {
        [a, b] => Some(("spring", s.id, [a, b])),
        _ => None,
    });
    let turns = Turns::new(e, members(e).chain(springs));
    let mut greatest = (TURNS[0], String::new());
    let cases = list("cases").map(|c| (&c["case"], c));
    let combinations = list("combinations").map(|c| (&c["id"], &c["results"]));
    for (name, response) in cases.chain(combinations) {
        if let Some(Turn { angle, kind, id }) = turns.greatest(response, greatest.0) {
            let what = match kind {
                "node" => format!("node {id} in {name}"),
                _ => format!("{kind} {id} in {name}"),
            };
            greatest = (angle, what);
        }
    }
    let (turn, what) = greatest;
    let error = if turn > TURNS[1] { 5 } else { 1 };
    (turn > TURNS[0]).then(|| {
        diagnostic(
            "API-W-LARGE-ROTATION",
            "warning",
            format!(
                "The {what} turns {turn:.3} rad, and this analysis is of small rotations: its sideways displacements have an error of {error} % or more. Brace the structure, stiffen it, or check its units."
            ),
        )
    })
}

/// Displacements of a linear solution, against the size of the model.
pub(super) fn displacements(e: &input::Execution, document: &Value) -> Option<Diagnostic> {
    let list = |key: &str| document[key].as_array().into_iter().flatten();
    let nodes = list("cases")
        .chain(list("combinations").map(|c| &c["results"]))
        .chain(list("envelopes"))
        .chain(list("seismic_combinations").flat_map(|c| [&c["maximum"], &c["minimum"]]))
        .filter_map(|response| response["nodes"].as_array())
        .flatten();
    let mut greatest = (0.0, &Value::Null);
    for node in nodes {
        let u = |i: usize| node["displacements"][i].as_f64().unwrap_or(0.0);
        let square = u(0) * u(0) + u(1) * u(1) + u(2) * u(2);
        if square > greatest.0 {
            greatest = (square, &node["id"]);
        }
    }
    let (moved, size) = (math::sqrt(greatest.0), size(e));
    (size > 0.0 && moved > size).then(|| {
        diagnostic(
            "API-W-LARGE-DISPLACEMENT",
            "warning",
            format!(
                "Node {} moves {moved:.3e} m, more than the size of the model, {size:.3e} m. A linear analysis is not valid there: check the units and the supports.",
                greatest.1
            ),
        )
    })
}
