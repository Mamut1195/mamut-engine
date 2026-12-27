//! Forces that several pieces bring to a node, which must leave nothing.
use super::{invalid, missing, named, Object, Options, Piece};
use crate::extensions::{nonempty, optional};
use engine_connections::balance::{resultant, Brought};
use engine_core::math;
use engine_core::EResult;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Balance {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Largest force, N, and moment, N·m, that can be left.
    #[serde(default, deserialize_with = "optional")]
    force: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    moment: Option<f64>,
    #[serde(default)]
    pub actions: Vec<Object<Forces>>,
}

/// Those that act at the same time.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Forces {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    forces: Vec<Object<NodeForce>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeForce {
    #[serde(default)]
    force: [f64; 3],
    #[serde(default)]
    moment: [f64; 3],
    /// From the node, m.
    #[serde(default)]
    at: [f64; 3],
}

impl Balance {
    /// What the forces of an action leave, and whether it is within the limits.
    pub fn left(&self, action: &Forces) -> EResult<(Brought, bool)> {
        let all = action.forces.iter().map(|Object(own)| Brought {
            force: own.force,
            moment: own.moment,
            at: own.at,
        });
        let left = resultant(&all.collect::<Vec<_>>())?;
        let within = |limit: Option<f64>, [x, y, z]: [f64; 3]| {
            limit.is_none_or(|most| math::hypot(math::hypot(x, y), z) <= most)
        };
        let meets = within(self.force, left.force) && within(self.moment, left.moment);
        Ok((left, meets))
    }
}

named!(Balance);

impl Piece for Balance {
    fn id(&self) -> &String {
        self.names().0
    }
    fn actions(&self) -> Vec<&String> {
        self.names().1
    }
    fn check(&self, _: &Options) -> EResult<()> {
        if self.force.iter().chain(&self.moment).any(|v| *v < 0.0) {
            return Err(invalid(
                "the largest `force` and `moment` that can be left are not negative.",
            ));
        }
        for Object(action) in &self.actions {
            if action.forces.is_empty() {
                return Err(missing(format!(
                    "action {}: give the `forces` that reach the node.",
                    action.id
                )));
            }
            self.left(action)?;
        }
        Ok(())
    }
}
