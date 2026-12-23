//! Results by story: drifts, forces that cross its two levels, and its centers.
//!
//! A story is the space between two heights. The recovery of any case fills one
//! [`StoryResult`] per story from the same end actions that balance the nodes, so members
//! and surfaces do not know about stories. Every value is linear in the response: cases,
//! combinations, and instants of a ground motion superpose them like any other result.
//!
//! The height is Z in D3 and Y in D2. A cut passes just above the lower level and just below
//! the upper one, so the loads applied at a level belong to the story below it. The force
//! of a cut is what the part above applies on the part below, in global axes: gravity is
//! negative along the height, and a lateral load has its own sign.
//! ENG-ANL-011 has the derivation.

use crate::cuts::{cross, dot, moved, turned};
use crate::finite;
use engine_assembly::{DofMap, LinearSystem};
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::{Dim, Dof, DofIndex, EResult, EngineError, EntityRef, MemberId, NodeId, Real};
use engine_linalg::{DMat, LinAlgBackend};
use std::collections::{BTreeMap, BTreeSet};

/// Nodes within 1 mm of a height are at that level, and on the same vertical line.
const TOLERANCE: Real = 1e-3;

/// Story between two heights, m.
#[derive(Clone, Debug, PartialEq)]
pub struct StoryLevels {
    /// Unique identifier.
    pub id: String,
    /// Height of its lower level.
    pub bottom: Real,
    /// Height of its upper level.
    pub top: Real,
}

/// Members and surfaces read together, such as a wall or all the frames.
#[derive(Clone, Debug, PartialEq)]
pub struct StoryGroup {
    /// Unique identifier.
    pub id: String,
    /// Horizontal direction of the first axis of its forces, and Z of the third. Without it,
    /// they are in global axes. Only in D3.
    pub along: Option<[Real; 3]>,
    /// Its members and surfaces.
    pub parts: Vec<MemberId>,
}

/// What a member or a surface adds to the area of a cut, which gives its centroid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CutArea {
    /// Section area of a member, m²; zero for a spring.
    Line(Real),
    /// Thickness of a surface, m.
    Surface(Real),
}

/// Member or surface of the model.
#[derive(Clone, Debug, PartialEq)]
pub struct StoryPart {
    /// Its identifier.
    pub id: MemberId,
    /// Its nodes, in the order of its element.
    pub nodes: Vec<NodeId>,
    /// Its area.
    pub area: CutArea,
}

/// Forces `[Fx, Fy, Fz, Mx, My, Mz]` at both levels, N and N·m. The moments are about
/// the [`CutPoints`] of the same story and group, in global axes or in those of the group.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CutForces {
    /// Just above the lower level.
    pub bottom: [Real; 6],
    /// Just below the upper level.
    pub top: [Real; 6],
}

/// Centroids of the areas that cross each level, m; none where nothing crosses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CutPoints {
    /// At the lower level.
    pub bottom: Option<[Real; 3]>,
    /// At the upper level.
    pub top: Option<[Real; 3]>,
}

/// Drift of a vertical line.
#[derive(Clone, Debug, PartialEq)]
pub struct LineDrift {
    /// Its node at the upper level.
    pub node: NodeId,
    /// Relative displacement over the height of the story, along X and Y; zero in D2 for Y.
    pub ratio: [Real; 2],
}

/// Response of a story in one case.
#[derive(Clone, Debug, PartialEq)]
pub struct StoryResult {
    /// Story identifier.
    pub id: String,
    /// One per pair of nodes on the same vertical at both levels, by ascending node.
    pub drifts: Vec<LineDrift>,
    /// Everything that crosses each level.
    pub forces: CutForces,
    /// The groups that cross some level of the story, in their order.
    pub groups: Vec<(String, CutForces)>,
}

