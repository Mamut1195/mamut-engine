//! Vertical ties that several walls share, at a corner or where walls cross.
//!
//! Each wall places its ties in the plan, so a shared one is only a name. Here are the stretches
//! in which the same walls hold it, and the members of the model that stand in it.
use super::{invalid, missing, Local, Options, Source, Tie, Wall};
use crate::concrete_line::{dot, ends, frame, minus, unit};
use crate::concrete_sections::within;
use crate::input::{Execution, Object};
use crate::masonry::{section_named, Sections};
use crate::strips::Strip;
use engine_core::{EResult, NodeId};
use std::collections::{BTreeMap, BTreeSet};

/// Heights closer than this are the same, m, as in the stories.
pub(crate) const NEAR: f64 = 1e-3;

/// Both ends of a line, global.
type Segment = [[f64; 3]; 2];

/// Shared tie between two heights where some of its walls start or end.
pub(crate) struct Stretch {
    pub name: String,
    pub ends: Segment,
    /// Distances of both ends along the tie, m.
    pub from: f64,
    pub to: f64,
    /// Two or more, unless the input asks for all the height.
    pub walls: Vec<Beside>,
    pub bars: Vec<Bar>,
    pub section: Option<String>,
}

/// Wall beside a shared tie.
#[derive(Clone, Copy)]
pub(crate) struct Beside {
    /// Position in the list of walls.
    pub wall: usize,
    /// Position in its stories; 0 for a member or a strip.
    pub part: usize,
    /// Position in its ties.
    pub tie: usize,
    /// Distances along the tie of the start and the end of the wall; the end may come first.
    pub ends: [f64; 2],
}

impl Beside {
    pub fn tie<'o>(&self, options: &'o Options) -> Option<&'o Tie> {
        let confinement = options.walls[self.wall].0.confinement.as_ref()?;
        confinement.0.ties.get(self.tie).map(|tie| &tie.0)
    }

    /// Name of its strip in [`cuts`], if it needs one.
    pub fn cut(&self, options: &Options) -> String {
        let wall = &options.walls[self.wall].0.id;
        format!("masonry_design.walls.{wall}.{}", self.part)
    }
}

/// Member of the model that stands in a shared tie.
pub(crate) struct Bar {
    pub id: u32,
    /// Position in the model.
    pub index: usize,
    /// Distances along the tie of its start and its end.
    pub ends: [f64; 2],
    /// Whether the cut of each wall of the stretch has it.
    pub held: Vec<bool>,
}

/// Distances of two points along a line, and the largest one from it.
fn on_line([origin, x]: [[f64; 3]; 2], points: Segment) -> ([f64; 2], f64) {
    let along = points.map(|p| dot(minus(p, origin), x));
    let off = [0, 1].map(|i| {
        let beside: [f64; 3] = [0, 1, 2].map(|k| points[i][k] - origin[k] - along[i] * x[k]);
        unit(beside).1
    });
    (along, off[0].max(off[1]))
}

impl Wall {
    /// Ends of a tie at some distance from the middle of the wall, in each of its parts.
    fn lines(&self, e: &Execution, at: f64) -> EResult<Vec<Segment>> {
        let local = |axes: [[f64; 3]; 3]| match self.in_plane.unwrap_or(Local::Y) {
            Local::Y => axes[1],
            Local::Z => axes[2],
        };
        let (axes, along) = match self.source(e)? {
            Source::Member(_, index) => {
                let axes = crate::concrete_line::axes(e, index)?;
                (vec![ends(e, index)?], local(axes))
            }
            Source::Strip(id) => {
                let own = e.strips.iter().find(|s| s.id == id);
                let own = own.ok_or_else(|| missing(format!("strip {id} is missing.")))?;
                let axes = frame(own.axis().0, own.orientation());
                (vec![[own.from, own.to]], local(axes))
            }
            Source::Group(group) => {
                let [x, y] = self.origin.unwrap_or_default();
                let panels = group.placed(e)?;
                let axes = panels.iter().map(|panel| {
                    let levels = e.stories.stories.iter().find(|s| s.id == panel.story);
                    let heights = levels.map_or([0.0; 2], |s| [s.bottom, s.top]);
                    heights.map(|z| [x, y, z])
                });
                (axes.collect(), group.axes()?[0])
            }
        };
        let aside = |axis: Segment| axis.map(|p| [0, 1, 2].map(|k| p[k] + at * along[k]));
        Ok(axes.into_iter().map(aside).collect())
    }

    /// What its cuts cross, and what may cross them.
    fn held(&self, e: &Execution) -> BTreeSet<u32> {
        let group = self.group.as_ref().and_then(|id| {
            let found = e.stories.groups.iter().find(|g| g.id == *id)?;
            Some((&found.members, &found.shells))
        });
        let strip = self.strip.as_ref().and_then(|id| {
            let found = e.strips.iter().find(|s| s.id == *id)?;
            Some((&found.members, &found.shells))
        });
        let parts = group.or(strip).into_iter();
        let parts = parts.flat_map(|(members, shells)| members.iter().chain(shells));
        parts.copied().chain(self.member).collect()
    }
}

