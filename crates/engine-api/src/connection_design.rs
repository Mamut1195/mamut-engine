//! `connection_design`: which connections a structure has, where, and which results load them.
//!
//! The pieces are those of `connections`, without actions: [`crate::run`] takes these from the
//! finished analysis.
use crate::concrete_members::{loads, named};
use crate::concrete_sections::{unique, within};
use crate::connections;
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    /// Lists of `connections`, as they came: the actions go in later.
    pub pieces: Map<String, Value>,
    pub checks: Vec<Object<Check>>,
    #[serde(default, deserialize_with = "optional")]
    pub iteration: Option<Object<Iteration>>,
}

/// When the stiffness of the semi-rigid ends is the one of their joints.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Iteration {
    /// Largest change of a stiffness, relative.
    #[serde(default = "tolerance")]
    pub tolerance: f64,
    #[serde(default = "max_iterations")]
    pub max_iterations: usize,
}

fn tolerance() -> f64 {
    1e-6
}

fn max_iterations() -> usize {
    50
}

/// A piece at a node of the structure. Many nodes can share one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Check {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub piece: String,
    pub node: u32,
    /// Whose end at the node loads the piece; without it, the reaction of the node does.
    #[serde(default, deserialize_with = "optional")]
    pub member: Option<u32>,
    /// Beams and columns of a panel, in place of `member`.
    #[serde(default)]
    pub beams: Vec<u32>,
    #[serde(default)]
    pub columns: Vec<u32>,
    /// Cases and combinations compared with the strength.
    pub strength: Vec<String>,
    #[serde(default, deserialize_with = "optional")]
    pub view: Option<View>,
    #[serde(default, deserialize_with = "optional")]
    pub axes: Option<Object<Axes>>,
    /// From the face of the member to the origin of the piece, in the axes of the piece, m.
    #[serde(default)]
    pub offset: [f64; 3],
    /// Part of the forces that the piece takes.
    #[serde(default, deserialize_with = "optional")]
    pub share: Option<f64>,
    /// Cases and combinations whose moments give the end of `member` the stiffness of the
    /// joint; the least one governs. Without them, the end stays as the member has it.
    #[serde(default)]
    pub semi_rigid: Vec<String>,
    /// Whether the axial force of each of those cases counts in the stiffness.
    #[serde(default)]
    pub axial: bool,
    /// Beam at the other side of the column, which shears the same panel.
    #[serde(default, deserialize_with = "optional")]
    pub opposite: Option<u32>,
}

/// How the plane of the piece goes with the member.
#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum View {
    /// Across the member: z goes from the node into it.
    Face,
    /// Along the member and its height: x goes from the node into it.
    Side,
}

/// Axes of the piece, in the local ones of the member, or in the global ones for a reaction.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Axes {
    pub x: [f64; 3],
    pub y: [f64; 3],
}

/// Lists whose plane is across the member.
pub(crate) const ACROSS: [&str; 6] = [
    "base_plates",
    "tees",
    "held_bolts",
    "tube_faces",
    "yield_lines",
    "web_forces",
];

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// Whether the member at `index` starts at the node.
pub(crate) fn starts(e: &Execution, member: u32, node: u32) -> EResult<(usize, bool)> {
    let index = e.model.members.iter().position(|m| m.id.0 == member);
    let index = index.ok_or_else(|| missing(format!("member {member} is missing.")))?;
    let nodes = e.model.members[index].nodes.map(|n| n.0);
    match nodes.iter().position(|n| *n == node) {
        Some(end) => Ok((index, end == 0)),
        None => Err(invalid(format!(
            "member {member} does not reach node {node}."
        ))),
    }
}

impl Options {
    /// The list that has a piece, and its place there.
    pub fn find(&self, id: &str) -> EResult<(&str, &Value)> {
        for (list, pieces) in &self.pieces {
            let mut pieces = pieces.as_array().into_iter().flatten();
            if let Some(piece) = pieces.find(|p| p["id"] == id) {
                return Ok((list, piece));
            }
        }
        Err(missing(format!("piece {id} is missing.")))
    }

    /// The pieces as `connections` reads them.
    pub fn read(pieces: Map<String, Value>) -> EResult<connections::Options> {
        serde_json::from_value(Value::Object(pieces)).map_err(|error| invalid(error.to_string()))
    }

    pub fn iteration(&self) -> Iteration {
        self.iteration.as_ref().map_or(
            Iteration {
                tolerance: tolerance(),
                max_iterations: max_iterations(),
            },
            |Object(i)| *i,
        )
    }