impl StoryResult {
    /// Visits every value, always in the same order.
    pub(crate) fn visit(&mut self, visit: &mut dyn FnMut(&mut Real)) {
        for drift in &mut self.drifts {
            drift.ratio.iter_mut().for_each(&mut *visit);
        }
        let groups = self.groups.iter_mut().map(|(_, forces)| forces);
        for forces in std::iter::once(&mut self.forces).chain(groups) {
            forces.bottom.iter_mut().for_each(&mut *visit);
            forces.top.iter_mut().for_each(&mut *visit);
        }
    }

    /// Whether both have the same story, lines, and groups.
    pub(crate) fn matches(&self, other: &Self) -> bool {
        let lines = |s: &Self| s.drifts.iter().map(|d| d.node).collect::<Vec<_>>();
        let groups = |s: &Self| {
            s.groups
                .iter()
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>()
        };
        self.id == other.id && lines(self) == lines(other) && groups(self) == groups(other)
    }
}

/// Mass and centers of a story, which do not depend on the loads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StoryCenters {
    /// Mass along X and Y above the lower level and up to the upper one, kg. In D2 only X.
    pub mass: [Real; 2],
    /// `[x, y]` in m; none without mass or in D2.
    pub center_of_mass: Option<[Real; 2]>,
    /// `[x, y]` in m: the point of the upper diaphragm that does not move when a torque
    /// turns it. None without exactly one free diaphragm at that level.
    pub center_of_rigidity: Option<[Real; 2]>,
}

/// How a story resists a lateral load along one direction. Without code limits: a soft story
/// is one with low ratios, and a building that twists has a high `torsion_ratio`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StoryStiffness {
    /// Force that crosses the story over its mean relative displacement, N/m. None if one of
    /// them is null or they are opposite.
    pub stiffness: Option<Real>,
    /// Over the stiffness of the story above.
    pub ratio_above: Option<Real>,
    /// Over the mean stiffness of the three stories above, or of those that there are.
    pub ratio_three_above: Option<Real>,
    /// Greatest drift over the mean one: 1 without twist.
    pub torsion_ratio: Option<Real>,
}

/// Nodes of a floor with their coordinates and the mass that moves along a direction.
pub(crate) type FloorMasses = BTreeMap<NodeId, ([Real; 3], Real)>;

/// Node, coordinates, axis, and mass that moves along it.
type LateralMass = (NodeId, [Real; 3], usize, Real);

/// Geometry of a story.
#[derive(Clone, Debug)]
struct Layout {
    levels: StoryLevels,
    /// Upper and lower node.
    lines: Vec<(NodeId, NodeId)>,
    /// Every node at the upper level.
    floor: Vec<NodeId>,
    /// The whole story and then its groups.
    points: Vec<(String, CutPoints)>,
    /// Axes of the forces of each one of them, if they are not the global ones.
    axes: Vec<Option<[[Real; 3]; 3]>>,
}

impl Layout {
    /// Whether a height is above the lower level and up to the upper one.
    fn holds(&self, height: Real) -> bool {
        height > self.levels.bottom + TOLERANCE && height <= self.levels.top + TOLERANCE
    }
}

/// Part of the forces of a member or surface that crosses a level.
#[derive(Clone, Debug)]
struct Cut {
    story: usize,
    top: bool,
    /// Its nodes on the outer side of the cut: position in the element and coordinates.
    nodes: Vec<(usize, [Real; 3])>,
    /// Positions in [`Layout::points`].
    sums: Vec<usize>,
}

/// Stories and groups of a model, ready to read any of its cases. Empty by default.
#[derive(Clone, Debug, Default)]
pub struct Stories {
    layouts: Vec<Layout>,
    cuts: BTreeMap<MemberId, Vec<Cut>>,
    /// Axis of the heights.
    up: usize,
}

fn invalid(message: String) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn repeated(message: String) -> EngineError {
    EngineError::new("ENG-E-0002", message)
}

/// Sum of areas and of areas by coordinates; plain points count where there is no area.
#[derive(Clone, Copy, Default)]
struct Centroid {
    area: Real,
    moment: [Real; 3],
    count: Real,
    sum: [Real; 3],
}

