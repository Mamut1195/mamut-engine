//! Stories and groups (`model.stories`, `model.groups`): input, construction, and results.
//! [`crate::strips`] has the cuts along any direction.
use crate::{input::Execution, input::Object, run::Backend};
use engine_analysis::stories::{
    CutArea, CutForces, CutPoints, Stories, StoryGroup, StoryLevels, StoryPart, StoryResult,
};
use engine_assembly::{DofMap, LinearSystem};
use engine_core::{Dim, EResult, EngineError, MemberId, NodeId};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Story {
    pub id: String,
    pub bottom: f64,
    pub top: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Group {
    pub id: String,
    #[serde(default)]
    pub members: Vec<u32>,
    #[serde(default)]
    pub shells: Vec<u32>,
    /// First axis of its forces; global axes without it.
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub along: Option<[f64; 3]>,
}

/// `model.stories` and `model.groups`.
#[derive(Default)]
pub(crate) struct Input {
    pub stories: Vec<Story>,
    pub groups: Vec<Group>,
}

impl Input {
    pub fn new(stories: Vec<Object<Story>>, groups: Vec<Object<Group>>) -> Self {
        Self {
            stories: stories.into_iter().map(|Object(s)| s).collect(),
            groups: groups.into_iter().map(|Object(g)| g).collect(),
        }
    }

    /// Rows of the results in each case.
    pub fn rows(&self) -> usize {
        self.stories.len().saturating_mul(1 + self.groups.len())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let input = &e.stories;
    if input.stories.is_empty() && input.groups.is_empty() {
        return Ok(());
    }
    build(e).map(|_| ())
}

/// Members and shells share one sequence of ids, so a wrong list would pass unnoticed.
pub(crate) fn check_parts(
    e: &Execution,
    kind: &str,
    id: &str,
    members: &[u32],
    shells: &[u32],
) -> EResult<()> {
    let is_shell = |part: &u32| e.shells.iter().any(|s| s.id == *part);
    let wrong = |text: String| {
        Err(EngineError::new(
            "ENG-E-0003",
            format!("{kind} {id}: {text}"),
        ))
    };
    if let Some(part) = shells.iter().find(|part| !is_shell(part)) {
        return wrong(format!("shell {part} is missing."));
    }
    if let Some(part) = members.iter().find(|part| is_shell(part)) {
        return wrong(format!("{part} is a shell, not a member."));
    }
    Ok(())
}

pub(crate) fn build(e: &Execution) -> EResult<Stories> {
    let input = &e.stories;
    if input.stories.is_empty() && input.groups.is_empty() {
        return Ok(Stories::default());
    }
    let areas: BTreeMap<_, _> = e
        .model
        .sections
        .iter()
        .filter_map(|s| {
            let area = s.properties.iter().find(|p| p.name == "A")?;
            Some((s.id.as_str(), area.value))
        })
        .collect();
    let members = e.model.members.iter().map(|m| StoryPart {
        id: m.id,
        nodes: m.nodes.to_vec(),
        area: CutArea::Line(areas.get(m.section.as_str()).copied().unwrap_or(0.0)),
    });
    let springs = e.springs.iter().map(|s| (s.id, &s.nodes));
    let springs = springs.chain(e.isolators.iter().map(|i| (i.id, &i.nodes)));
    let springs = springs.map(|(id, nodes)| StoryPart {
        id: MemberId(id),
        nodes: nodes.iter().copied().map(NodeId).collect(),
        area: CutArea::Line(0.0),
    });
    let thicknesses = crate::shell_sections::thicknesses(e)?;
    let shells = e.shells.iter().zip(thicknesses).map(|(s, t)| StoryPart {
        id: MemberId(s.id),
        nodes: s.nodes.iter().copied().map(NodeId).collect(),
        area: CutArea::Surface(t),
    });
    let links = links(e).into_iter().map(|(id, nodes)| StoryPart {
        id,
        nodes: nodes.to_vec(),
        area: CutArea::Line(0.0),
    });
    let parts: Vec<_> = members.chain(springs).chain(shells).chain(links).collect();
    for group in &input.groups {
        check_parts(e, "Group", &group.id, &group.members, &group.shells)?;
    }
    let stories: Vec<_> = input
        .stories
        .iter()
        .map(|s| StoryLevels {
            id: s.id.clone(),
            bottom: s.bottom,
            top: s.top,
        })
        .collect();
    let groups: Vec<_> = input
        .groups
        .iter()
        .map(|g| StoryGroup {
            id: g.id.clone(),
            along: g.along,
            parts: g
                .members
                .iter()
                .chain(&g.shells)
                .copied()
                .map(MemberId)
                .collect(),
        })
        .collect();
    let plane = e.model.nodes.iter().all(|n| n.dim == Dim::D2);
    let dim = if plane { Dim::D2 } else { Dim::D3 };
    Stories::new(
        &DofMap::new(&e.model.nodes)?,
        dim,
        &stories,
        &groups,
        &parts,
    )
}

/// Rigid links as parts of the stories, each slave with its master, with ids that no element has.
pub(crate) fn links(e: &Execution) -> Vec<(MemberId, [NodeId; 2])> {
    if e.rigid_links.is_empty() || e.stories.stories.is_empty() {
        return Vec::new();
    }
    let members = e.model.members.iter().map(|m| m.id.0);
    let springs = e.springs.iter().map(|s| s.id);
    let isolators = e.isolators.iter().map(|i| i.id);
    let shells = e.shells.iter().map(|s| s.id);
    let used: BTreeSet<u32> = members
        .chain(springs)
        .chain(isolators)
        .chain(shells)
        .collect();
    let free = (0..=u32::MAX).rev().filter(|id| !used.contains(id));
    let pairs = e
        .rigid_links
        .iter()
        .flat_map(|l| l.slaves.iter().map(|&s| [s, l.master]));
    free.map(MemberId).zip(pairs).collect()
}

/// What does not depend on the loads: levels, points of the moments, mass, and centers.
pub(crate) fn identities(
    stories: &Stories,
    system: &mut LinearSystem<Backend>,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Value> {
    let centers = stories.centers(system, check)?;
    let points = |id: &str, points: &CutPoints| json!({"id": id, "bottom_point": points.bottom, "top_point": points.top});
    let rows = stories
        .points()
        .zip(centers)
        .map(|((levels, all), centers)| {
            let mut row = points(&levels.id, &all[0].1);
            row["bottom"] = json!(levels.bottom);
            row["top"] = json!(levels.top);
            row["mass"] = json!(centers.mass);
            row["center_of_mass"] = json!(centers.center_of_mass);
            row["center_of_rigidity"] = json!(centers.center_of_rigidity);
            row["groups"] = all[1..].iter().map(|(id, p)| points(id, p)).collect();
            row
        });
    Ok(Value::Array(rows.collect()))
}

pub(crate) fn results(stories: &[StoryResult]) -> Value {
    let rows = stories.iter().map(|s| {
        let mut row = forces(&s.id, &s.forces);
        row["drift_x"] = drift(s, 0);
        row["drift_y"] = drift(s, 1);
        row["groups"] = s.groups.iter().map(|(id, f)| forces(id, f)).collect();
        row
    });
    Value::Array(rows.collect())
}

fn forces(id: &str, forces: &CutForces) -> Value {
    json!({"id": id, "bottom": forces.bottom, "top": forces.top})
}

/// Greatest and least drift of the vertical lines; the first node on ties.
fn drift(story: &StoryResult, axis: usize) -> Value {
    let Some(first) = story.drifts.first() else {
        return Value::Null;
    };
    let (mut max, mut min) = (first, first);
    for line in &story.drifts {
        if line.ratio[axis] > max.ratio[axis] {
            max = line;
        }
        if line.ratio[axis] < min.ratio[axis] {
            min = line;
        }
    }
    let [max, min] = [max, min].map(|d| json!({"value": d.ratio[axis], "node": d.node.0}));
    json!({"max": max, "min": min})
}