/// Nodes of a member, spring, isolator, or shell.
fn nodes(e: &Execution, id: u32) -> Vec<NodeId> {
    let given = |nodes: &[u32]| nodes.iter().copied().map(NodeId).collect();
    let members = e.model.members.iter().filter(|m| m.id.0 == id);
    let springs = e.springs.iter().filter(|s| s.id == id);
    let isolators = e.isolators.iter().filter(|i| i.id == id);
    let shells = e.shells.iter().filter(|s| s.id == id);
    let mut found = members
        .map(|m| m.nodes.to_vec())
        .chain(springs.map(|s| given(&s.nodes)))
        .chain(isolators.map(|i| given(&i.nodes)))
        .chain(shells.map(|s| given(&s.nodes)));
    found.next().unwrap_or_default()
}

/// The stretches of every shared tie, in the order in which the walls name them.
pub(crate) fn stretches(
    e: &Execution,
    options: &Options,
    sections: &Sections,
) -> EResult<Vec<Stretch>> {
    let mut names: Vec<&String> = Vec::new();
    for Object(wall) in &options.walls {
        for name in wall.shared().map(|(.., name)| name) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let walls: BTreeSet<_> = options.walls.iter().filter_map(|w| w.0.member).collect();
    let mut bars = Vec::new();
    for (index, member) in e.model.members.iter().enumerate() {
        // A member that stands for a whole wall is not its tie.
        if !walls.contains(&member.id.0) {
            bars.push((member.id.0, index, ends(e, index)?));
        }
    }
    let mut found = Vec::new();
    for name in names {
        let own = of(e, options, sections, name, &bars);
        found.extend(own.map_err(within(format!("shared tie {name}")))?);
    }
    Ok(found)
}

/// The strips that read the walls of a group at the heights between its floors where another wall
/// of a shared tie starts or ends, with `shared_ties_detail`. [`validate`] reports what is wrong
/// with the ties.
///
/// [`validate`]: super::validate
pub(crate) fn cuts(e: &Execution) -> Vec<Strip> {
    let options = e.masonry_design.as_ref();
    let Some(options) = options.filter(|o| o.shared_ties_detail) else {
        return Vec::new();
    };
    let found = options.masonry.sections();
    let found = found.and_then(|sections| stretches(e, options, &sections));
    let mut strips: Vec<Strip> = Vec::new();
    for stretch in found.unwrap_or_default() {
        for beside in &stretch.walls {
            let wall = &options.walls[beside.wall].0;
            let group = e
                .stories
                .groups
                .iter()
                .find(|g| Some(&g.id) == wall.group.as_ref());
            let (Some(group), Some(along)) = (group, wall.along) else {
                continue;
            };
            let [a, b] = beside.ends;
            let inside = [stretch.from, stretch.to].map(|at| (at - a) / (b - a));
            let near = NEAR / (b - a).abs();
            let inside = inside.into_iter().filter(|p| *p > near && *p < 1.0 - near);
            let id = beside.cut(options);
            for position in inside {
                let old = strips.iter().position(|s| s.id == id);
                let index = old.unwrap_or_else(|| {
                    // The line of the tie goes up as the axis of the wall.
                    let line = [0, 1].map(|end| {
                        let at = beside.ends[end] - stretch.from;
                        let up = unit(minus(stretch.ends[1], stretch.ends[0])).0;
                        [0, 1, 2].map(|k| stretch.ends[0][k] + at * up[k])
                    });
                    let [x, y] = wall.origin.unwrap_or_default();
                    let [from, to] = line.map(|p| [x, y, p[2]]);
                    strips.push(Strip {
                        id: id.clone(),
                        members: group.members.clone(),
                        shells: group.shells.clone(),
                        from,
                        to,
                        // Local y goes along the wall.
                        orientation: Some([-along[1], along[0], 0.0]),
                        positions: vec![0.0, 1.0],
                    });
                    strips.len() - 1
                });
                let own = &mut strips[index].positions;
                if own.iter().all(|p| (p - position).abs() > near) {
                    own.push(position);
                    own.sort_by(f64::total_cmp);
                }
            }
        }
    }
    strips
}

fn of(
    e: &Execution,
    options: &Options,
    sections: &Sections,
    name: &str,
    bars: &[(u32, usize, Segment)],
) -> EResult<Vec<Stretch>> {
    let id = |beside: &Beside| &options.walls[beside.wall].0.id;
    let mut line = None;
    let mut all: Vec<Beside> = Vec::new();
    let mut reach = f64::INFINITY;
    for (index, Object(wall)) in options.walls.iter().enumerate() {
        let Some((tie, Tie { at, .. }, _)) = wall.shared().find(|(.., own)| *own == name) else {
            continue;
        };
        let parts = wall.lines(e, *at)?;
        reach = reach.min(wall.thickness / 2.0);
        for (part, points) in parts.into_iter().enumerate() {
            let line = *line.get_or_insert([points[0], unit(minus(points[1], points[0])).0]);
            let (ends, off) = on_line(line, points);
            if off > reach {
                return Err(invalid(format!(
                    "walls {} and {} put it in different places, {off:.3} m apart.",
                    id(&all[0]),
                    wall.id
                )));
            }
            all.push(Beside {
                wall: index,
                part,
                tie,
                ends,
            });
        }
    }
    let Some(line) = line else {
        return Ok(Vec::new());
    };
    let mut heights: Vec<_> = all.iter().flat_map(|b| b.ends).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup_by(|next, kept| *next - *kept <= NEAR);
    let mut found = Vec::new();
    for pair in heights.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let covers = |[a, b]: [f64; 2]| a.min(b) <= from + NEAR && a.max(b) >= to - NEAR;
        let walls: Vec<_> = all.iter().filter(|b| covers(b.ends)).copied().collect();
        let alone = walls.len() == 1 && options.shared_ties_detail;
        if walls.len() < 2 && !alone {
            continue;
        }
        if let Some(pair) = walls.windows(2).find(|pair| pair[0].wall == pair[1].wall) {
            return Err(invalid(format!(
                "wall {} has it in two stories at the same height.",
                id(&pair[0])
            )));
        }
        let first = &options.walls[walls[0].wall].0;
        let asked: BTreeSet<_> = first.strength.iter().collect();
        for beside in &walls[1..] {
            let other = &options.walls[beside.wall].0;
            if other.strength.iter().collect::<BTreeSet<_>>() != asked {
                return Err(invalid(format!(
                    "walls {} and {} need the same `strength`.",
                    first.id, other.id
                )));
            }
        }
        let held: Vec<_> = walls
            .iter()
            .map(|b| options.walls[b.wall].0.held(e))
            .collect();
        for beside in &walls {
            let [a, b] = beside.ends;
            let strip = options.walls[beside.wall].0.strip.as_ref();
            let strip = strip.and_then(|id| e.strips.iter().find(|s| s.id == *id));
            let cut = |at: f64, strip: &Strip| {
                let mut all = strip.positions.iter();
                strip.positions.is_empty() || all.any(|p| (a + p * (b - a) - at).abs() <= NEAR)
            };
            if let Some(strip) = strip.filter(|s| !(cut(from, s) && cut(to, s))) {
                return Err(invalid(format!(
                    "strip {} needs `positions` at the heights where the walls start and end.",
                    strip.id
                )));
            }
        }
        let inside = |[a, b]: [f64; 2]| a.min(b) < to - NEAR && a.max(b) > from + NEAR;
        let mut own = Vec::new();
        for &(id, index, points) in bars {
            let (ends, off) = on_line(line, points);
            if off <= reach && inside(ends) {
                let held = held.iter().map(|parts| parts.contains(&id)).collect();
                own.push(Bar {
                    id,
                    index,
                    ends,
                    held,
                });
            }
        }
        let mut seen: BTreeMap<u32, usize> = BTreeMap::new();
        for (i, parts) in held.iter().enumerate() {
            for part in parts.iter().filter(|p| own.iter().all(|bar| bar.id != **p)) {
                let Some(before) = seen.insert(*part, i) else {
                    continue;
                };
                let nodes = nodes(e, *part);
                let points = e.model.nodes.iter().filter(|n| nodes.contains(&n.id));
                let along = points.map(|n| dot(minus(n.coordinates, line[0]), line[1]));
                let extent = along.fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], v| {
                    [a.min(v), b.max(v)]
                });
                if inside(extent) {
                    return Err(invalid(format!(
                        "walls {} and {} both have element {part}, which would count twice.",
                        id(&walls[before]),
                        id(&walls[i])
                    )));
                }
            }
        }
        found.push(Stretch {
            name: name.to_owned(),
            ends: [from, to].map(|s| [0, 1, 2].map(|k| line[0][k] + s * line[1][k])),
            from,
            to,
            section: section(options, sections, &walls)?,
            walls,
            bars: own,
        });
    }
    if found
        .iter()
        .all(|stretch: &Stretch| stretch.walls.len() < 2)
    {
        return Err(invalid(
            "it needs two walls that have it at the same height.",
        ));
    }
    Ok(found)
}

/// The section that the walls give, each one turned as it sees it.
fn section(options: &Options, sections: &Sections, walls: &[Beside]) -> EResult<Option<String>> {
    let mut first: Option<(&String, [Option<f64>; 2])> = None;
    for beside in walls {
        let Some(id) = beside.tie(options).and_then(|tie| tie.section.as_ref()) else {
            continue;
        };
        let (strength, _) = section_named(sections, id)?;
        let mut own = [None; 2];
        for (own, sense) in own.iter_mut().zip([1.0, -1.0]) {
            let point = strength.strength_along([sense, 0.0, 0.0])?;
            *own = point.map(|p| p.force[0]);
        }
        let Some((other, before)) = first else {
            first = Some((id, own));
            continue;
        };
        let same = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * a.abs().max(b.abs()),
            (a, b) => a == b,
        };
        if !(same(own[0], before[0]) && same(own[1], before[1])) {
            return Err(invalid(format!(
                "sections {other} and {id} do not resist the same tension and compression."
            )));
        }
    }
    Ok(first.map(|(id, _)| id.clone()))
}
