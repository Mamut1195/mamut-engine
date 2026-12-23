//! Trusses of `concrete_design`: struts and ties that carry the forces of a strip.
//!
//! The truss lies on the axis of the strip and on one of its local axes, so one truss serves
//! every strip with the same shape. Here are the input and how a force enters its nodes; see
//! [`crate::run`] for the comparison and [`engine_design::struts`] for the strength.
use crate::concrete_members::named;
use crate::concrete_sections::{unique, within, Options};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_design::struts::{NodeForce, Truss, TrussBar};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrussInput {
    pub id: String,
    /// Strips of the model that have this truss. Its supports are at their start.
    pub strips: Vec<String>,
    /// Local axis of the strip along which the second coordinate goes.
    pub across: Across,
    nodes: Vec<Object<NodeInput>>,
    pub bars: Vec<Object<BarInput>>,
    supports: Vec<String>,
    loads: Vec<Object<Entry>>,
    /// Cases and combinations that load it.
    pub strength: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Across {
    Y,
    Z,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeInput {
    id: String,
    /// Distances from the start of the strip along its axis, and from its axis, m.
    at: [f64; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BarInput {
    pub id: String,
    nodes: [String; 2],
    #[serde(default)]
    pub compression: f64,
    #[serde(default)]
    pub tension: f64,
}

/// Nodes in one plane normal to the axis, where the loads near it enter.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    /// Those that take the axial force and the moment, as a rigid plate would share them.
    nodes: Vec<String>,
    /// Those that take the shear in equal parts; `nodes` without this.
    #[serde(default)]
    shear: Vec<String>,
}

/// Axial force, shear, and couple `Σ N·c` at a plane of the strip, with `c` the distance from
/// the axis. The couple has the same sign in both local axes, unlike `My` and `Mz`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PlaneForce {
    pub axial: f64,
    pub shear: f64,
    pub couple: f64,
}

impl PlaneForce {
    /// From the forces `[N, Vy, Vz, T, My, Mz]` of a station.
    pub fn read(f: [f64; 6], across: Across) -> Self {
        let [shear, couple] = match across {
            Across::Y => [f[1], -f[5]],
            Across::Z => [f[2], f[4]],
        };
        Self {
            axial: f[0],
            shear,
            couple,
        }
    }

    /// The same force about a plane `distance` farther from the start.
    pub fn moved(self, distance: f64) -> Self {
        Self {
            couple: self.couple + distance * self.shear,
            ..self
        }
    }

    pub fn less(self, other: Self) -> Self {
        Self {
            axial: self.axial - other.axial,
            shear: self.shear - other.shear,
            couple: self.couple - other.couple,
        }
    }

    /// `[N, V, M]` with the signs of the results.
    pub fn local(self, across: Across) -> [f64; 3] {
        let sign = if across == Across::Y { -1.0 } else { 1.0 };
        // Adding zero turns −0 into 0.
        [self.axial, self.shear, sign * self.couple + 0.0]
    }
}

/// Nodes where loads enter, ready to share a force.
pub(crate) struct Gate {
    /// Distance of its plane from the start of the strip.
    pub at: f64,
    nodes: Vec<(usize, f64)>,
    shear: Vec<usize>,
}

impl Gate {
    /// Forces on the nodes that equal one at the plane of the gate.
    pub fn share(&self, force: PlaneForce) -> EResult<Vec<NodeForce>> {
        let count = self.nodes.len() as f64;
        let center = self.nodes.iter().map(|(_, c)| c).sum::<f64>() / count;
        let spread: f64 = self
            .nodes
            .iter()
            .map(|(_, c)| (c - center) * (c - center))
            .sum();
        let couple = force.couple - force.axial * center;
        let mut shared: Vec<NodeForce> = Vec::new();
        for (node, c) in &self.nodes {
            let bent = if spread > 0.0 {
                couple * (c - center) / spread
            } else {
                0.0
            };
            shared.push((*node, [force.axial / count + bent, 0.0]));
        }
        if spread == 0.0 {
            // What rounding leaves of a moment about the plane.
            let size = force.shear.abs() * self.at + force.axial.abs() * (self.at + center.abs());
            if couple.abs() > 1e-6 * size {
                return Err(invalid(format!(
                    "a moment of {couple:.4e} N·m enters at {} m, and its entry in `loads` needs two nodes apart to take it.",
                    self.at
                )));
            }
        }
        let each = force.shear / self.shear.len() as f64;
        shared.extend(self.shear.iter().map(|node| (*node, [0.0, each])));
        Ok(shared)
    }
}

/// A truss with its gates, from the start of the strip on.
pub(crate) struct Built {
    pub truss: Truss,
    pub gates: Vec<Gate>,
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: String) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

impl TrussInput {
    fn node(&self, id: &str) -> EResult<usize> {
        let found = self.nodes.iter().position(|n| n.0.id == id);
        found.ok_or_else(|| missing(format!("node {id} is missing.")))
    }

    pub fn build(&self) -> EResult<Built> {
        let bar = |Object(b): &Object<BarInput>| {
            Ok(TrussBar {
                nodes: [self.node(&b.nodes[0])?, self.node(&b.nodes[1])?],
                compression: b.compression,
                tension: b.tension,
            })
        };
        let bars = self.bars.iter().map(bar).collect::<EResult<_>>()?;
        let hold = |id: &String| Ok((self.node(id)?, [true, true]));
        let supports = self.supports.iter().map(hold).collect::<EResult<_>>()?;
        let truss = Truss::new(self.nodes.iter().map(|n| n.0.at).collect(), bars, supports)?;
        let mut gates = Vec::with_capacity(self.loads.len());
        for Object(entry) in &self.loads {
            gates.push(self.gate(entry)?);
        }
        gates.sort_by(|a, b| a.at.total_cmp(&b.at));
        if gates.windows(2).any(|pair| pair[0].at == pair[1].at) {
            return Err(invalid("two entries of `loads` are in the same plane."));
        }
        if gates.is_empty() {
            return Err(invalid("it needs at least one entry in `loads`."));
        }
        Ok(Built { truss, gates })
    }

    fn gate(&self, entry: &Entry) -> EResult<Gate> {
        let shear = if entry.shear.is_empty() {
            &entry.nodes
        } else {
            &entry.shear
        };
        let mut at = None;
        for id in entry.nodes.iter().chain(shear) {
            let x = self.nodes[self.node(id)?].0.at[0];
            if self.supports.contains(id) {
                return Err(invalid(format!("node {id} has a support and a load.")));
            }
            if *at.get_or_insert(x) != x {
                return Err(invalid(
                    "the nodes of an entry of `loads` need the same distance along the strip.",
                ));
            }
        }
        let place = |id: &String| self.node(id).map(|i| (i, self.nodes[i].0.at[1]));
        if entry.nodes.is_empty() {
            return Err(invalid("an entry of `loads` needs `nodes`."));
        }
        Ok(Gate {
            at: at.unwrap_or(0.0),
            nodes: entry.nodes.iter().map(place).collect::<EResult<_>>()?,
            shear: shear
                .iter()
                .map(|id| self.node(id))
                .collect::<EResult<_>>()?,
        })
    }

    fn check(&self, e: &Execution, known: Option<&[&str]>, spectrum: bool) -> EResult<()> {
        unique("node", self.nodes.iter().map(|n| &n.0.id))?;
        unique("bar", self.bars.iter().map(|b| &b.0.id))?;
        unique("strip", self.strips.iter())?;
        for entry in &self.loads {
            unique("node in `loads`:", entry.0.nodes.iter())?;
            unique("node in `shear`:", entry.0.shear.iter())?;
        }
        if self.strips.is_empty() || self.strength.is_empty() {
            return Err(invalid("it needs `strips` and `strength`."));
        }
        for id in &self.strips {
            let strip = e.strips.iter().find(|s| s.id == *id);
            let strip = strip.ok_or_else(|| missing(format!("strip {id} is missing.")))?;
            if strip.positions.first().is_some_and(|p| *p != 0.0) {
                return Err(invalid(format!("strip {id} needs a cut at position 0.")));
            }
        }
        named(known, &self.strength).map_err(missing)?;
        let built = self.build()?;
        if spectrum && built.gates.len() > 1 {
            return Err(invalid(
                "with a spectrum it takes one entry in `loads`, because the loads of each one do not act together: use one strip and one truss per story.",
            ));
        }
        Ok(())
    }
}

pub(crate) fn validate(
    e: &Execution,
    options: &Options,
    known: Option<&[&str]>,
    spectrum: bool,
) -> EResult<()> {
    unique("truss", options.trusses.iter().map(|t| &t.0.id))?;
    for (i, Object(truss)) in options.trusses.iter().enumerate() {
        truss
            .check(e, known, spectrum)
            .map_err(within(format!("concrete_design.trusses[{i}]")))?;
    }
    Ok(())
}
