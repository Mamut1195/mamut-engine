//! Supports of a structure over the columns of a group, for the `piles` of `foundations`.
use super::group::GroupLoad;
use super::{invalid, missing, Group, Options};
use crate::concrete_line::dot;
use crate::concrete_members::named;
use crate::concrete_sections::{unique, within};
use crate::extensions::optional;
use crate::foundations::{self, first, held, horizontal, place, LEVEL};
use crate::input::{Execution, Object};
use engine_core::EResult;
use engine_geo::pile::group::Load;
use serde::Deserialize;

/// The reactions that a group takes. Its axes are those of the model turned about Z.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroupSupport {
    pub group: String,
    pub columns: Vec<Object<Under>>,
    /// Direction of its x.
    #[serde(default = "first")]
    along: [f64; 3],
    /// Cases and combinations whose reactions load it.
    pub loads: Vec<String>,
}

/// A column of the group, at the node of a support.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Under {
    /// Needed with several.
    #[serde(default, deserialize_with = "optional")]
    pub column: Option<String>,
    pub node: u32,
}

impl GroupSupport {
    /// Directions of the axes of the group in those of the model.
    pub fn axes(&self) -> EResult<[[f64; 3]; 3]> {
        horizontal(self.along)
    }

    fn check(&self, e: &Execution, group: &Group, known: Option<&[&str]>) -> EResult<()> {
        let axes = self.axes()?;
        if self.loads.is_empty() {
            return Err(invalid("it needs `loads`."));
        }
        named(known, &self.loads).map_err(missing)?;
        unique("load", self.loads.iter())?;
        let mut over = vec![false; group.columns.len()];
        let mut start: Option<([f64; 3], [f64; 3])> = None;
        for Object(under) in &self.columns {
            held(e, under.node, "group")?;
            let index = group.column(under.column.as_deref())?;
            let column = &group.columns[index].0;
            if std::mem::replace(&mut over[index], true) {
                return Err(invalid(format!("column {} is there twice.", column.id)));
            }
            let node = place(e, under.node)?;
            let (from, at) = *start.get_or_insert((node, column.at));
            let arm = [0, 1, 2].map(|i| node[i] - from[i]);
            let apart = |i: usize| (dot(arm, axes[i]) - (column.at[i] - at[i])).abs() > LEVEL;
            if (0..3).any(apart) {
                return Err(invalid(format!(
                    "node {} is not where column {} is from the first one.",
                    under.node, column.id
                )));
            }
        }
        if let Some(i) = over.iter().position(|o| !o) {
            return Err(missing(format!(
                "column {} needs its node.",
                group.columns[i].0.id
            )));
        }
        Ok(())
    }
}

impl Options {
    pub fn support(&self, group: &str) -> EResult<&GroupSupport> {
        let found = self.group_supports.iter().find(|s| s.0.group == group);
        let found =
            found.ok_or_else(|| missing(format!("group {group} needs `group_supports`.")))?;
        Ok(&found.0)
    }

    pub fn check_supports(
        &self,
        e: &Execution,
        all: &foundations::Options,
        known: Option<&[&str]>,
    ) -> EResult<()> {
        if !self.group_loads.is_empty() {
            return Err(invalid(
                "`group_loads` is for the method `piles`; here the reactions of `group_supports` load a group.",
            ));
        }
        if self.groups.is_empty() {
            return Err(invalid("it needs `groups`."));
        }
        unique(
            "supports of group",
            self.group_supports.iter().map(|s| &s.0.group),
        )?;
        let mut taken: Vec<u32> = all.footings.iter().flat_map(|f| f.0.nodes()).collect();
        for Object(support) in &self.group_supports {
            let place = within(format!("supports of group {}", support.group));
            let found = self.groups.iter().find(|g| g.0.id == support.group);
            let group = found.ok_or_else(|| place(missing("it is not in `groups`.")))?;
            support.check(e, &group.0, known).map_err(&place)?;
            for Object(under) in &support.columns {
                if taken.contains(&under.node) {
                    let text = format!("node {} has another foundation.", under.node);
                    return Err(place(invalid(text)));
                }
                taken.push(under.node);
            }
        }
        // Only their names matter before the analysis.
        let mut named = Vec::with_capacity(self.groups.len());
        for Object(group) in &self.groups {
            let loads = self.support(&group.id)?.loads.iter();
            let loads = loads.map(|id| Object(GroupLoad::new(id, 1.0, vec![])));
            named.push((group.id.as_str(), loads.collect::<Vec<_>>()));
        }
        self.check_lists(|id| {
            let found = named.iter().find(|(group, _)| *group == id);
            found.map_or(&[], |(_, loads)| loads.as_slice())
        })
    }
}

/// Load on a column from the opposite of its reactions `[Fx, Fy, Fz, Mx, My, Mz]`.
pub(crate) fn turned(axes: &[[f64; 3]; 3], forces: &[f64]) -> Load {
    let part = |from: usize| {
        let v = [forces[from], forces[from + 1], forces[from + 2]];
        axes.map(|axis| dot(axis, v))
    };
    Load {
        force: part(0),
        moment: part(3),
    }
}
