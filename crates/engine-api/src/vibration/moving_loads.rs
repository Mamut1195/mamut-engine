//! Data of `movingLoads`: trains of forces along a line of members.
use super::{
    check_ids, check_members, check_nodes, invalid, missing, modal_damping, mode_count,
    RayleighInput,
};
use crate::analysis_input::{mass_source, CaseFactor, MassSource};
use crate::extensions::optional;
use crate::input::{Component, Execution, Object};
use engine_analysis::dynamics::moving::Axle;
use engine_core::EResult;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    /// Members in a row.
    pub line: Vec<u32>,
    pub direction: [f64; 3],
    /// Greatest distance between positions of a force, m.
    pub spacing: f64,
    trains: Vec<Object<Train>>,
    pub crossings: Vec<Object<Crossing>>,
    #[serde(default)]
    pub controls: Vec<Object<Control>>,
    #[serde(default, deserialize_with = "optional")]
    pub dynamic: Option<Object<Dynamic>>,
    #[serde(default)]
    pub history_nodes: Vec<u32>,
    #[serde(default)]
    pub static_loads: Vec<Object<CaseFactor>>,
    #[serde(default, deserialize_with = "mass_source")]
    pub mass_source: Option<Object<MassSource>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Train {
    id: String,
    /// `[offset behind the first force, force]`.
    axles: Vec<[f64; 2]>,
}

/// A train that crosses the line; without a speed, statically.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Crossing {
    pub id: String,
    pub train: String,
    #[serde(default, deserialize_with = "optional")]
    pub speed: Option<f64>,
}

/// Value whose extremes give cases where all the others act with it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Control {
    pub id: String,
    #[serde(default, deserialize_with = "optional")]
    member: Option<u32>,
    #[serde(default, deserialize_with = "optional")]
    position: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    force: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    node: Option<u32>,
    #[serde(default, deserialize_with = "optional")]
    dof: Option<Component>,
}

pub(crate) enum Place {
    /// Member, x/L, and component of `[N, Vy, Vz, T, My, Mz]`.
    Section(u32, f64, usize),
    /// Node and component of its displacement.
    Node(u32, usize),
}

/// What only the crossings with a speed need.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Dynamic {
    pub mode_count: usize,
    pub mass_kind: String,
    #[serde(default, deserialize_with = "optional")]
    pub damping: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub mode_damping: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "optional")]
    pub rayleigh: Option<Object<RayleighInput>>,
    pub time_step: f64,
    /// Time after the last force leaves, s.
    pub tail: f64,
}

const FORCES: [&str; 6] = ["N", "Vy", "Vz", "T", "My", "Mz"];
const COMPONENTS: [&str; 6] = ["Ux", "Uy", "Uz", "Rx", "Ry", "Rz"];

impl Place {
    /// Name of the value.
    pub fn component(&self) -> &'static str {
        match *self {
            Self::Section(_, _, k) => FORCES[k],
            Self::Node(_, k) => COMPONENTS[k],
        }
    }
}

impl Control {
    pub fn place(&self) -> EResult<Place> {
        let force = self.force.as_ref();
        let force = force.and_then(|f| FORCES.iter().position(|name| name == f));
        match (self.member, self.position, force, self.node, self.dof) {
            (Some(member), Some(x), Some(force), None, None) if (0.0..=1.0).contains(&x) => {
                Ok(Place::Section(member, x, force))
            }
            (None, None, None, Some(node), Some(dof)) if self.force.is_none() => {
                Ok(Place::Node(node, dof.dof().index()))
            }
            _ => Err(invalid(format!(
                "control {}: it needs `member`, `position` from 0 to 1, and `force`, one of {}; or `node` and `dof`.",
                self.id,
                FORCES.join(", ")
            ))),
        }
    }
}

/// Names of the cases `maximum` and `minimum` of a crossing, or of one of its controls.
pub(crate) fn cases(crossing: &str, control: Option<&str>) -> [String; 2] {
    ["maximum", "minimum"].map(|name| match control {
        Some(control) => format!("{crossing}:{control}:{name}"),
        None => format!("{crossing}:{name}"),
    })
}

impl Options {
    pub fn axles(&self, train: &str) -> EResult<Vec<Axle>> {
        let found = self.trains.iter().find(|t| t.0.id == train);
        let Some(Object(found)) = found else {
            return Err(missing(format!("crossings: train {train} does not exist.")));
        };
        let axles = found.axles.iter();
        Ok(axles
            .map(|&[offset, force]| Axle { offset, force })
            .collect())
    }

