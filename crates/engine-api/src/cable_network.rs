//! `cableNetwork`: nets of cables and bars, how their shape is found, and their load cases.
//!
//! Here are the input, its checks, and its translation to `engine-elements-cable`, which has
//! the mechanics. [`crate::run`] solves each net. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::foundations::{not_negative, positive};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_elements_cable::bar::{Acts, Bar};
use engine_elements_cable::catenary::Cable;
use engine_elements_cable::force_density::Target;
use engine_elements_cable::network::{self, Part};
use serde::Deserialize;
use std::collections::BTreeMap;

pub(crate) type Vector = [f64; 3];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub networks: Vec<Object<Net>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Net {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub nodes: Vec<Object<Node>>,
    pub members: Vec<Object<Member>>,
    #[serde(default)]
    loads: Vec<Object<Load>>,
    /// Finds the positions of the free nodes before the cases.
    #[serde(default, deserialize_with = "optional")]
    pub form: Option<Object<Form>>,
    #[serde(default)]
    pub cases: Vec<Object<Case>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Node {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub position: Vector,
    /// Directions that a support holds: x, y, and z.
    #[serde(default)]
    fixed: Vec<String>,
}

impl Node {
    pub fn held(&self) -> [bool; 3] {
        ["x", "y", "z"].map(|axis| self.fixed.iter().any(|f| f == axis))
    }
}

/// Which fields it takes depends on `kind` and on the form of its net.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Member {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    kind: String,
    nodes: [String; 2],
    #[serde(default, deserialize_with = "optional")]
    ea: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    unstressed_length: Option<f64>,
    /// In the shape given, or in the one found.
    #[serde(default, deserialize_with = "optional")]
    pub force: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub force_density: Option<f64>,
    /// Per unstressed length, toward −z, N/m.
    #[serde(default)]
    weight: f64,
    #[serde(default, deserialize_with = "optional")]
    expansion: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    acts: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    pub tension_resistance: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub compression_resistance: Option<f64>,
}

