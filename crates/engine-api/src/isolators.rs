//! Seismic isolators (`model.isolators`).
use crate::extensions::{invalid, optional};
use crate::input::Execution;
use engine_contracts::Element;
use engine_core::{Dim, Dof, EResult, EngineError, NodeId};
use engine_elements_spring::isolator::{Isolator, IsolatorKind, IsolatorParams};
use serde::Deserialize;

pub(crate) const KIND: &str = "isolator";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    pub id: u32,
    pub nodes: Vec<u32>,
    kind: String,
    vertical_stiffness: f64,
    #[serde(default, deserialize_with = "optional")]
    tension_stiffness: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    stiffness: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    initial_stiffness: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    strength: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    radius: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    friction: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    moment_at_bottom: Option<f64>,
}

impl Input {
    pub fn build(&self, e: &Execution) -> EResult<Box<dyn Element>> {
        let given = (
            self.stiffness,
            self.initial_stiffness,
            self.strength,
            self.radius,
            self.friction,
        );
        let kind = match (self.kind.as_str(), given) {
            ("rubber", (Some(stiffness), None, None, None, None)) => {
                IsolatorKind::Rubber { stiffness }
            }
            ("lead_rubber", (Some(stiffness), Some(initial_stiffness), Some(strength), None, None)) => {
                IsolatorKind::LeadRubber {
                    stiffness,
                    initial_stiffness,
                    strength,
                }
            }
            (
                "friction_pendulum",
                (None, Some(initial_stiffness), None, Some(radius), Some(friction)),
            ) => IsolatorKind::FrictionPendulum {
                radius,
                friction,
                initial_stiffness,
            },
            _ => {
                return Err(invalid(
                    "Isolator: rubber takes `stiffness`; lead_rubber, `stiffness`, `initial_stiffness`, and `strength`; friction_pendulum, `radius`, `friction`, and `initial_stiffness`; and none of the others.",
                ))
            }
        };
        let slides = matches!(kind, IsolatorKind::FrictionPendulum { .. });
        let tension = if slides { 0.0 } else { self.vertical_stiffness };
        let params = IsolatorParams {
            kind,
            vertical_stiffness: self.vertical_stiffness,
            tension_stiffness: self.tension_stiffness.unwrap_or(tension),
            moment_at_bottom: self.moment_at_bottom.unwrap_or(0.5),
        };
        let grounded = match self.nodes.as_slice() {
            [_] => true,
            [low, high] if low != high => false,
            _ => return Err(invalid("Isolator: one or two distinct nodes are required.")),
        };
        let isolator = Isolator::new(params, grounded)?;
        let mut coords = Vec::new();
        for id in &self.nodes {
            let node = e.model.nodes.iter().find(|n| n.id == NodeId(*id));
            let node = node.ok_or_else(|| {
                EngineError::new("ENG-E-0003", format!("Isolator: node {id} does not exist."))
            })?;
            let all = isolator.dofs_per_node();
            if node.dim != Dim::D3 || all.iter().any(|dof: &Dof| !node.dofs.contains(dof)) {
                return Err(invalid(
                    "Isolator: its nodes are D3, with their six degrees of freedom.",
                ));
            }
            coords.push(node.coordinates);
        }
        isolator.check_place(&coords)?;
        Ok(Box::new(isolator))
    }
}