impl Centroid {
    fn add(&mut self, area: Real, point: [Real; 3]) {
        self.area += area;
        self.count += 1.0;
        for ((moment, sum), coordinate) in self.moment.iter_mut().zip(&mut self.sum).zip(point) {
            *moment += area * coordinate;
            *sum += coordinate;
        }
    }

    fn point(&self) -> Option<[Real; 3]> {
        if self.area > 0.0 {
            Some(self.moment.map(|v| v / self.area))
        } else {
            (self.count > 0.0).then(|| self.sum.map(|v| v / self.count))
        }
    }
}

/// Area and center of the edge of a part at a cut.
fn edge(area: CutArea, nodes: &[(usize, [Real; 3])]) -> (Real, [Real; 3]) {
    let count = nodes.len() as Real;
    let center = std::array::from_fn(|i| nodes.iter().map(|(_, p)| p[i]).sum::<Real>() / count);
    let area = match area {
        CutArea::Line(area) => area,
        CutArea::Surface(thickness) => match nodes {
            [(_, a), (_, b)] => {
                thickness * math::hypot(math::hypot(b[0] - a[0], b[1] - a[1]), b[2] - a[2])
            }
            // A corner touches the level at a point.
            _ => 0.0,
        },
    };
    (area, center)
}

impl Stories {
    /// Finds the vertical lines of each story and what crosses its levels.
    ///
    /// `parts` are all the members and surfaces of the model. Stories may overlap, as in
    /// two towers. ENG-E-0002 for repeated identifiers; ENG-E-0003 for a missing member of
    /// a group; ENG-E-0008 for nonfinite heights; ENG-E-0010 for an empty group, groups
    /// without stories, a direction that is not horizontal, a story without height, or a
    /// level without nodes.
    pub fn new(
        map: &DofMap,
        dim: Dim,
        stories: &[StoryLevels],
        groups: &[StoryGroup],
        parts: &[StoryPart],
    ) -> EResult<Self> {
        if stories.is_empty() {
            return match groups.first() {
                Some(group) => Err(invalid(format!(
                    "Group {}: there are no stories.",
                    group.id
                ))),
                None => Ok(Self::default()),
            };
        }
        let up = if dim == Dim::D2 { 1 } else { 2 };
        let mut nodes = BTreeMap::new();
        for index in 0..map.len() {
            let (id, _) = map.label(DofIndex(index as u32))?;
            if let std::collections::btree_map::Entry::Vacant(entry) = nodes.entry(id) {
                entry.insert(map.coordinates(id)?);
            }
        }
        let known: BTreeSet<_> = parts.iter().map(|p| p.id).collect();
        let mut turns = vec![None];
        let mut ids = BTreeSet::new();
        let mut owners: BTreeMap<MemberId, Vec<usize>> = BTreeMap::new();
        for (position, group) in groups.iter().enumerate() {
            if !ids.insert(&group.id) {
                return Err(repeated(format!("Group {} is repeated.", group.id)));
            }
            if group.parts.is_empty() {
                return Err(invalid(format!("Group {} is empty.", group.id)));
            }
            turns.push(match group.along {
                None => None,
                Some(along) => {
                    finite(&along)?;
                    let size = math::hypot(along[0], along[1]);
                    if dim == Dim::D2 || size == 0.0 || along[2].abs() > 1e-9 * size {
                        return Err(invalid(format!(
                            "Group {}: `along` is a horizontal direction, in space.",
                            group.id
                        )));
                    }
                    let along = [along[0] / size, along[1] / size, 0.0];
                    let up = [0.0, 0.0, 1.0];
                    Some([along, cross(up, along), up])
                }
            });
            for part in &group.parts {
                let mut error = if !known.contains(part) {
                    let message = format!("Group {}: member {} is missing.", group.id, part.0);
                    EngineError::new("ENG-E-0003", message)
                } else {
                    let owner = owners.entry(*part).or_default();
                    if owner.last() != Some(&position) {
                        owner.push(position);
                        continue;
                    }
                    repeated(format!(
                        "Group {}: member {} is repeated.",
                        group.id, part.0
                    ))
                };
                error.entities.push(EntityRef::Member(*part));
                return Err(error);
            }
        }
        let mut result = Self {
            layouts: Vec::with_capacity(stories.len()),
            cuts: BTreeMap::new(),
            up,
        };
        let mut ids = BTreeSet::new();
        for (position, levels) in stories.iter().enumerate() {
            if !ids.insert(&levels.id) {
                return Err(repeated(format!("Story {} is repeated.", levels.id)));
            }
            finite(&[levels.bottom, levels.top])?;
            if levels.top - levels.bottom <= 2.0 * TOLERANCE {
                return Err(invalid(format!(
                    "Story {}: top must be above bottom.",
                    levels.id
                )));
            }
            let at = |height: Real| -> EResult<Vec<(NodeId, [Real; 3])>> {
                let found: Vec<_> = nodes
                    .iter()
                    .filter(|(_, point)| (point[up] - height).abs() <= TOLERANCE)
                    .map(|(id, point)| (*id, *point))
                    .collect();
                if found.is_empty() {
                    return Err(invalid(format!(
                        "Story {}: there are no nodes at the height {height} m.",
                        levels.id
                    )));
                }
                Ok(found)
            };
            let below = at(levels.bottom)?;
            let above = at(levels.top)?;
            let floor = above.iter().map(|(id, _)| *id).collect();
            let lines = above
                .into_iter()
                .filter_map(|(node, point)| {
                    let aligned = |p: &[Real; 3]| {
                        (0..3).all(|axis| axis == up || (p[axis] - point[axis]).abs() <= TOLERANCE)
                    };
                    let under = below.iter().find(|(_, p)| aligned(p))?;
                    Some((node, under.0))
                })
                .collect();
            let mut sums = vec![[Centroid::default(); 2]; groups.len() + 1];
            let mut found = Vec::new();
            for part in parts {
                let mut points = Vec::with_capacity(part.nodes.len());
                for node in &part.nodes {
                    points.push(nodes.get(node).copied().ok_or_else(|| {
                        let mut e = EngineError::new("ENG-E-0003", "Story: a node is missing.");
                        e.entities.push(EntityRef::Node(*node));
                        e
                    })?);
                }
                for top in [false, true] {
                    let outside = |point: &[Real; 3]| {
                        if top {
                            point[up] >= levels.top - TOLERANCE
                        } else {
                            point[up] <= levels.bottom + TOLERANCE
                        }
                    };
                    let nodes: Vec<_> = points
                        .iter()
                        .copied()
                        .enumerate()
                        .filter(|(_, p)| outside(p))
                        .collect();
                    if nodes.is_empty() || nodes.len() == points.len() {
                        continue;
                    }
                    let (area, center) = edge(part.area, &nodes);
                    let owners = owners.get(&part.id).into_iter().flatten();
                    let members: Vec<_> = std::iter::once(0).chain(owners.map(|g| g + 1)).collect();
                    for &sum in &members {
                        sums[sum][usize::from(top)].add(area, center);
                    }
                    found.push((part.id, top, nodes, members));
                }
            }
            // Groups that do not reach the story have no place in its results.
            let mut places = vec![None; sums.len()];
            let (mut points, mut axes) = (Vec::new(), Vec::new());
            for (i, [bottom, top]) in sums.iter().enumerate() {
                if i > 0 && bottom.count + top.count == 0.0 {
                    continue;
                }
                places[i] = Some(points.len());
                axes.push(turns[i]);
                let id = if i == 0 {
                    &levels.id
                } else {
                    &groups[i - 1].id
                };
                let at = |sum: &Centroid, height| {
                    sum.point().map(|mut point| {
                        point[up] = height;
                        point
                    })
                };
                points.push((
                    id.clone(),
                    CutPoints {
                        bottom: at(bottom, levels.bottom),
                        top: at(top, levels.top),
                    },
                ));
            }
            for (id, top, nodes, members) in found {
                result.cuts.entry(id).or_default().push(Cut {
                    story: position,
                    top,
                    nodes,
                    sums: members.into_iter().filter_map(|i| places[i]).collect(),
                });
            }
            result.layouts.push(Layout {
                levels: levels.clone(),
                lines,
                floor,
                points,
                axes,
            });
        }
        Ok(result)
    }

