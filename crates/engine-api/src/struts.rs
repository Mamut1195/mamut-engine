//! Pairs of crossed diagonals that work as one strut (`model.struts`), and the bay that they
//! cross, which `concrete_design.infill_pushes` shares. [`crate::run`] solves them.
use crate::analysis_input::Analysis;
use crate::concrete_line::{dot, minus, unit};
use crate::concrete_sections::{unique, within};
use crate::extensions::nonempty;
use crate::input::Execution;
use engine_core::{Dim, EResult, EngineError};
use serde::Deserialize;

/// Distance between points that are the same, over the size of the bay.
const SAME: f64 = 1e-6;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Strut {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Both diagonals of a bay, each one with half of the area.
    pub members: [u32; 2],
}

/// Rectangle between two floors and two columns, by its diagonals.
pub(crate) struct Bay {
    /// Both ends of each diagonal.
    diagonals: [[[f64; 3]; 2]; 2],
    up: usize,
}

/// Side of a [`Bay`].
pub(crate) struct Side {
    /// Whether it goes up, as a column.
    pub column: bool,
    /// Outward from the bay, of length 1.
    pub outward: [f64; 3],
    /// Which end of the side each diagonal reaches: 0, its start, or 1.
    pub reached: [usize; 2],
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// Position of a member in the model.
pub(crate) fn place(e: &Execution, id: u32) -> EResult<usize> {
    let found = e.model.members.iter().position(|m| m.id.0 == id);
    found.ok_or_else(|| missing(format!("member {id} is missing.")))
}

/// Both nodes of a member, and the axis that goes up there.
pub(crate) fn nodes(e: &Execution, index: usize) -> EResult<([[f64; 3]; 2], usize)> {
    let mut found = [[0.0; 3]; 2];
    let mut up = 2;
    for (at, id) in found.iter_mut().zip(e.model.members[index].nodes) {
        let node = e.model.nodes.iter().find(|n| n.id == id);
        let node = node.ok_or_else(|| missing(format!("Node {} is missing.", id.0)))?;
        *at = node.coordinates;
        up = if node.dim == Dim::D2 { 1 } else { 2 };
    }
    Ok((found, up))
}

impl Bay {
    /// From one diagonal, or from both if they cross the same rectangle.
    pub fn new(e: &Execution, members: &[u32]) -> EResult<Self> {
        let (first, second) = match *members {
            [only] => (only, None),
            [first, second] => (first, Some(second)),
            _ => {
                return Err(invalid(
                    "`members` has one diagonal, or the two that cross a bay.",
                ))
            }
        };
        let ([a, b], up) = nodes(e, place(e, first)?)?;
        // The other corners have the height of one end and the plan of the other.
        let swap = |mut plan: [f64; 3], height: [f64; 3]| {
            plan[up] = height[up];
            plan
        };
        let bay = Self {
            diagonals: [[a, b], [swap(a, b), swap(b, a)]],
            up,
        };
        let [width, height] = bay.size();
        if width <= SAME * height || height <= SAME * width {
            return Err(invalid(format!(
                "member {first} is not a diagonal: it goes along a column or a beam."
            )));
        }
        if let Some(second) = second {
            let (own, _) = nodes(e, place(e, second)?)?;
            if !own.iter().all(|p| bay.end(1, *p).is_some())
                || bay.end(1, own[0]) == bay.end(1, own[1])
            {
                return Err(invalid(format!(
                    "members {first} and {second} are not the two diagonals of a rectangular bay."
                )));
            }
        }
        Ok(bay)
    }

    /// Between the nodes, m: across and up.
    fn size(&self) -> [f64; 2] {
        let [[a, b], [c, _]] = self.diagonals;
        [unit(minus(b, c)).1, (b[self.up] - a[self.up]).abs()]
    }

    /// End of a diagonal at a point, if it is there.
    fn end(&self, diagonal: usize, point: [f64; 3]) -> Option<usize> {
        let [width, height] = self.size();
        let near = |p: &[f64; 3]| unit(minus(*p, point)).1 <= SAME * width.max(height);
        self.diagonals[diagonal].iter().position(near)
    }

    /// The side that goes from one point to another, if there is one.
    pub fn side(&self, ends: [[f64; 3]; 2]) -> Option<Side> {
        let at = |diagonal| ends.iter().position(|p| self.end(diagonal, *p).is_some());
        let reached = [at(0)?, at(1)?];
        if reached[0] == reached[1] {
            return None;
        }
        let center = self.middle(self.diagonals[0]);
        let (outward, _) = unit(minus(self.middle(ends), center));
        Some(Side {
            column: outward[self.up].abs() < 0.5,
            outward,
            reached,
        })
    }

    fn middle(&self, [a, b]: [[f64; 3]; 2]) -> [f64; 3] {
        [0, 1, 2].map(|i| (a[i] + b[i]) / 2.0)
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    if e.struts.is_empty() {
        return Ok(());
    }
    if !e.allow_experimental {
        return Err(EngineError::new(
            "ENG-E-0013",
            "`model.struts` is experimental: it needs options.allow_experimental = true.",
        ));
    }
    match e.analyses.first() {
        Some(Analysis::LinearStatic {}) => {}
        Some(Analysis::Spectrum { .. }) => {
            return Err(EngineError::new(
                "ENG-E-0013",
                "`model.struts` has no meaning with a spectrum: which diagonal works depends on the sense, and the maxima of the modes have none. Leave both halves as they are: the force of the strut is the difference between their axial forces, and `infill_pushes` of `concrete_design` takes it.",
            ))
        }
        _ => {
            return Err(EngineError::new(
                "ENG-E-0013",
                "`model.struts` needs linearStatic: it adds the results of cases, which the other analyses cannot. In nonlinearStatic, use diagonals that only push.",
            ))
        }
    }
    if e.prescribed.iter().any(|p| p.value != 0.0) {
        return Err(invalid(
            "`model.struts` needs the movements of the supports in `prescribed` of their case, not in that of the model.",
        ));
    }
    let slabs = e.concrete_design.iter().flat_map(|d| &d.slabs);
    if slabs.into_iter().any(|s| s.0.deflections.is_some()) {
        return Err(invalid(
            "`model.struts` cannot go with `deflections` of `slabs`, which solve the structure again with both diagonals.",
        ));
    }
    unique("strut", e.struts.iter().map(|s| &s.id))?;
    let members = e.struts.iter().flat_map(|s| &s.members);
    let members: Vec<_> = members.map(u32::to_string).collect();
    unique("diagonal of `model.struts`", members.iter())?;
    for strut in &e.struts {
        strut
            .check(e)
            .map_err(within(format!("model.struts {}", strut.id)))?;
    }
    Ok(())
}

impl Strut {
    fn check(&self, e: &Execution) -> EResult<()> {
        Bay::new(e, &self.members)?;
        let [a, b] = [place(e, self.members[0])?, place(e, self.members[1])?];
        for (id, index) in self.members.iter().zip([a, b]) {
            let element = &e.elements[index];
            if !element.kind.starts_with("truss") {
                return Err(invalid(format!(
                    "member {id} needs the element truss3d.linear, or truss2d.linear in the plane."
                )));
            }
        }
        let [a, b] = [&e.model.members[a], &e.model.members[b]];
        if a.section != b.section || a.law != b.law {
            return Err(invalid(
                "its members need the same section and the same law: each one is half of the strut.",
            ));
        }
        Ok(())
    }
}

/// Distance along a direction.
pub(crate) fn along(from: [f64; 3], to: [f64; 3], direction: [f64; 3]) -> f64 {
    dot(minus(to, from), direction)
}
