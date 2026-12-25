//! `piles`: soil profiles, single piles, and groups under a rigid cap.
//!
//! Here are the input and its checks: [`soil`] has the ground and the methods of capacity,
//! [`single`] one pile, and [`group`] the cap. [`crate::run`] finds the results. The method needs
//! no structure. The loads of a group are apart from it, in `group_loads`; as `piles` of
//! [`crate::foundations`], the reactions of the structure take their place, by [`supports`].
mod concrete;
mod group;
mod single;
mod soil;
mod supports;

use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::optional;
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use serde::Deserialize;

pub(crate) use concrete::{Concrete, StrutConcrete};
pub(crate) use group::{BlockInput, Group, GroupLoad, Model};
pub(crate) use single::{Pile, PileLoad};
pub(crate) use soil::{Estimate, Soil};
pub(crate) use supports::{turned, GroupSupport};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    #[serde(default)]
    pub soils: Vec<Object<Soil>>,
    #[serde(default)]
    pub piles: Vec<Object<Pile>>,
    #[serde(default)]
    pub groups: Vec<Object<Group>>,
    /// Materials and sections for the `concrete` of the groups.
    #[serde(default, deserialize_with = "optional")]
    pub concrete_design: Option<Object<crate::concrete_sections::Options>>,
    /// Only in the method.
    #[serde(default)]
    pub group_loads: Vec<Object<GroupLoads>>,
    /// Only in `foundations`.
    #[serde(default)]
    pub group_supports: Vec<Object<GroupSupport>>,
}

/// Loads of one group.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroupLoads {
    group: String,
    loads: Vec<Object<GroupLoad>>,
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// The loads with these names, or all of them without names.
fn chosen<'a, T>(
    all: &'a [Object<T>],
    id: fn(&T) -> &String,
    names: Option<&[String]>,
) -> EResult<Vec<&'a T>> {
    let Some(names) = names else {
        return Ok(all.iter().map(|l| &l.0).collect());
    };
    let find = |name: &String| {
        let mut found = all.iter().map(|l| &l.0);
        found
            .find(|l| id(l) == name)
            .ok_or_else(|| missing(format!("load {name} is missing.")))
    };
    names.iter().map(find).collect()
}

/// Resistance factor that is 1 unless given.
fn factor(value: Option<f64>, name: &str) -> EResult<f64> {
    let value = value.unwrap_or(1.0);
    if value > 0.0 && value.is_finite() {
        Ok(value)
    } else {
        Err(invalid(format!("`{name}` must be strictly positive.")))
    }
}

impl Options {
    pub fn soil(&self, id: &str) -> EResult<&Soil> {
        let found = self.soils.iter().find(|s| s.0.id == id);
        let found = found.ok_or_else(|| missing(format!("soil {id} is missing.")))?;
        Ok(&found.0)
    }

    pub fn pile(&self, id: &str) -> EResult<&Pile> {
        let found = self.piles.iter().find(|p| p.0.id == id);
        let found = found.ok_or_else(|| missing(format!("pile {id} is not in `piles`.")))?;
        Ok(&found.0)
    }

    pub fn loads(&self, group: &str) -> &[Object<GroupLoad>] {
        let found = self.group_loads.iter().find(|l| l.0.group == group);
        found.map_or(&[], |l| &l.0.loads)
    }

    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let piles = self.piles.iter().map(|p| p.0.rows());
        let groups = self.groups.iter().map(|Object(g)| {
            let supports = self.group_supports.iter().filter(|s| s.0.group == g.id);
            let reactions: usize = supports.map(|s| s.0.loads.len()).sum();
            let loads = self.loads(&g.id).len() + reactions;
            loads.saturating_mul(1 + g.piles.len())
        });
        piles.chain(groups).fold(0, usize::saturating_add)
    }

    fn check(&self) -> EResult<()> {
        if !self.group_supports.is_empty() {
            return Err(invalid(
                "`group_supports` is for the `piles` of `foundations`; here a group has `group_loads`.",
            ));
        }
        self.check_lists(|id| self.loads(id))
    }

    /// Everything but where the loads come from; `loads` gives those of a group.
    fn check_lists<'a>(&self, loads: impl Fn(&str) -> &'a [Object<GroupLoad>]) -> EResult<()> {
        if self.piles.is_empty() && self.groups.is_empty() {
            return Err(invalid("it needs `piles`, `groups`, or both."));
        }
        unique("soil", self.soils.iter().map(|s| &s.0.id))?;
        unique("pile", self.piles.iter().map(|p| &p.0.id))?;
        unique("group", self.groups.iter().map(|g| &g.0.id))?;
        unique(
            "loads of group",
            self.group_loads.iter().map(|l| &l.0.group),
        )?;
        if let Some(Object(design)) = &self.concrete_design {
            crate::retaining_walls::check_design(design)
                .map_err(within("concrete_design".into()))?;
        }
        for Object(soil) in &self.soils {
            soil.check().map_err(within(format!("soil {}", soil.id)))?;
        }
        for Object(pile) in &self.piles {
            pile.check(self)
                .map_err(within(format!("pile {}", pile.id)))?;
        }
        for Object(loads) in &self.group_loads {
            if !self.groups.iter().any(|g| g.0.id == loads.group) {
                return Err(missing(format!(
                    "`group_loads` names group {}, which is not in `groups`.",
                    loads.group
                )));
            }
        }
        for Object(group) in &self.groups {
            group
                .check(self, loads(&group.id))
                .map_err(within(format!("group {}", group.id)))?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::Piles {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "piles requires an empty structural model, cases, and combinations.",
        ));
    }
    options.check().map_err(within("piles".into()))
}