    fn check(&self, e: &Execution, known: Option<&[&str]>) -> EResult<()> {
        let Iteration {
            tolerance,
            max_iterations,
        } = self.iteration();
        if !(tolerance > 0.0 && tolerance < 1.0) || !(1..=1000).contains(&max_iterations) {
            return Err(invalid(
                "iteration: `tolerance` goes from 0 to 1, without them, and `max_iterations` from 1 to 1000.",
            ));
        }
        let pieces = Self::read(self.pieces.clone()).map_err(within("pieces".into()))?;
        pieces.check().map_err(within("pieces".into()))?;
        for piece in self.pieces.values().filter_map(Value::as_array).flatten() {
            if piece["actions"].as_array().is_some_and(|a| !a.is_empty()) {
                return Err(invalid(format!(
                    "pieces: {} has `actions`, and here they come from the analysis: leave them out.",
                    piece["id"]
                )));
            }
        }
        if self.checks.is_empty() {
            return Err(invalid("it needs `checks`."));
        }
        unique("check", self.checks.iter().map(|c| &c.0.id))?;
        for Object(check) in &self.checks {
            check
                .check(self, e, known)
                .and_then(|()| check.beside(&pieces, e))
                .map_err(within(format!("check {}", check.id)))?;
        }
        let ends = self.checks.iter().map(|Object(c)| c);
        let ends = ends.filter(|c| !c.semi_rigid.is_empty());
        let mut taken = std::collections::BTreeSet::new();
        for check in ends {
            if !taken.insert((check.member, check.node)) {
                return Err(invalid(format!(
                    "check {}: another check already gives this end its stiffness.",
                    check.id
                )));
            }
        }
        Ok(())
    }
}

impl Check {
    /// The view that suits its list, if it does not say another.
    pub fn view(&self, list: &str) -> Option<View> {
        self.view.or(match list {
            "groups" => None,
            _ if ACROSS.contains(&list) => Some(View::Face),
            _ => Some(View::Side),
        })
    }

    /// Whether the piece has the axes of its member.
    fn plain(&self) -> bool {
        self.view.is_none_or(|v| v == View::Side) && self.axes.is_none()
    }

    /// Whether the beam at the other side can shear the panel of the joint.
    fn beside(&self, pieces: &connections::Options, e: &Execution) -> EResult<()> {
        use crate::concrete_line::{axes, dot};
        let Some(opposite) = self.opposite else {
            return Ok(());
        };
        let joint = pieces.joints.iter().find(|Object(j)| j.id == self.piece);
        let whole = self.plain() && self.offset == [0.0; 3] && self.share.is_none();
        let (Some(member), Some(Object(joint)), true) = (self.member, joint, whole) else {
            return Err(invalid(
                "`opposite` needs a piece of `joints` on a `member`, with its own axes and without `offset` or `share`.",
            ));
        };
        joint.takes_ratio().map_err(within("`opposite`".into()))?;
        let along = |id: u32| -> EResult<[[f64; 3]; 2]> {
            let (index, start) = starts(e, id, self.node)?;
            let [x, _, z] = axes(e, index)?;
            let inward = if start { 1.0 } else { -1.0 };
            Ok([x.map(|v| v * inward), z])
        };
        let ([own, across], [other, its]) = (along(member)?, along(opposite)?);
        // Without an orientation they are not numbers.
        let faces = dot(own, other) < 0.0 && dot(across, its).abs() > 1.0 - 1e-9;
        if !faces {
            return Err(invalid(format!(
                "`opposite`: member {opposite} does not go from the node to the other side in the plane of member {member}."
            )));
        }
        Ok(())
    }

    /// Whether the joint can give its stiffness to the end of the member.
    fn semi_rigid(&self, list: &str, e: &Execution, known: Option<&[&str]>) -> EResult<()> {
        if self.semi_rigid.is_empty() {
            if self.axial {
                return Err(invalid(
                    "`axial` is of the stiffness: it needs the cases of `semi_rigid`. The strength always has it.",
                ));
            }
            return Ok(());
        }
        named(known, &self.semi_rigid).map_err(missing)?;
        let (Some(member), "joints", true) = (self.member, list, self.plain()) else {
            return Err(invalid(
                "`semi_rigid` needs a piece of `joints` on a `member`, with its own axes. Give another stiffness in `spring_i` or `spring_j` of the member.",
            ));
        };
        if self.offset != [0.0; 3] || self.share.is_some() {
            return Err(invalid("`semi_rigid` takes no `offset` or `share`."));
        }
        let (index, start) = starts(e, member, self.node)?;
        let element = &e.elements[index];
        let (spring, release) = if start {
            (&element.springs[0], &element.release_i)
        } else {
            (&element.springs[1], &element.release_j)
        };
        if spring.mz.is_some() || crate::extensions::released(release)[2] {
            return Err(invalid(format!(
                "member {member} already has a spring or a release there: leave it to the joint."
            )));
        }
        if !crate::extensions::takes_end_springs(e, member, element) {
            return Err(EngineError::new(
                "ENG-E-0013",
                "`semi_rigid` needs an elastic frame without hinges, tendons, or a material that ages, and an analysis without `second_order`.",
            ));
        }
        Ok(())
    }