    /// Whether the model has no stories.
    pub fn is_empty(&self) -> bool {
        self.layouts.is_empty()
    }

    /// Points of the moments: of each story and then of the groups that reach it.
    pub fn points(&self) -> impl Iterator<Item = (&StoryLevels, &[(String, CutPoints)])> {
        self.layouts.iter().map(|l| (&l.levels, &l.points[..]))
    }

    /// Whether some cut needs the end actions of a member or surface.
    pub(crate) fn crosses(&self, id: MemberId) -> bool {
        self.cuts.contains_key(&id)
    }

    /// Lateral stiffness of every story, in their order, in a case with only a lateral load
    /// along the unit vector `direction`. The mean displacement is that of the two vertical
    /// lines that drift most and least, which are at the edges of a rigid floor.
    pub fn stiffness(&self, results: &[StoryResult], direction: [Real; 3]) -> Vec<StoryStiffness> {
        let along = |v: &[Real]| dot(v, &direction);
        let shears: Vec<_> = results.iter().map(|r| along(&r.forces.top[..3])).collect();
        let greatest = shears.iter().fold(0.0, |s: Real, v| s.max(v.abs()));
        let mut found: Vec<_> = self
            .layouts
            .iter()
            .zip(results)
            .zip(&shears)
            .map(|((layout, result), &shear)| {
                let drifts = result.drifts.iter().map(|d| along(&d.ratio));
                let (low, high) = drifts.fold((Real::MAX, Real::MIN), |(low, high), v| {
                    (low.min(v), high.max(v))
                });
                let mean = (low + high) / 2.0;
                // A story above the load has only the rounding of the balance.
                if result.drifts.is_empty() || mean <= 0.0 || shear <= 1e-9 * greatest {
                    return StoryStiffness::default();
                }
                let height = layout.levels.top - layout.levels.bottom;
                StoryStiffness {
                    stiffness: Some(shear / (mean * height)),
                    torsion_ratio: Some(high / mean),
                    ..StoryStiffness::default()
                }
            })
            .collect();
        for story in 0..found.len() {
            let Some(own) = found[story].stiffness else {
                continue;
            };
            let mut above = Vec::with_capacity(3);
            let mut top = self.layouts[story].levels.top;
            while above.len() < 3 {
                let next = self
                    .layouts
                    .iter()
                    .position(|l| (l.levels.bottom - top).abs() <= TOLERANCE);
                let Some((next, value)) = next.and_then(|i| Some((i, found[i].stiffness?))) else {
                    break;
                };
                above.push(value);
                top = self.layouts[next].levels.top;
            }
            if let Some(first) = above.first() {
                found[story].ratio_above = Some(own / first);
                let mean = above.iter().sum::<Real>() / above.len() as Real;
                found[story].ratio_three_above = Some(own / mean);
            }
        }
        found
    }

