//! Deflections of a slab of `concrete_design` that cracks, creeps, and shrinks.
//!
//! See [`crate::run`] for the calculation.
use crate::analysis_input::Analysis;
use crate::concrete_deflections::curves;
use crate::concrete_line::{changes, section_at};
use crate::concrete_sections::{unique, within, Input, Options};
use crate::concrete_slabs::Slab;
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_design::section::Stiffening;
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Deflections {
    /// Other slabs of the design that crack in the same analysis.
    #[serde(default)]
    pub with_slabs: Vec<String>,
    /// Members that crack too, with their sections of `members`.
    #[serde(default)]
    pub with_members: Vec<u32>,
    pub states: Vec<Object<State>>,
    #[serde(default)]
    pub sums: Vec<Object<Sum>>,
    #[serde(default)]
    pub chords: Vec<Object<Chord>>,
}

/// Slab under one load, at one time.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct State {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Case or combination.
    pub load: String,
    /// Strain of creep over the elastic one.
    #[serde(default)]
    pub creep: f64,
    /// Instead of those of `service.curvature` of the sections.
    #[serde(default, deserialize_with = "optional")]
    pub shrinkage: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub persistence: Option<f64>,
    /// States before this one, whose cracks stay.
    #[serde(default)]
    pub cracked_by: Vec<String>,
    #[serde(default)]
    pub member_stiffness: Vec<Object<Stiffness>>,
}

/// Part of the stiffness that some members keep in a state.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stiffness {
    pub members: Vec<u32>,
    pub factor: f64,
}

/// Deflections of several states together, as those after the partitions are built.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sum {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub terms: Vec<Object<Term>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Term {
    pub state: String,
    pub factor: f64,
}

/// Straight line between two nodes, as two columns, from which the slab deflects.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Chord {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub nodes: [u32; 2],
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: String) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

impl Chord {
    /// Which of `nodes` are on the line, with their distance from its start, and its length.
    pub fn places(
        &self,
        e: &Execution,
        slab: &Slab,
        nodes: &BTreeSet<u32>,
    ) -> EResult<(Vec<(u32, f64)>, f64)> {
        let [start, end] = self.nodes;
        let view = slab.view(e, start)?;
        let [u, v, _] = view.at(end)?;
        let length = engine_core::math::hypot(u, v);
        if length <= 0.0 {
            return Err(invalid("its two nodes need a distance between them."));
        }
        let mut places = Vec::new();
        for &id in nodes {
            let [x, y, _] = view.at(id)?;
            let along = (x * u + y * v) / length;
            let away = (x * v - y * u) / length;
            if away.abs() <= 1e-6 * length && along > 1e-6 * length && along < length * (1.0 - 1e-6)
            {
                places.push((id, along));
            }
        }
        if places.is_empty() {
            return Err(invalid(
                "no node of the slab lies between its two nodes: use a finer mesh or another line.",
            ));
        }
        places.sort_by(|a, b| a.1.total_cmp(&b.1));
        Ok((places, length))
    }
}

impl Deflections {
    /// The slab and those that crack with it.
    pub fn slabs<'a>(&self, own: &'a Slab, options: &'a Options) -> EResult<Vec<&'a Slab>> {
        let mut slabs = vec![own];
        for id in &self.with_slabs {
            let place = within(format!("`with_slabs`, {id}"));
            let Some(Object(other)) = options.slabs.iter().find(|s| s.0.id == *id) else {
                return Err(place(missing("no slab has that name.".into())));
            };
            if slabs.iter().any(|s| s.id == other.id) {
                let text = "it is already there.";
                return Err(place(EngineError::new("ENG-E-0002", text)));
            }
            let shared = |id: &&u32| slabs.iter().any(|s| s.shells.contains(id));
            if let Some(shell) = other.shells.iter().find(shared) {
                let text = format!("shell {shell} is in another of the slabs that crack together.");
                return Err(place(EngineError::new("ENG-E-0002", text)));
            }
            slabs.push(other);
        }
        Ok(slabs)
    }

    /// Nodes of those slabs, once each.
    pub fn nodes(e: &Execution, slabs: &[&Slab]) -> EResult<BTreeSet<u32>> {
        let mut nodes = BTreeSet::new();
        for slab in slabs {
            nodes.append(&mut slab.nodes(e)?);
        }
        Ok(nodes)
    }