    fn check(&self, options: &Options, e: &Execution, known: Option<&[&str]>) -> EResult<()> {
        let (list, piece) = options.find(&self.piece)?;
        let several = [
            "tube_joints",
            "round_joints",
            "beam_hinges",
            "column_beams",
            "balances",
        ];
        if several.contains(&list) {
            return Err(invalid(format!(
                "piece {} does not take the forces of one member: check it with the method `connections`.",
                self.piece
            )));
        }
        if list == "layouts" {
            return Err(invalid(format!(
                "piece {} has no forces: the results compare it without a check.",
                self.piece
            )));
        }
        let compared = ["stress", "net", "buckling"]
            .iter()
            .any(|k| piece.get(k).is_some());
        if list == "whitmore_sections" && !compared {
            return Err(missing(format!(
                "piece {} needs its `stress`, to compare it.",
                self.piece
            )));
        }
        if self.strength.is_empty() {
            return Err(invalid("`strength` needs a case or combination."));
        }
        named(known, &self.strength).map_err(missing)?;
        if self.offset.iter().any(|v| !v.is_finite()) {
            return Err(EngineError::new("ENG-E-0008", "`offset` must be finite."));
        }
        if self.share.is_some_and(|s| !(s > 0.0 && s <= 1.0)) {
            return Err(invalid("`share` goes from 0 to 1, without 0."));
        }
        self.semi_rigid(list, e, known)?;
        if !e.model.nodes.iter().any(|n| n.id.0 == self.node) {
            return Err(missing(format!("node {} is missing.", self.node)));
        }
        if self.view.is_some() && self.axes.is_some() {
            return Err(invalid("give `view` or `axes`, and not both."));
        }
        if list == "panels" {
            if piece["beams"].as_array().is_some_and(|b| !b.is_empty()) {
                return Err(invalid(format!(
                    "piece {} takes the moments of its `beams` from `beam_hinges`: check it with the method `connections`.",
                    self.piece
                )));
            }
            if self.member.is_some() || self.view.is_some() || self.axes.is_some() {
                return Err(invalid(
                    "a panel takes `beams` and `columns`, and no `member`, `view`, or `axes`.",
                ));
            }
            if !(1..=2).contains(&self.beams.len()) || self.columns.len() > 2 {
                return Err(invalid(
                    "a panel needs one or two `beams`, and up to two `columns`.",
                ));
            }
            if self.share.is_some() || self.offset != [0.0; 3] {
                return Err(invalid("a panel takes no `share` or `offset`."));
            }
            for id in self.beams.iter().chain(&self.columns) {
                starts(e, *id, self.node)?;
            }
            return Ok(());
        }
        if !self.beams.is_empty() || !self.columns.is_empty() {
            return Err(invalid("`beams` and `columns` are only for a panel."));
        }
        if self.axes.is_none() && self.view(list).is_none() {
            return Err(missing(
                "a group can go in any plane: give its `view`, `face` or `side`, or its `axes`.",
            ));
        }
        if let Some(Object(axes)) = &self.axes {
            frame(axes)?;
        }
        match self.member {
            Some(member) => starts(e, member, self.node).map(|_| ()),
            None if self.axes.is_none() && self.view(list) == Some(View::Side) => Err(missing(
                "give the `member` that loads the piece: a reaction has no side.",
            )),
            None if !e.model.supports.iter().any(|s| s.node.0 == self.node) => {
                Err(invalid(format!(
                    "node {} has no support, so it needs the `member` that loads the piece.",
                    self.node
                )))
            }
            None => Ok(()),
        }
    }
}

/// Perpendicular x, y, and z of a piece.
pub(crate) fn frame(axes: &Axes) -> EResult<[[f64; 3]; 3]> {
    use crate::concrete_line::{cross, dot, unit};
    let (x, length) = unit(axes.x);
    let along = dot(axes.y, x);
    let (y, height) = unit([0, 1, 2].map(|k| axes.y[k] - along * x[k]));
    let clear = length.is_finite() && length > 0.0 && height.is_finite();
    if !clear || height <= 1e-9 * engine_core::math::sqrt(dot(axes.y, axes.y)) {
        return Err(invalid(
            "`axes` needs two directions that are not parallel.",
        ));
    }
    Ok([x, y, cross(x, y)])
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(options) = &e.connection_design else {
        return Ok(());
    };
    if !e.allow_experimental {
        return Err(EngineError::new(
            "ENG-E-0013",
            "`connection_design` is experimental: it needs options.allow_experimental = true.",
        ));
    }
    let known = loads(e)?;
    options
        .check(e, known.as_deref())
        .map_err(within("connection_design".into()))
}