    /// Greatest displacement along the unit vector `direction` of the nodes at each upper
    /// level, over the mean of the greatest and the least: 1 without twist, or without
    /// displacement. The signs of a floor that goes back do not matter.
    pub fn twist_ratios(
        &self,
        map: &DofMap,
        displacements: &[Real],
        direction: [Real; 3],
    ) -> EResult<Vec<Real>> {
        let mut ratios = Vec::with_capacity(self.layouts.len());
        for layout in &self.layouts {
            let (mut low, mut high) = (Real::MAX, Real::MIN);
            for &node in &layout.floor {
                let mut along = 0.0;
                for (dof, d) in [Dof::Ux, Dof::Uy, Dof::Uz].into_iter().zip(direction) {
                    if d != 0.0 {
                        along += d * displacements[map.global_index(node, dof)?.0 as usize];
                    }
                }
                low = low.min(along);
                high = high.max(along);
            }
            let greatest = low.abs().max(high.abs());
            let mean = (low + high).abs() / 2.0;
            ratios.push(if greatest > 0.0 { greatest / mean } else { 1.0 });
        }
        Ok(ratios)
    }

    /// Nodes of each story with their coordinates and the mass that moves along the
    /// horizontal unit vector `direction`: above the lower level and up to the upper one.
    ///
    /// ENG-E-0010 for a node with mass above the lowest level that is in no story or in two.
    pub(crate) fn masses<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        direction: [Real; 3],
    ) -> EResult<Vec<FloorMasses>> {
        let mut found = vec![FloorMasses::new(); self.layouts.len()];
        let bottoms = self.layouts.iter().map(|l| l.levels.bottom);
        let lowest = bottoms.fold(Real::MAX, Real::min);
        for (node, point, axis, value) in self.lateral_masses(system)? {
            if point[self.up] <= lowest + TOLERANCE {
                continue;
            }
            let layouts = self.layouts.iter().enumerate();
            let mut owners = layouts.filter(|(_, l)| l.holds(point[self.up]));
            let (Some((story, _)), None) = (owners.next(), owners.next()) else {
                let mut e = invalid(
                    "The mass of this node is in no story, or in two, so it has no single floor."
                        .into(),
                );
                e.entities.push(EntityRef::Node(node));
                return Err(e);
            };
            let entry: &mut ([Real; 3], Real) = found[story].entry(node).or_insert((point, 0.0));
            entry.1 += value * direction[axis] * direction[axis];
        }
        Ok(found)
    }

    /// Sum along `direction` of a global force on the nodes above the lower level of each
    /// story: the shear that crosses it.
    pub(crate) fn shears(
        &self,
        map: &DofMap,
        force: &[Real],
        direction: [Real; 3],
    ) -> EResult<Vec<Real>> {
        let mut sums = vec![0.0; self.layouts.len()];
        for (i, value) in force.iter().enumerate() {
            let (node, dof) = map.label(DofIndex(i as u32))?;
            let Some(d) = direction.get(dof.index()).filter(|d| **d != 0.0) else {
                continue;
            };
            let height = map.coordinates(node)?[self.up];
            for (sum, layout) in sums.iter_mut().zip(&self.layouts) {
                if height > layout.levels.bottom + TOLERANCE {
                    *sum += d * value;
                }
            }
        }
        Ok(sums)
    }

    /// What each story adds to the shears of those above it, which do not overlap.
    pub(crate) fn steps(&self, shears: &[Real]) -> Vec<Real> {
        let mut order: Vec<_> = (0..self.layouts.len()).collect();
        let bottom = |i: usize| self.layouts[i].levels.bottom;
        order.sort_by(|&a, &b| bottom(b).total_cmp(&bottom(a)));
        let mut steps = vec![0.0; shears.len()];
        let mut above = 0.0;
        for story in order {
            steps[story] = shears[story] - above;
            above = shears[story];
        }
        steps
    }

    /// Extent of each floor across a horizontal direction.
    pub(crate) fn widths(&self, map: &DofMap, direction: [Real; 3]) -> EResult<Vec<Real>> {
        let layouts = self.layouts.iter();
        layouts
            .map(|l| {
                let nodes = l.floor.iter().map(|&n| map.coordinates(n));
                let points = nodes.collect::<EResult<Vec<_>>>()?;
                Ok(engine_loads::seismic::width(
                    &points,
                    l.levels.top,
                    direction,
                ))
            })
            .collect()
    }

    /// Whether the heights are along Z.
    pub(crate) fn spatial(&self) -> bool {
        self.up == 2
    }

    /// One result per story with its drifts and no forces yet, from `[Ux, Uy, Uz, …]` of
    /// each node.
    pub fn drifts(
        &self,
        displacement: impl Fn(NodeId) -> Option<[Real; 6]>,
    ) -> EResult<Vec<StoryResult>> {
        let missing = || EngineError::new("ENG-E-0012", "Story: a node has no displacement.");
        self.layouts
            .iter()
            .map(|layout| {
                let height = layout.levels.top - layout.levels.bottom;
                let mut drifts = Vec::with_capacity(layout.lines.len());
                for &(node, under) in &layout.lines {
                    let upper = displacement(node).ok_or_else(missing)?;
                    let lower = displacement(under).ok_or_else(missing)?;
                    // In D2 the second axis is the height.
                    let ratio = [0, 1].map(|axis| {
                        if axis == self.up {
                            0.0
                        } else {
                            (upper[axis] - lower[axis]) / height
                        }
                    });
                    finite(&ratio)?;
                    drifts.push(LineDrift { node, ratio });
                }
                let groups = layout.points[1..].iter();
                Ok(StoryResult {
                    id: layout.levels.id.clone(),
                    drifts,
                    forces: CutForces::default(),
                    groups: groups
                        .map(|(id, _)| (id.clone(), CutForces::default()))
                        .collect(),
                })
            })
            .collect()
    }

    /// Adds what the nodes of an element apply on it.
    pub(crate) fn add(
        &self,
        results: &mut [StoryResult],
        id: MemberId,
        action: &dyn Fn(usize) -> [Real; 6],
    ) -> EResult<()> {
        for cut in self.cuts.get(&id).into_iter().flatten() {
            let result = &mut results[cut.story];
            let layout = &self.layouts[cut.story];
            for (node, position) in &cut.nodes {
                let mut action = action(*node);
                if !cut.top {
                    // At the bottom the element holds what is above: the reaction to it.
                    action = action.map(|v| -v);
                }
                for &sum in &cut.sums {
                    let forces = match sum {
                        0 => &mut result.forces,
                        _ => &mut result.groups[sum - 1].1,
                    };
                    let points = &layout.points[sum].1;
                    let (forces, point) = if cut.top {
                        (&mut forces.top, points.top)
                    } else {
                        (&mut forces.bottom, points.bottom)
                    };
                    let point = point
                        .ok_or_else(|| EngineError::new("ENG-E-0012", "Story: a cut is empty."))?;
                    let arm = std::array::from_fn(|i| position[i] - point[i]);
                    let mut found = moved(action, arm);
                    if let Some(axes) = &layout.axes[sum] {
                        found = turned(found, axes);
                    }
                    for (sum, value) in forces.iter_mut().zip(found) {
                        *sum += value;
                    }
                    finite(forces)?;
                }
            }
        }
        Ok(())
    }

    /// Mass and centers of every story, in their order.
    ///
    /// The mass is the one that `system` has now. The center of rigidity needs one solution
    /// per story, all with one factorization of K, and only if a diaphragm is at its upper
    /// level. The errors are those of the solution, except a mechanism, which has no centers.
    pub fn centers<B: LinAlgBackend>(
        &self,
        system: &mut LinearSystem<B>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<StoryCenters>> {
        let mut result = vec![StoryCenters::default(); self.layouts.len()];
        if self.is_empty() {
            return Ok(result);
        }
        // First moments of the mass that moves along X and Y.
        let mut moments = vec![[[0.0; 2]; 2]; self.layouts.len()];
        for (_, point, axis, value) in self.lateral_masses(system)? {
            for ((centers, moments), layout) in
                result.iter_mut().zip(&mut moments).zip(&self.layouts)
            {
                if layout.holds(point[self.up]) {
                    centers.mass[axis] += value;
                    for (moment, coordinate) in moments[axis].iter_mut().zip(point) {
                        *moment += value * coordinate;
                    }
                }
            }
        }
        if self.up == 1 {
            return Ok(result);
        }
        for (centers, moments) in result.iter_mut().zip(&moments) {
            let [mx, my] = centers.mass;
            if mx > 0.0 && my > 0.0 {
                // The inertia along Y acts at x, and the one along X at y.
                let center = [moments[1][0] / my, moments[0][1] / mx];
                finite(&center)?;
                centers.center_of_mass = Some(center);
            }
        }
        for (story, center) in self.rigidity(system, check)? {
            result[story].center_of_rigidity = Some(center);
        }
        Ok(result)
    }

    /// Nodal mass that moves along X or Y, by ascending degree of freedom: node, coordinates,
    /// axis, and mass.
    fn lateral_masses<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
    ) -> EResult<Vec<LateralMass>> {
        let map = system.dof_map();
        let mass = system.global_mass(MassKind::Lumped);
        let mut found = Vec::new();
        for row in 0..mass.rows() {
            let (node, dof) = map.label(DofIndex(row as u32))?;
            let axis = dof.index();
            if axis > 1 || axis == self.up {
                continue;
            }
            let mut value = 0.0;
            for p in mass.row_offsets()[row]..mass.row_offsets()[row + 1] {
                let column = DofIndex(mass.column_indices()[p] as u32);
                if map.label(column)?.1 == dof {
                    value += mass.values()[p];
                }
            }
            if value != 0.0 {
                found.push((node, map.coordinates(node)?, axis, value));
            }
        }
        Ok(found)
    }

    /// A unit torque on each upper diaphragm, and the point that it leaves in place.
    fn rigidity<B: LinAlgBackend>(
        &self,
        system: &mut LinearSystem<B>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<(usize, [Real; 2])>> {
        let map = system.dof_map();
        let constraints = system.constraints();
        let mut turned = Vec::new();
        for (story, layout) in self.layouts.iter().enumerate() {
            let mut masters = Vec::new();
            for diaphragm in constraints.diaphragms() {
                let point = map.coordinates(diaphragm.master)?;
                if (point[self.up] - layout.levels.top).abs() <= TOLERANCE {
                    masters.push((diaphragm.master, point));
                }
            }
            let [(master, point)] = masters[..] else {
                continue;
            };
            let index = |dof| -> EResult<Option<usize>> {
                let reduced = constraints.reduced_index(map.global_index(master, dof)?)?;
                Ok(reduced.map(|i| i.0 as usize))
            };
            if let Some(turn) = index(Dof::Rz)? {
                turned.push((story, point, [index(Dof::Ux)?, index(Dof::Uy)?], turn));
            }
        }
        if turned.is_empty() {
            return Ok(vec![]);
        }
        let (rows, columns) = (constraints.free_dofs().len(), turned.len());
        let mut torques = vec![0.0; rows * columns];
        for (column, (.., turn)) in turned.iter().enumerate() {
            torques[turn * columns + column] = 1.0;
        }
        check()?;
        let factor = match system.factorize_free() {
            Err(e) if e.code == "ENG-E-0006" => return Ok(vec![]),
            other => other?,
        };
        let solved = factor.solve_with_check(&DMat::new(rows, columns, torques)?, check)?;
        let mut centers = Vec::with_capacity(columns);
        for (column, (story, point, moves, turn)) in turned.into_iter().enumerate() {
            let value = |row: usize| solved.values()[row * columns + column];
            let [ux, uy] = moves.map(|row| row.map_or(0.0, value));
            let angle = value(turn);
            // u + θ × r = 0.
            let center = [point[0] - uy / angle, point[1] + ux / angle];
            finite(&center)?;
            centers.push((story, center));
        }
        Ok(centers)
    }
}
