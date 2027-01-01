//! What `nonlinear` of `timeHistory` can give of each instant: states, and the energy of groups.
use super::{check_ids, check_members, invalid, missing, Damper, PartDamping};
use crate::analysis_input::TimeHistory;
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError, EntityRef, MemberId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// States that are written in time.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Histories {
    /// Instants from each one written to the next.
    #[serde(default = "one")]
    pub every: usize,
    #[serde(default)]
    pub hinges: Vec<Object<HingePlace>>,
    #[serde(default)]
    pub isolators: Vec<u32>,
    #[serde(default)]
    pub stories: bool,
}

fn one() -> usize {
    1
}

/// End of a member with a hinge.
#[derive(Clone, Copy, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub(crate) struct HingePlace {
    pub member: u32,
    pub end: HingeEnd,
}

/// End of a member that has a plastic hinge.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum HingeEnd {
    /// At the first node.
    I,
    /// At the second node.
    J,
}

impl HingeEnd {
    fn name(self) -> &'static str {
        match self {
            Self::I => "i",
            Self::J => "j",
        }
    }
}

/// Parts whose energy is counted together.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EnergyGroup {
    pub id: String,
    #[serde(default)]
    pub members: Vec<u32>,
    #[serde(default)]
    pub shells: Vec<u32>,
    #[serde(default)]
    pub dampers: Vec<String>,
}

impl EnergyGroup {
    /// Its share of the damping of some parts.
    pub fn damping(&self, parts: &[Object<PartDamping>]) -> Vec<Object<PartDamping>> {
        let both = |all: &[u32], own: &[u32]| -> Vec<u32> {
            all.iter().copied().filter(|id| own.contains(id)).collect()
        };
        let share = |Object(part): &Object<PartDamping>| {
            Object(PartDamping {
                members: both(&part.members, &self.members),
                shells: both(&part.shells, &self.shells),
                ..*part
            })
        };
        parts.iter().map(share).collect()
    }
}

impl Histories {
    fn validate(&self, e: &Execution) -> EResult<()> {
        if self.every == 0 {
            return Err(invalid("histories: `every` is 1 or more."));
        }
        if self.hinges.is_empty() && self.isolators.is_empty() && !self.stories {
            return Err(invalid(
                "histories: give `hinges`, `isolators`, or `stories`; it asks for nothing.",
            ));
        }
        if self.stories && e.stories.stories.is_empty() {
            return Err(invalid("histories: the model has no `stories`."));
        }
        let repeated = |message: String| Err(EngineError::new("ENG-E-0002", message));
        let mut seen = BTreeSet::new();
        for Object(place) in &self.hinges {
            let HingePlace { member, end } = *place;
            check_members(e, "histories", [&member])?;
            let mut beams = e.model.members.iter().zip(&e.elements);
            let own = beams.find(|(m, _)| m.id == MemberId(member));
            let side = usize::from(end == HingeEnd::J);
            if own.is_none_or(|(_, beam)| beam.hinges[side].is_none()) {
                let mut error = invalid(format!(
                    "histories: member {member} has no hinge at its end {}.",
                    end.name()
                ));
                error.entities.push(EntityRef::Member(MemberId(member)));
                return Err(error);
            }
            if !seen.insert(*place) {
                return repeated(format!(
                    "histories: the end {} of member {member} is repeated.",
                    end.name()
                ));
            }
        }
        let mut seen = BTreeSet::new();
        for id in &self.isolators {
            if !e.isolators.iter().any(|i| i.id == *id) {
                return Err(missing(format!("histories: isolator {id} does not exist.")));
            }
            if !seen.insert(id) {
                return repeated(format!("histories: isolator {id} is repeated."));
            }
        }
        Ok(())
    }

    /// Instants written of `steps`: one of each `every`, and the last one.
    fn kept(&self, steps: usize) -> usize {
        steps.saturating_sub(1).div_ceil(self.every.max(1)) + 1
    }
}

fn check_groups<'a>(
    e: &Execution,
    groups: &[Object<EnergyGroup>],
    dampers: impl Iterator<Item = &'a Damper>,
) -> EResult<()> {
    check_ids("energy_groups", groups.iter().map(|g| &g.0.id))?;
    let known: BTreeSet<_> = dampers.map(|d| d.id.as_str()).collect();
    let mut taken = BTreeSet::new();
    for Object(group) in groups {
        let place = format!("energy_groups {}", group.id);
        if group.members.is_empty() && group.shells.is_empty() && group.dampers.is_empty() {
            return Err(invalid(format!(
                "{place}: it needs `members`, `shells`, or `dampers`."
            )));
        }
        check_members(e, &place, &group.members)?;
        for id in &group.shells {
            if !e.shells.iter().any(|s| s.id == *id) {
                return Err(missing(format!("{place}: shell {id} does not exist.")));
            }
        }
        for id in &group.dampers {
            if !known.contains(id.as_str()) {
                return Err(missing(format!("{place}: damper {id} does not exist.")));
            }
        }
        let members = group.members.iter().map(|id| format!("member {id}"));
        let shells = group.shells.iter().map(|id| format!("shell {id}"));
        let dampers = group.dampers.iter().map(|id| format!("damper {id}"));
        for part in members.chain(shells).chain(dampers) {
            if taken.contains(&part) {
                return Err(invalid(format!(
                    "{place}: {part} is already in a group, and each one goes in one at most."
                )));
            }
            taken.insert(part);
        }
    }
    Ok(())
}

/// Checks what `nonlinear` asks of each instant, and that it fits in the results.
pub(super) fn validate(e: &Execution, o: &TimeHistory) -> EResult<()> {
    let Some(Object(own)) = &o.nonlinear else {
        return Ok(());
    };
    if own.rotation_limit.is_some_and(|limit| limit <= 0.0) {
        return Err(invalid(
            "timeHistory: `rotation_limit` is an angle above zero, in rad.",
        ));
    }
    let linear = o.direct.iter().flat_map(|d| &d.0.dampers);
    let dampers = linear.chain(&own.dampers).map(|d| &d.0);
    let groups = own.energy_groups.as_deref().unwrap_or(&[]);
    check_groups(e, groups, dampers)?;
    let steps = o.step_count();
    let mut rows = 0_usize;
    if let Some(Object(histories)) = &own.histories {
        histories.validate(e)?;
        let stories = if histories.stories {
            e.stories.stories.len()
        } else {
            0
        };
        let items = histories.hinges.len() + histories.isolators.len() + stories;
        rows = histories.kept(steps).saturating_mul(items);
    }
    if own.histories.is_none() && groups.is_empty() {
        return Ok(());
    }
    let each = o.history_nodes.len() + o.history_members.len() + groups.len();
    let rows = rows.saturating_add(steps.saturating_mul(each));
    if rows > crate::MAX_RESULT_ROWS {
        return Err(invalid(format!(
            "timeHistory: what is asked of each instant takes {rows} rows, and the results have at most {}. Ask for fewer hinges, isolators, stories, nodes, members, or groups, or for a greater `every`.",
            crate::MAX_RESULT_ROWS
        ))
        .with("limit", "MAX_RESULT_ROWS")
        .with("requested_rows", rows)
        .with("available_rows", crate::MAX_RESULT_ROWS));
    }
    Ok(())
}
