//! Strips (`model.strips`): members and shells read as one bar. Input and construction.
use crate::concrete_line::unit;
use crate::input::Execution;
use crate::stories::check_parts;
use engine_analysis::strips::{Strip as Cut, Strips};
use engine_core::{Dim, EResult, EngineError, MemberId, NodeId};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Strip {
    pub id: String,
    #[serde(default)]
    pub members: Vec<u32>,
    #[serde(default)]
    pub shells: Vec<u32>,
    pub from: [f64; 3],
    pub to: [f64; 3],
    /// Reference for local z; by default global Z, or X for a vertical strip.
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub orientation: Option<[f64; 3]>,
    /// All the lines of nodes without this.
    #[serde(default)]
    pub positions: Vec<f64>,
}

impl Strip {
    /// Direction and length of its axis.
    pub fn axis(&self) -> ([f64; 3], f64) {
        unit([0, 1, 2].map(|i| self.to[i] - self.from[i]))
    }

    /// Whether its stations cover all its length.
    pub fn whole(&self) -> bool {
        let ends = [self.positions.first(), self.positions.last()];
        self.positions.is_empty() || ends == [Some(&0.0), Some(&1.0)]
    }

    pub fn orientation(&self) -> [f64; 3] {
        let vertical = self.axis().0[2].abs() > 1.0 - 1e-9;
        let usual = if vertical {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        self.orientation.unwrap_or(usual)
    }
}

/// Rows of the results in each case; an invalid strip has none, and `validate` tells why.
pub(crate) fn rows(e: &Execution) -> usize {
    build(e).map_or(0, |strips| strips.stations())
}

pub(crate) fn build(e: &Execution) -> EResult<Strips> {
    let joints = crate::concrete_punching::joints(e)?;
    if e.strips.is_empty() && joints.is_empty() {
        return Ok(Strips::default());
    }
    if e.model.nodes.iter().any(|n| n.dim != Dim::D3) {
        return Err(EngineError::new(
            "ENG-E-0010",
            "model.strips needs a model in space.",
        ));
    }
    let points: BTreeMap<_, _> = e
        .model
        .nodes
        .iter()
        .map(|n| (n.id, n.coordinates))
        .collect();
    let mut nodes: BTreeMap<u32, Vec<NodeId>> = BTreeMap::new();
    for m in &e.model.members {
        nodes.insert(m.id.0, m.nodes.to_vec());
    }
    for s in &e.springs {
        nodes.insert(s.id, s.nodes.iter().copied().map(NodeId).collect());
    }
    for i in &e.isolators {
        nodes.insert(i.id, i.nodes.iter().copied().map(NodeId).collect());
    }
    for s in &e.shells {
        nodes.insert(s.id, s.nodes.iter().copied().map(NodeId).collect());
    }
    let missing = |text: String| EngineError::new("ENG-E-0003", text);
    let mut strips = Vec::with_capacity(e.strips.len());
    for strip in &e.strips {
        check_parts(e, "Strip", &strip.id, &strip.members, &strip.shells)?;
        let mut parts = Vec::with_capacity(strip.members.len() + strip.shells.len());
        for id in strip.members.iter().chain(&strip.shells) {
            let own = nodes
                .get(id)
                .ok_or_else(|| missing(format!("Strip {}: member {id} is missing.", strip.id)))?;
            let mut at = Vec::with_capacity(own.len());
            for node in own {
                at.push(*points.get(node).ok_or_else(|| {
                    missing(format!("Strip {}: node {} is missing.", strip.id, node.0))
                })?);
            }
            parts.push((MemberId(*id), at));
        }
        strips.push(Cut {
            id: strip.id.clone(),
            parts,
            ends: [strip.from, strip.to],
            orientation: strip.orientation(),
            positions: strip.positions.clone(),
        });
    }
    Strips::new(&strips)?.with_joints(&joints)
}
