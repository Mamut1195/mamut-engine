//! `footings`: footings with the forces of their columns given, and their ground and concrete.
//!
//! The method needs no structure. Its columns become held nodes of an input of its own, whose
//! `foundations` and `concrete_design` are the same blocks that go beside an analysis, so both
//! ways share every check. [`crate::run`] puts the forces where the reactions would be.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::input::{self, Execution, Object};
use crate::ApiError;
use engine_core::{EResult, EngineError};
use serde::de::Error;
use serde::{Deserialize, Deserializer};
use serde_json::{json, Map, Value};

/// Largest number of `cases`.
const MAX_CASES: usize = 1000;

pub(crate) struct Options {
    pub cases: Vec<Object<Case>>,
    columns: Vec<Object<Column>>,
    /// Input with the columns as supports, the footings, and their concrete.
    pub inner: Box<Execution>,
}

/// Node of `foundations` where a column gives its forces.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Column {
    node: u32,
    /// Global X and Y, m.
    at: [f64; 2],
}

/// Forces that act together, except for their swings.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Case {
    #[serde(deserialize_with = "crate::extensions::nonempty")]
    pub id: String,
    pub forces: Vec<Object<Forces>>,
}

/// What a column gives to the top of its footing, in global axes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Forces {
    pub node: u32,
    /// `[Fx, Fy, Fz]`, N; a column that presses has a negative `Fz`.
    pub force: [f64; 3],
    /// `[Mx, My]`, N·m.
    #[serde(default)]
    pub moment: [f64; 2],
    /// How far each one goes to both sides of its value, not at once with the others.
    #[serde(default)]
    force_swing: [f64; 3],
    #[serde(default)]
    moment_swing: [f64; 2],
}

impl Forces {
    /// Reactions at the node, `[Fx, Fy, Fz, Mx, My, Mz]`, and how far each one swings.
    pub fn reactions(&self) -> [[f64; 6]; 2] {
        let ([x, y, z], [mx, my]) = (self.force, self.moment);
        let ([sx, sy, sz], [tx, ty]) = (self.force_swing, self.moment_swing);
        let opposite = [x, y, z, mx, my, 0.0].map(|v| 0.0 - v);
        [opposite, [sx, sy, sz, tx, ty, 0.0]]
    }
}

impl Case {
    /// Whether some force swings.
    pub fn swings(&self) -> bool {
        let mut all = self.forces.iter().flat_map(|f| f.0.reactions()[1]);
        all.any(|v| v != 0.0)
    }
}

impl<'de> Deserialize<'de> for Options {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // What is not of the method goes to `foundations`, which rejects unknown fields.
        let mut rest = Map::deserialize(d)?;
        let mut take = |name: &str| {
            let missing = || D::Error::custom(format!("footings: `{name}` is missing"));
            rest.remove(name).ok_or_else(missing)
        };
        let wrong = |e: serde_json::Error| D::Error::custom(format!("footings: {e}"));
        let columns: Vec<Object<Column>> =
            serde_json::from_value(take("columns")?).map_err(wrong)?;
        let cases: Vec<Object<Case>> = serde_json::from_value(take("cases")?).map_err(wrong)?;
        let design = rest.remove("concrete_design");
        if rest.contains_key("piles") {
            return Err(D::Error::custom(
                "footings: groups of piles go in the method piles, with their `group_loads`",
            ));
        }
        let held = json!(["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"]);
        let nodes = columns.iter().map(|Object(c)| {
            json!({"id": c.node, "dim": "D3", "coordinates": [c.at[0], c.at[1], 0.0],
                "dofs": held})
        });
        let supports = columns
            .iter()
            .map(|Object(c)| json!({"id": c.node.to_string(), "node": c.node, "restrained": held}));
        let names = cases
            .iter()
            .map(|Object(c)| json!({"name": c.id, "loads": []}));
        let mut document = json!({
            "schema": "engine-input/1", "units": "SI",
            "model": {"axes": "Z-up", "nodes": nodes.collect::<Vec<_>>(), "members": [],
                "sections": [], "laws": [], "supports": supports.collect::<Vec<_>>(),
                "masses": []},
            "cases": names.collect::<Vec<_>>(), "combinations": [],
            "analyses": [{"method": "linearStatic"}],
            "foundations": Value::Object(rest),
            "options": {"allow_experimental": true},
        });
        if let Some(design) = design {
            document["concrete_design"] = design;
        }
        let inner = input::decode(document).map_err(|error| match error {
            ApiError::InvalidInput(text) => D::Error::custom(format!("footings: {text}")),
            other => D::Error::custom(other),
        })?;
        Ok(Self {
            cases,
            columns,
            inner: Box::new(inner),
        })
    }
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

impl Options {
    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let ground = self.inner.foundations.as_ref().map_or(0, |f| f.rows());
        let design = self.inner.concrete_design.iter();
        let design = design.flat_map(|d| &d.footings);
        design.fold(ground, |sum, f| sum.saturating_add(f.0.rows()))
    }

    fn check(&self) -> EResult<()> {
        if self.cases.is_empty() || self.cases.len() > MAX_CASES {
            return Err(invalid(format!("it needs from 1 to {MAX_CASES} `cases`.")));
        }
        let nodes: Vec<String> = self.columns.iter().map(|c| c.0.node.to_string()).collect();
        unique("column at node", nodes.iter())?;
        unique("case", self.cases.iter().map(|c| &c.0.id))?;
        for Object(case) in &self.cases {
            let place = within(format!("case {}", case.id));
            let nodes: Vec<String> = case.forces.iter().map(|f| f.0.node.to_string()).collect();
            unique("force at node", nodes.iter()).map_err(&place)?;
            for Object(forces) in &case.forces {
                let node = forces.node;
                if !self.columns.iter().any(|c| c.0.node == node) {
                    return Err(place(EngineError::new(
                        "ENG-E-0003",
                        format!("node {node} is not one of `columns`."),
                    )));
                }
                if forces.reactions()[1].iter().any(|v| *v < 0.0) {
                    return Err(place(invalid(format!(
                        "node {node}: `force_swing` and `moment_swing` cannot be negative; they go to both sides."
                    ))));
                }
            }
            for Object(column) in &self.columns {
                if !case.forces.iter().any(|f| f.0.node == column.node) {
                    return Err(place(EngineError::new(
                        "ENG-E-0003",
                        format!(
                            "it has no forces at node {}; give zeros if the column gives none.",
                            column.node
                        ),
                    )));
                }
            }
        }
        let bare = |d: &crate::concrete_sections::Options| {
            d.members.is_empty()
                && d.walls.is_empty()
                && d.trusses.is_empty()
                && d.slabs.is_empty()
                && d.deflections.is_empty()
                && d.capacity_shears.is_empty()
                && d.joints.is_empty()
        };
        if !self.inner.concrete_design.as_ref().is_none_or(bare) {
            return Err(invalid(
                "`concrete_design` here takes only `concretes`, `steels`, `sections`, `footings`, and `straps`.",
            ));
        }
        crate::foundations::validate(&self.inner)?;
        crate::concrete_sections::validate(&self.inner)?;
        crate::concrete_members::validate(&self.inner)
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::Footings {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "footings requires an empty structural model, cases, and combinations; beside an analysis, `foundations` takes its reactions.",
        ));
    }
    options.check().map_err(within("footings".into()))
}