    /// Steps of a crossing, more or less, for the limit on the results.
    fn steps(&self, e: &Execution, crossing: &Crossing) -> f64 {
        let mut length = 0.0;
        for id in &self.line {
            let member = e.model.members.iter().find(|m| m.id.0 == *id);
            let ends = member.map(|m| {
                m.nodes
                    .map(|n| e.model.nodes.iter().find(|node| node.id == n))
            });
            if let Some([Some(a), Some(b)]) = ends {
                let d = [0, 1, 2].map(|i| b.coordinates[i] - a.coordinates[i]);
                length += d.iter().map(|v| v.abs()).sum::<f64>();
            }
        }
        let axles = self.axles(&crossing.train).unwrap_or_default();
        match (crossing.speed, &self.dynamic) {
            (Some(speed), Some(Object(d))) => {
                let longest = axles.iter().fold(0.0, |a: f64, b| a.max(b.offset));
                ((length + longest) / speed + d.tail) / d.time_step
            }
            _ => (length / self.spacing + self.line.len() as f64) * axles.len() as f64,
        }
    }

    pub fn rows(&self, e: &Execution, case: usize) -> usize {
        let cases = self.crossings.len() * (2 + 2 * self.controls.len());
        let histories = self.crossings.iter().map(|c| self.steps(e, &c.0));
        let histories = histories.sum::<f64>() * self.history_nodes.len() as f64;
        case.saturating_mul(cases).max(histories as usize)
    }
}

pub(super) fn validate(e: &Execution, o: &Options) -> EResult<()> {
    if o.line.is_empty() || o.spacing <= 0.0 || o.direction == [0.0; 3] {
        return Err(invalid(
            "movingLoads needs `line`, members in a row, `direction`, that of the forces, and a positive `spacing`, m.",
        ));
    }
    check_members(e, "line", &o.line)?;
    if o.crossings.is_empty() {
        return Err(invalid(
            "movingLoads needs `crossings`: a train and its speed.",
        ));
    }
    check_ids("trains", o.trains.iter().map(|t| &t.0.id))?;
    check_ids("crossings", o.crossings.iter().map(|c| &c.0.id))?;
    check_ids("controls", o.controls.iter().map(|c| &c.0.id))?;
    for Object(train) in &o.trains {
        if train.axles.is_empty() || train.axles.iter().any(|a| a[0] < 0.0) {
            return Err(invalid(format!(
                "train {}: it needs `axles` [offset, force], and no offset, the distance behind the first force, is negative.",
                train.id
            )));
        }
    }
    for Object(crossing) in &o.crossings {
        o.axles(&crossing.train)?;
        let still = crossing.speed.is_some_and(|v| v <= 0.0);
        if still || (crossing.speed.is_some() && o.dynamic.is_none()) {
            return Err(invalid(format!(
                "crossing {}: `speed` is positive, m/s, and needs `dynamic`; leave it out for a static crossing.",
                crossing.id
            )));
        }
    }
    for Object(control) in &o.controls {
        let place = format!("control {}", control.id);
        match control.place()? {
            Place::Section(member, ..) => check_members(e, &place, [&member])?,
            Place::Node(node, _) => check_nodes(e, &place, [&node])?,
        }
    }
    // `a:b` could be a crossing, or the control b of the crossing a.
    let controls = || o.controls.iter().map(|c| Some(c.0.id.as_str()));
    let crossings = o.crossings.iter().map(|c| c.0.id.as_str());
    let names: Vec<_> = crossings
        .flat_map(|id| {
            std::iter::once(None)
                .chain(controls())
                .map(move |c| cases(id, c))
        })
        .flatten()
        .collect();
    check_ids("cases of the crossings and their controls", &names)?;
    check_nodes(e, "history_nodes", &o.history_nodes)?;
    if let Some(Object(d)) = &o.dynamic {
        mode_count(Some(d.mode_count))?;
        modal_damping(d.damping, d.mode_damping.as_ref(), d.rayleigh.as_ref())?;
        if d.time_step <= 0.0 || d.tail < 0.0 {
            return Err(invalid(
                "dynamic: `time_step` is positive and `tail` is not negative, s.",
            ));
        }
    }
    Ok(())
}