    pub fn check(&self, e: &Execution, slab: &Slab, options: &Options) -> EResult<()> {
        if !matches!(e.analyses.first(), Some(Analysis::LinearStatic {})) {
            return Err(EngineError::new(
                "ENG-E-0013",
                "they need the analysis linearStatic, which they repeat while the slab cracks.",
            ));
        }
        let slabs = self.slabs(slab, options)?;
        for own in &slabs {
            let place = |error: EngineError| {
                if own.id == slab.id {
                    error
                } else {
                    within(format!("`with_slabs`, {}", own.id))(error)
                }
            };
            if own.is_skew() {
                return Err(place(invalid(
                    "they need bars normal to each other, without `across`.",
                )));
            }
            let curved = |sections: &[&Input; 2]| sections.iter().all(|s| curves(s));
            if !own.sections(options)?.as_ref().is_some_and(curved) {
                return Err(place(invalid(
                    "they need `sections` with `service.curvature`.",
                )));
            }
        }
        let mut cracked = BTreeSet::new();
        for id in &self.with_members {
            let place = within(format!("`with_members`, {id}"));
            cracks(e, options, *id).map_err(&place)?;
            if !cracked.insert(*id) {
                return Err(place(EngineError::new(
                    "ENG-E-0002",
                    "it is already there.",
                )));
            }
        }
        if self.states.is_empty() {
            return Err(invalid("they need at least one of `states`."));
        }
        let states = self.states.iter().map(|s| &s.0.id);
        unique(
            "deflection",
            states.chain(self.sums.iter().map(|s| &s.0.id)),
        )?;
        unique("chord", self.chords.iter().map(|c| &c.0.id))?;
        let mut before = BTreeSet::new();
        for Object(state) in &self.states {
            state
                .check(e, &before, &cracked)
                .map_err(within(format!("state {}", state.id)))?;
            before.insert(state.id.as_str());
        }
        for Object(sum) in &self.sums {
            let place = within(format!("sum {}", sum.id));
            if sum.terms.is_empty() {
                return Err(place(invalid("it needs `terms`.")));
            }
            for Object(term) in &sum.terms {
                if !before.contains(term.state.as_str()) {
                    return Err(place(missing(format!(
                        "no state is called {}.",
                        term.state
                    ))));
                }
                if !term.factor.is_finite() {
                    return Err(place(invalid("`factor` must be a number.")));
                }
            }
        }
        let nodes = Self::nodes(e, &slabs)?;
        for Object(chord) in &self.chords {
            let place = within(format!("chord {}", chord.id));
            chord.places(e, slab, &nodes).map_err(place)?;
        }
        Ok(())
    }
}

/// Checks that a member can crack: a frame in space with sections that bend all along it.
fn cracks(e: &Execution, options: &Options, id: u32) -> EResult<()> {
    let index = e.model.members.iter().position(|m| m.id.0 == id);
    let index = index.ok_or_else(|| missing(format!("member {id} is missing.")))?;
    let element = &e.elements[index];
    let section = e.model.sections.iter();
    let own = |s: &&engine_model::Section| s.id == e.model.members[index].section;
    let warps = section.filter(own).any(|s| {
        let walls = engine_elements_frame3d::THIN_WALLS;
        s.properties
            .iter()
            .any(|p| walls.contains(&p.name.as_str()))
    });
    let plain = matches!(element.kind.as_str(), "" | "frame3d.euler_elastic");
    if !plain || warps || element.hinges != [None, None] {
        return Err(invalid(
            "only a `frame3d.euler_elastic` without warping or plastic hinges cracks with a slab.",
        ));
    }
    for pair in changes(options, id).windows(2) {
        if section_at(options, id, (pair[0] + pair[1]) / 2.0, curves).is_none() {
            return Err(missing(format!(
                "no section of `members` with `service.curvature` covers it from x/L {} to {}.",
                pair[0], pair[1]
            )));
        }
    }
    Ok(())
}

impl State {
    /// How the concrete holds between cracks at this time, from that of a section.
    pub fn stiffening(&self, own: Stiffening) -> Stiffening {
        Stiffening {
            shrinkage: self.shrinkage.unwrap_or(own.shrinkage),
            persistence: self.persistence.unwrap_or(own.persistence),
            ..own
        }
    }

    fn check(
        &self,
        e: &Execution,
        before: &BTreeSet<&str>,
        cracked: &BTreeSet<u32>,
    ) -> EResult<()> {
        self.load(e)?;
        let more = [Some(self.creep), self.shrinkage];
        if more.iter().flatten().any(|v| !(v.is_finite() && *v >= 0.0)) {
            return Err(invalid("`creep` and `shrinkage` cannot be negative."));
        }
        if self.persistence.is_some_and(|p| !(0.0..=1.0).contains(&p)) {
            return Err(invalid("`persistence` goes from 0 to 1."));
        }
        for name in &self.cracked_by {
            if !before.contains(name.as_str()) {
                return Err(missing(format!(
                    "`cracked_by`: no state before it is called {name}."
                )));
            }
        }
        let mut seen = BTreeSet::new();
        for Object(stiffness) in &self.member_stiffness {
            if !(stiffness.factor.is_finite() && stiffness.factor > 0.0) {
                return Err(invalid(
                    "the `factor` of `member_stiffness` must be positive.",
                ));
            }
            for id in &stiffness.members {
                if !e.model.members.iter().any(|m| m.id.0 == *id) {
                    return Err(missing(format!("member {id} is missing.")));
                }
                if cracked.contains(id) {
                    let text =
                        format!("member {id} is in `with_members`, which gives its stiffness.");
                    return Err(invalid(text));
                }
                if !seen.insert(id) {
                    let text = format!("member {id} appears twice.");
                    return Err(EngineError::new("ENG-E-0002", text));
                }
            }
        }
        Ok(())
    }

    /// Place of each case of its load, with its factor.
    pub fn load(&self, e: &Execution) -> EResult<Vec<(usize, f64)>> {
        let name = &self.load;
        let case = |name: &str| e.model.cases.iter().position(|c| c.name == name);
        let combined = e.model.combinations.iter().find(|c| c.id == *name);
        let terms: Vec<_> = match (case(name), combined) {
            (Some(case), None) => vec![(case, 1.0)],
            (None, Some(combination)) => {
                let terms = combination.terms.iter();
                terms
                    .filter(|t| t.factor != 0.0)
                    .filter_map(|t| Some((case(&t.case)?, t.factor)))
                    .collect()
            }
            (None, None) => {
                return Err(missing(format!("no case or combination is called {name}.")))
            }
            (Some(_), Some(_)) => {
                return Err(invalid(format!(
                    "more than one case or combination is called {name}."
                )))
            }
        };
        if terms.is_empty() {
            return Err(invalid(format!("combination {name} has no load.")));
        }
        Ok(terms)
    }
}