/// Forces that cases multiply by a factor.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Load {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    #[serde(default)]
    nodes: Vec<Object<NodeLoad>>,
    #[serde(default)]
    members: Vec<Object<MemberLoad>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeLoad {
    node: String,
    force: Vector,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MemberLoad {
    member: String,
    /// Per unstressed length, N/m.
    load: Vector,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Factored {
    load: String,
    factor: f64,
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Form {
    ForceDensity {
        #[serde(default)]
        loads: Vec<Object<Factored>>,
        #[serde(default)]
        conditions: Vec<Object<Condition>>,
    },
    Relaxation {
        #[serde(default)]
        loads: Vec<Object<Factored>>,
    },
}

/// What a member must have in the shape found: one of the three.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Condition {
    member: String,
    #[serde(default, deserialize_with = "optional")]
    length: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    force: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    unstressed_length: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Case {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default, deserialize_with = "optional")]
    weight_factor: Option<f64>,
    #[serde(default)]
    constant: Vec<Object<Factored>>,
    /// Multiplied by the load factor.
    #[serde(default)]
    variable: Vec<Object<Factored>>,
    /// Of every member from the shape of reference, K.
    #[serde(default)]
    temperature_change: f64,
    #[serde(default)]
    settlements: Vec<Object<Settlement>>,
    #[serde(default, deserialize_with = "optional")]
    pub control: Option<Object<Control>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settlement {
    node: String,
    displacement: Vector,
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Control {
    Load {
        factors: Vec<f64>,
        /// Tells whether a critical point was passed on the way to each factor.
        #[serde(default)]
        find_critical: bool,
    },
    Displacement {
        node: String,
        axis: String,
        targets: Vec<f64>,
        #[serde(default)]
        start_factor: f64,
        #[serde(default)]
        path_nodes: Vec<String>,
        #[serde(default)]
        every_state: bool,
    },
    ArcLength {
        step: f64,
        /// Without it, `step`.
        #[serde(default, deserialize_with = "optional")]
        max_step: Option<f64>,
        steps: usize,
        #[serde(default)]
        start_factor: f64,
        #[serde(default)]
        unloading: bool,
        #[serde(default, deserialize_with = "optional")]
        load_range: Option<[f64; 2]>,
        /// Steps on each side of the path that crosses at the first bifurcation.
        #[serde(default)]
        branch_steps: usize,
        #[serde(default)]
        path_nodes: Vec<String>,
        #[serde(default)]
        every_state: bool,
    },
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// Places of the nodes, the members, and the loads of a net in their lists.
pub(crate) struct Index<'a> {
    nodes: BTreeMap<&'a str, usize>,
    members: BTreeMap<&'a str, usize>,
    loads: BTreeMap<&'a str, usize>,
}

impl Index<'_> {
    pub fn node(&self, id: &str) -> EResult<usize> {
        let found = self.nodes.get(id).copied();
        found.ok_or_else(|| missing(format!("node {id} is missing.")))
    }

    fn member(&self, id: &str) -> EResult<usize> {
        let found = self.members.get(id).copied();
        found.ok_or_else(|| missing(format!("member {id} is missing.")))
    }
}

/// Where the nodes are without the loads of a case, and the members cut to join them.
pub(crate) struct Shape {
    pub positions: Vec<Vector>,
    /// Without weight or loads.
    pub parts: Vec<Part>,
}

fn axis(name: &str) -> EResult<usize> {
    let found = ["x", "y", "z"].iter().position(|a| *a == name);
    found.ok_or_else(|| invalid("`axis` must be x, y, or z."))
}

fn between(positions: &[Vector], [a, b]: [usize; 2]) -> Vector {
    std::array::from_fn(|i| positions[b][i] - positions[a][i])
}

fn check_all(fields: &[(&str, Option<f64>)], fits: fn(f64) -> bool, rule: &str) -> EResult<()> {
    for (name, value) in fields {
        if value.is_some_and(|v| !fits(v)) {
            return Err(invalid(format!("`{name}` {rule}.")));
        }
    }
    Ok(())
}

impl Member {
    fn is_cable(&self) -> bool {
        self.kind == "cable"
    }

    /// Whether it keeps its force whatever its length.
    fn is_constant(&self) -> bool {
        self.kind == "force"
    }

    /// Rules that do not depend on other objects than the form.
    fn check(&self, form: Option<&Form>, loaded: bool) -> EResult<()> {
        if !["cable", "bar", "force"].contains(&self.kind.as_str()) {
            return Err(invalid("`kind` must be cable, bar, or force."));
        }
        check_all(
            &[
                ("ea", self.ea),
                ("unstressed_length", self.unstressed_length),
                ("tension_resistance", self.tension_resistance),
                ("compression_resistance", self.compression_resistance),
            ],
            positive,
            "must be strictly positive",
        )?;
        check_all(
            &[("weight", Some(self.weight)), ("expansion", self.expansion)],
            not_negative,
            "cannot be negative",
        )?;
        self.acting()?;
        let refuse = |fields: &[(&str, bool)], why: &str| match fields.iter().find(|f| f.1) {
            Some((name, _)) => Err(invalid(format!("`{name}` {why}."))),
            None => Ok(()),
        };
        if !matches!(form, Some(Form::ForceDensity { .. })) {
            refuse(
                &[("force_density", self.force_density.is_some())],
                "is only for the form by force_density",
            )?;
        }
        if self.is_constant() {
            refuse(
                &[
                    ("ea", self.ea.is_some()),
                    ("unstressed_length", self.unstressed_length.is_some()),
                    ("weight", self.weight != 0.0),
                    ("expansion", self.expansion.is_some()),
                    ("acts", self.acts.is_some()),
                ],
                "is not for a member of constant force; it only takes `force`",
            )?;
            if self.force.is_none() {
                return Err(missing("a member of constant force needs `force`."));
            }
        }
        if self.is_cable() {
            refuse(
                &[
                    ("acts", self.acts.is_some()),
                    (
                        "compression_resistance",
                        self.compression_resistance.is_some(),
                    ),
                ],
                "is only for bars; a cable only takes tension",
            )?;
            if [self.force, self.force_density]
                .iter()
                .flatten()
                .any(|f| !positive(*f))
            {
                return Err(invalid(
                    "the `force` or `force_density` of a cable must be strictly positive.",
                ));
            }
        }
        if self.force.is_some() && self.unstressed_length.is_some() {
            return Err(invalid(
                "give `force` or `unstressed_length`, not both: each one gives the other.",
            ));
        }
        let pulls = self.force.or(self.force_density).unwrap_or(0.0);
        match self.acts.as_deref() {
            Some("tension") if pulls < 0.0 => {
                return Err(invalid(
                    "it only acts in tension and its force is negative.",
                ))
            }
            Some("compression") if pulls > 0.0 => {
                return Err(invalid(
                    "it only acts in compression and its force is positive.",
                ))
            }
            _ => {}
        }
        let elastic = !self.is_constant() && (loaded || self.unstressed_length.is_some());
        if elastic && self.ea.is_none() {
            return Err(missing(
                "it needs `ea`; only a form without `cases` can do without it.",
            ));
        }
        match form {
            Some(Form::ForceDensity { .. }) => {
                if self.is_constant() {
                    return Err(invalid(
                        "the form by force_density takes cables and bars, not members of constant force.",
                    ));
                }
                refuse(
                    &[
                        ("force", self.force.is_some()),
                        ("unstressed_length", self.unstressed_length.is_some()),
                    ],
                    "comes from the form by force_density; to impose it, use `conditions`",
                )?;
                if self.force_density.is_none_or(|q| q == 0.0) {
                    return Err(invalid(
                        "the form by force_density needs a `force_density` that is not zero.",
                    ));
                }
            }
            Some(Form::Relaxation { .. })
                if self.force.is_none() && self.unstressed_length.is_none() =>
            {
                return Err(missing(
                    "the form by relaxation needs its `force` or its `unstressed_length`.",
                ));
            }
            None if self.is_cable() && self.force.is_none() && self.unstressed_length.is_none() => {
                return Err(missing(
                    "a cable needs its `unstressed_length` or its `force`.",
                ));
            }
            _ => {}
        }
        Ok(())
    }

    /// Whether its length without force can be known.
    pub fn is_cut(&self) -> bool {
        self.is_constant() || self.ea.is_some()
    }

    fn acting(&self) -> EResult<Acts> {
        match self.acts.as_deref() {
            None | Some("both") => Ok(Acts::Both),
            Some("tension") => Ok(Acts::Tension),
            Some("compression") => Ok(Acts::Compression),
            Some(_) => Err(invalid("`acts` must be both, tension, or compression.")),
        }
    }

    fn stiffness(&self) -> EResult<f64> {
        self.ea.ok_or_else(|| missing("it needs `ea`."))
    }

    /// Without weight or loads. `force` is the one that it has along `chord`, with its weight.
    fn part(&self, chord: Vector, force: Option<f64>) -> EResult<Part> {
        if self.is_constant() {
            return Ok(Part::Force(self.force.unwrap_or(0.0)));
        }
        let ea = self.stiffness()?;
        if self.is_cable() {
            let cable = match (self.unstressed_length, force) {
                (Some(length), _) => Cable::new(length, ea, [0.0; 3])?,
                (None, Some(force)) => Cable::from_force(chord, ea, self.own_weight(1.0), force)?
                    .with_load([0.0; 3])?,
                (None, None) => return Err(missing("it needs `unstressed_length` or `force`.")),
            };
            return Ok(Part::Cable(cable));
        }
        let distance = chord
            .iter()
            .fold(0.0, |m, v| engine_core::math::hypot(m, *v));
        let bar = match self.unstressed_length {
            Some(length) => Bar::new(length, ea)?,
            None => Bar::with_force_at(distance, force.unwrap_or(0.0), ea)?,
        };
        Ok(Part::Bar(bar.acting(self.acting()?)))
    }

    /// While the shape is relaxed: its force stays, unless its length is known.
    fn relaxing(&self, chord: Vector) -> EResult<Part> {
        match self.force {
            Some(force) => Ok(Part::Force(force)),
            None => self.part(chord, None),
        }
    }

    fn own_weight(&self, factor: f64) -> Vector {
        [0.0, 0.0, -factor * self.weight]
    }
}

impl Form {
    pub fn loads(&self) -> &[Object<Factored>] {
        match self {
            Self::ForceDensity { loads, .. } | Self::Relaxation { loads } => loads,
        }
    }
}

impl Condition {
    pub fn target(&self, net: &Net, index: &Index<'_>) -> EResult<(usize, Target)> {
        let i = index.member(&self.member)?;
        let target = match (self.length, self.force, self.unstressed_length) {
            (Some(length), None, None) => Target::Length(length),
            (None, Some(force), None) => Target::Force(force),
            (None, None, Some(length)) => Target::Unstressed {
                length,
                ea: net.members[i]
                    .0
                    .stiffness()
                    .map_err(within(format!("member {}", self.member)))?,
            },
            _ => {
                return Err(invalid(
                    "give one of `length`, `force`, and `unstressed_length`.",
                ))
            }
        };
        let (Target::Length(value)
        | Target::Force(value)
        | Target::Unstressed { length: value, .. }) = target;
        let fits = match target {
            Target::Force(_) => value.is_finite() && value != 0.0,
            _ => positive(value),
        };
        if !fits {
            return Err(invalid(
                "a length must be strictly positive, and a force cannot be zero.",
            ));
        }
        Ok((i, target))
    }
}

impl Control {
    /// Nodes whose displacement every point tells, and whether each one is complete.
    pub fn shown(&self) -> (&[String], bool) {
        match self {
            Self::Load { .. } => (&[], true),
            Self::Displacement {
                path_nodes,
                every_state,
                ..
            }
            | Self::ArcLength {
                path_nodes,
                every_state,
                ..
            } => (path_nodes, *every_state),
        }
    }

    pub fn axis(name: &str) -> EResult<usize> {
        axis(name)
    }

    fn points(&self) -> usize {
        match self {
            Self::Load { factors, .. } => factors.len(),
            Self::Displacement { targets, .. } => targets.len().saturating_add(1),
            Self::ArcLength {
                steps,
                branch_steps,
                ..
            } => branch_steps
                .saturating_add(1)
                .saturating_mul(2)
                .saturating_add(*steps),
        }
    }

    fn check(&self, net: &Net, index: &Index<'_>) -> EResult<()> {
        for node in self.shown().0 {
            index.node(node).map_err(within("`path_nodes`".into()))?;
        }
        match self {
            Self::Load { factors, .. } => {
                if factors.is_empty() {
                    return Err(invalid("`factors` needs at least one load factor."));
                }
            }
            Self::Displacement {
                node,
                axis: name,
                targets,
                ..
            } => {
                let at = index.node(node)?;
                if net.nodes[at].0.held()[axis(name)?] {
                    return Err(invalid(format!(
                        "node {node} is held along {name}; control a free direction."
                    )));
                }
                if targets.is_empty() {
                    return Err(invalid("`targets` needs at least one displacement."));
                }
            }
            Self::ArcLength {
                step,
                max_step,
                steps,
                load_range,
                ..
            } => {
                check_all(
                    &[("step", Some(*step)), ("max_step", *max_step)],
                    positive,
                    "must be strictly positive",
                )?;
                if *steps == 0 {
                    return Err(invalid("`steps` must be at least 1."));
                }
                if load_range.is_some_and(|[low, high]| low >= high) {
                    return Err(invalid("`load_range` must go from less to more."));
                }
            }
        }
        Ok(())
    }
}

impl Net {
    pub fn index(&self) -> Index<'_> {
        fn places<'a>(ids: impl Iterator<Item = &'a String>) -> BTreeMap<&'a str, usize> {
            ids.enumerate().map(|(i, id)| (id.as_str(), i)).collect()
        }
        Index {
            nodes: places(self.nodes.iter().map(|n| &n.0.id)),
            members: places(self.members.iter().map(|m| &m.0.id)),
            loads: places(self.loads.iter().map(|l| &l.0.id)),
        }
    }

    pub fn ends(&self, index: &Index<'_>) -> EResult<Vec<[usize; 2]>> {
        let of = |Object(m): &Object<Member>| {
            let [a, b] = &m.nodes;
            let place = within(format!("member {}", m.id));
            let ends = [
                index.node(a).map_err(&place)?,
                index.node(b).map_err(&place)?,
            ];
            if ends[0] == ends[1] {
                return Err(place(invalid("it must join two different nodes.")));
            }
            Ok(ends)
        };
        self.members.iter().map(of).collect()
    }

    /// Sum of some loads with their factors: on the nodes and on the members.
    pub fn sum(&self, index: &Index<'_>, loads: &[Object<Factored>]) -> EResult<[Vec<Vector>; 2]> {
        let mut nodes = vec![[0.0; 3]; self.nodes.len()];
        let mut members = vec![[0.0; 3]; self.members.len()];
        let add = |to: &mut Vector, factor: f64, by: Vector| {
            for (to, by) in to.iter_mut().zip(by) {
                *to += factor * by;
            }
        };
        for Object(Factored { load, factor }) in loads {
            let at = index.loads.get(load.as_str());
            let at = *at.ok_or_else(|| missing(format!("load {load} is missing.")))?;
            for Object(l) in &self.loads[at].0.nodes {
                add(&mut nodes[index.node(&l.node)?], *factor, l.force);
            }
            for Object(l) in &self.loads[at].0.members {
                add(&mut members[index.member(&l.member)?], *factor, l.load);
            }
        }
        Ok([nodes, members])
    }

    /// Members cut for these positions. `forces` are those of a form.
    pub fn shape(
        &self,
        ends: &[[usize; 2]],
        positions: Vec<Vector>,
        forces: Option<&[f64]>,
    ) -> EResult<Shape> {
        let mut parts = Vec::with_capacity(self.members.len());
        for (i, (Object(member), ends)) in self.members.iter().zip(ends).enumerate() {
            let force = forces.map_or(member.force, |f| Some(f[i]));
            let part = member.part(between(&positions, *ends), force);
            parts.push(part.map_err(within(format!("member {}", member.id)))?);
        }
        Ok(Shape { positions, parts })
    }

    pub fn positions(&self) -> Vec<Vector> {
        self.nodes.iter().map(|n| n.0.position).collect()
    }

    /// The net while its shape is relaxed.
    pub fn relaxing(&self, ends: &[[usize; 2]], loads: &[Vector]) -> EResult<network::Network> {
        let nodes = self.nodes.iter().zip(loads);
        let nodes = nodes.map(|(Object(node), load)| network::Node {
            fixed: node.held(),
            constant_load: *load,
            ..network::Node::free(node.position)
        });
        let positions = self.positions();
        let members = self.members.iter().zip(ends).map(|(Object(m), ends)| {
            let part = m.relaxing(between(&positions, *ends));
            let part = part.map_err(within(format!("member {}", m.id)))?;
            Ok(network::Member::new(*ends, part))
        });
        network::Network::new(nodes.collect(), members.collect::<EResult<_>>()?)
    }

    /// The net with the loads of a case.
    pub fn loaded(
        &self,
        index: &Index<'_>,
        ends: &[[usize; 2]],
        shape: &Shape,
        case: &Case,
    ) -> EResult<network::Network> {
        let [on_nodes, on_members] = self.sum(index, &case.constant)?;
        let [more_nodes, more_members] = self.sum(index, &case.variable)?;
        let mut nodes = Vec::with_capacity(self.nodes.len());
        for (i, Object(node)) in self.nodes.iter().enumerate() {
            nodes.push(network::Node {
                position: shape.positions[i],
                fixed: node.held(),
                settlement: [0.0; 3],
                constant_load: on_nodes[i],
                variable_load: more_nodes[i],
            });
        }
        for Object(Settlement { node, displacement }) in &case.settlements {
            let at = index.node(node).map_err(within("settlements".into()))?;
            let free = |i: usize| !nodes[at].fixed[i] && displacement[i] != 0.0;
            if (0..3).any(free) {
                return Err(invalid(format!(
                    "node {node} has a settlement in a direction that is not `fixed`."
                )));
            }
            nodes[at].settlement = *displacement;
        }
        let mut members = Vec::with_capacity(self.members.len());
        for (i, Object(member)) in self.members.iter().enumerate() {
            let place = within(format!("member {}", member.id));
            let part = self.part_in(member, shape.parts[i], case, on_members[i]);
            members.push(network::Member {
                variable_load: more_members[i],
                ..network::Member::new(ends[i], part.map_err(place)?)
            });
            if member.is_constant() && more_members[i] != [0.0; 3] {
                return Err(invalid(format!(
                    "member {}: a constant force takes no load; load its nodes.",
                    member.id
                )));
            }
        }
        network::Network::new(nodes, members)
    }

    fn part_in(&self, member: &Member, part: Part, case: &Case, load: Vector) -> EResult<Part> {
        let weight = member.own_weight(case.weight_factor.unwrap_or(0.0));
        let load: Vector = std::array::from_fn(|i| weight[i] + load[i]);
        let strain = case.temperature_change * member.expansion.unwrap_or(0.0);
        Ok(match part {
            Part::Cable(cable) => Part::Cable(cable.with_load(load)?.elongated(strain)?),
            Part::Bar(bar) => Part::Bar(bar.with_load(load)?.elongated(strain)?),
            Part::Force(_) if load != [0.0; 3] => {
                return Err(invalid(
                    "a constant force takes no load; load its nodes instead.",
                ))
            }
            force => force,
        })
    }

    fn check(&self) -> EResult<()> {
        unique("node", self.nodes.iter().map(|n| &n.0.id))?;
        unique("member", self.members.iter().map(|m| &m.0.id))?;
        unique("load", self.loads.iter().map(|l| &l.0.id))?;
        unique("case", self.cases.iter().map(|c| &c.0.id))?;
        if self.members.is_empty() {
            return Err(invalid("it needs at least one of `members`."));
        }
        let form = self.form.as_ref().map(|f| &f.0);
        if form.is_none() && self.cases.is_empty() {
            return Err(invalid("it needs `cases`, `form`, or both."));
        }
        for Object(node) in &self.nodes {
            for name in &node.fixed {
                axis(name).map_err(|_| {
                    invalid(format!("node {}: `fixed` takes x, y, and z.", node.id))
                })?;
            }
        }
        let index = self.index();
        for Object(load) in &self.loads {
            let place = within(format!("load {}", load.id));
            for Object(l) in &load.nodes {
                index.node(&l.node).map_err(&place)?;
            }
            for Object(l) in &load.members {
                index.member(&l.member).map_err(&place)?;
            }
        }
        for Object(member) in &self.members {
            member
                .check(form, !self.cases.is_empty())
                .map_err(within(format!("member {}", member.id)))?;
        }
        let ends = self.ends(&index)?;
        let mut joined = vec![false; self.nodes.len()];
        for i in ends.iter().flatten() {
            joined[*i] = true;
        }
        for (Object(node), joined) in self.nodes.iter().zip(joined) {
            if !joined && node.held() != [true; 3] {
                return Err(invalid(format!(
                    "node {} is free and no member reaches it.",
                    node.id
                )));
            }
        }
        if let Some(form) = form {
            self.check_form(form, &index)
                .map_err(within("form".into()))?;
        }
        // The members are cut with the positions found; until then, with those given.
        let shape = if form.is_none() {
            Some(self.shape(&ends, self.positions(), None)?)
        } else {
            None
        };
        for Object(case) in &self.cases {
            self.check_case(case, &index, &ends, shape.as_ref())
                .map_err(within(format!("case {}", case.id)))?;
        }
        Ok(())
    }

    fn check_form(&self, form: &Form, index: &Index<'_>) -> EResult<()> {
        let [_, members] = self.sum(index, form.loads())?;
        if members.iter().any(|l| *l != [0.0; 3]) {
            return Err(invalid(
                "its loads can only be on nodes, since the lengths are not known yet.",
            ));
        }
        if self.nodes.iter().all(|n| n.0.held() == [true; 3]) {
            return Err(invalid("at least one node must be free."));
        }
        if let Form::ForceDensity { conditions, .. } = form {
            let whole = |f: [bool; 3]| f == [true; 3] || f == [false; 3];
            if let Some(Object(node)) = self.nodes.iter().find(|n| !whole(n.0.held())) {
                return Err(invalid(format!(
                    "force_density takes nodes fixed or free in the three directions, and node {} is not; use relaxation.",
                    node.id
                )));
            }
            unique(
                "condition on member",
                conditions.iter().map(|c| &c.0.member),
            )?;
            for Object(condition) in conditions {
                let place = within(format!("condition on member {}", condition.member));
                condition.target(self, index).map_err(place)?;
            }
        }
        Ok(())
    }

    fn check_case(
        &self,
        case: &Case,
        index: &Index<'_>,
        ends: &[[usize; 2]],
        shape: Option<&Shape>,
    ) -> EResult<()> {
        if case.weight_factor.is_none() && self.members.iter().any(|m| m.0.weight > 0.0) {
            return Err(missing(
                "it needs `weight_factor`, since members have `weight`; 0 leaves it out.",
            ));
        }
        if case.temperature_change != 0.0 {
            let without = |m: &&Object<Member>| !m.0.is_constant() && m.0.expansion.is_none();
            if let Some(Object(member)) = self.members.iter().find(without) {
                return Err(missing(format!(
                    "`temperature_change` needs the `expansion` of member {}; 0 if it has none.",
                    member.id
                )));
            }
        }
        unique(
            "settlement of node",
            case.settlements.iter().map(|s| &s.0.node),
        )?;
        if let Some(Object(control)) = &case.control {
            if case.variable.is_empty() {
                return Err(invalid(
                    "`control` needs `variable`, the loads that its load factor multiplies.",
                ));
            }
            control
                .check(self, index)
                .map_err(within("control".into()))?;
        }
        // Everything but the lengths that come from a form.
        let stand_in;
        let shape = match shape {
            Some(shape) => shape,
            None => {
                let parts = self.members.iter().map(|Object(m)| match m.kind.as_str() {
                    "cable" => Ok(Part::Cable(Cable::new(1.0, m.stiffness()?, [0.0; 3])?)),
                    "bar" => Ok(Part::Bar(Bar::new(1.0, m.stiffness()?)?)),
                    _ => Ok(Part::Force(0.0)),
                });
                stand_in = Shape {
                    positions: self.positions(),
                    parts: parts.collect::<EResult<_>>()?,
                };
                &stand_in
            }
        };
        self.loaded(index, ends, shape, case).map(|_| ())
    }

    /// Rows that its results will have at least, for the limit on their memory.
    fn rows(&self) -> usize {
        let whole = self.nodes.len() + self.members.len();
        let mut rows = whole.saturating_mul(if self.form.is_some() { 2 } else { 1 });
        for Object(case) in &self.cases {
            rows = rows.saturating_add(match &case.control {
                None => whole,
                Some(Object(control)) => {
                    let (nodes, every) = control.shown();
                    let each = if every { whole } else { nodes.len() + 1 };
                    control.points().saturating_mul(each).saturating_add(whole)
                }
            });
        }
        rows
    }
}

impl Options {
    pub fn rows(&self) -> usize {
        let rows = self.networks.iter().map(|n| n.0.rows());
        rows.fold(0, usize::saturating_add)
    }

    fn check(&self) -> EResult<()> {
        if self.networks.is_empty() {
            return Err(invalid("it needs at least one of `networks`."));
        }
        unique("network", self.networks.iter().map(|n| &n.0.id))?;
        for Object(net) in &self.networks {
            net.check().map_err(within(format!("network {}", net.id)))?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::CableNetwork {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "cableNetwork requires an empty structural model, cases, and combinations; its `networks` have their own nodes and members.",
        ));
    }
    options.check().map_err(within("cableNetwork".into()))
}
