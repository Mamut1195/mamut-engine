//! Forces of a strip: chosen members and surfaces read as one bar.
//!
//! A strip has an axis from one point to another, like a member, and gives the resultants of
//! its parts on planes normal to it. It serves for a coupling beam or a wall made of shells,
//! a band of a slab, or a beam together with its slab. The recovery fills one
//! [`StripResult`] per strip from the same end actions that balance the nodes, so the
//! resultants are in equilibrium with the loads for any mesh. A plane that crosses an element
//! between its nodes also takes the loads that act on it beyond the plane, except those that a
//! surface already has at its nodes.
//!
//! Every value is linear in the response, as in [`crate::stories`]. ENG-ANL-014 has the
//! derivation.

use crate::cuts::{cross, dot, moved, turned};
use crate::finite;
use crate::results::StationResult;
use engine_contracts::MemberLoad;
use engine_core::math;
use engine_core::{EResult, EngineError, EntityRef, MemberId, Real};
use std::collections::{BTreeMap, BTreeSet};

/// Nodes within 1 mm of a plane are on it.
const TOLERANCE: Real = 1e-3;

/// Strip to read.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    /// Unique identifier.
    pub id: String,
    /// Its members and surfaces, with the coordinates of their nodes in the order of each
    /// element.
    pub parts: Vec<(MemberId, Vec<[Real; 3]>)>,
    /// Points where its axis starts and ends, m. The moments are about the axis.
    pub ends: [[Real; 3]; 2],
    /// Direction whose part normal to the axis is local z, as in a member.
    pub orientation: [Real; 3],
    /// Where to cut, x/L from 0 to 1 in increasing order. Empty: at every line of nodes.
    pub positions: Vec<Real>,
}

/// What a node gives to some of its elements, read as a strip with one station: for example, a
/// column to its slab.
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    /// Unique among the strips.
    pub id: String,
    /// Elements that receive it, with the coordinates of their nodes.
    pub parts: Vec<(MemberId, Vec<[Real; 3]>)>,
    /// Place of the node, m.
    pub node: [Real; 3],
    /// Unit vectors normal to each other. The station has the force along them and then the
    /// moment about them.
    pub axes: [[Real; 3]; 3],
}

/// Resultants of a strip in one case.
#[derive(Clone, Debug, PartialEq)]
pub struct StripResult {
    /// Strip identifier.
    pub id: String,
    /// `[N, Vy, Vz, T, My, Mz]` on the positive face in local axes, as in a member. A cut
    /// inside has two stations: before and after the loads and supports at its nodes.
    pub stations: Vec<StationResult>,
}

impl StripResult {
    /// Visits every value, always in the same order.
    pub(crate) fn visit(&mut self, visit: &mut dyn FnMut(&mut Real)) {
        for station in &mut self.stations {
            station.forces_local.iter_mut().for_each(&mut *visit);
        }
    }

    /// Whether both have the same strip and stations.
    pub(crate) fn matches(&self, other: &Self) -> bool {
        let places = |s: &Self| s.stations.iter().map(|s| s.position).collect::<Vec<_>>();
        self.id == other.id && places(self) == places(other)
    }
}

/// Part of the forces of an element that crosses a station.
#[derive(Clone, Debug)]
struct Cut {
    strip: usize,
    station: usize,
    /// −1 where the nodes are before the plane, so that the element pulls them.
    sign: Real,
    /// Nodes on the outer side: position in the element and arm from the point of the axis.
    nodes: Vec<(usize, [Real; 3])>,
    /// The plane, when the element has a part at each side of it.
    plane: Option<Plane>,
}

/// Plane with the outer side where its normal goes.
#[derive(Clone, Copy, Debug)]
struct Plane {
    point: [Real; 3],
    outward: [Real; 3],
}

/// Strips of a model, ready to read any of its cases. Empty by default.
#[derive(Clone, Debug, Default)]
pub struct Strips {
    /// Each strip with its stations and no forces.
    shape: Vec<StripResult>,
    axes: Vec<[[Real; 3]; 3]>,
    cuts: BTreeMap<MemberId, Vec<Cut>>,
}

fn invalid(message: String) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn minus(a: [Real; 3], b: [Real; 3]) -> [Real; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

/// Direction and length of a vector.
fn unit(v: [Real; 3]) -> ([Real; 3], Real) {
    let length = math::sqrt(dot(&v, &v));
    (v.map(|c| c / length), length)
}

/// Local axes and length.
fn frame(strip: &Strip) -> EResult<([[Real; 3]; 3], Real)> {
    let [start, end] = strip.ends;
    finite(&start)?;
    finite(&end)?;
    finite(&strip.orientation)?;
    let (x, length) = unit(minus(end, start));
    if length <= 2.0 * TOLERANCE {
        return Err(invalid(format!(
            "Strip {}: its axis has no length.",
            strip.id
        )));
    }
    let (up, size) = unit(strip.orientation);
    let along = dot(&up, &x);
    let (z, normal) = unit(std::array::from_fn(|i| up[i] - along * x[i]));
    if size == 0.0 || normal < 1e-6 {
        return Err(invalid(format!(
            "Strip {}: the orientation is null or parallel to its axis.",
            strip.id
        )));
    }
    Ok(([x, cross(z, x), z], length))
}

/// Where to cut, x/L.
fn positions(strip: &Strip, nodes: &[Vec<Real>], length: Real) -> EResult<Vec<Real>> {
    let near = TOLERANCE / length;
    if !strip.positions.is_empty() {
        let given = &strip.positions;
        let inside = given.iter().all(|p| (0.0..=1.0).contains(p));
        if !inside || given.windows(2).any(|w| w[1] - w[0] <= near) {
            return Err(invalid(format!(
                "Strip {}: the positions go from 0 to 1 in increasing order.",
                strip.id
            )));
        }
        return Ok(given.clone());
    }
    let shares = nodes.iter().flatten().map(|along| along / length);
    let mut inner: Vec<_> = shares.filter(|p| *p > near && *p < 1.0 - near).collect();
    inner.sort_by(Real::total_cmp);
    let mut found = vec![0.0];
    for position in inner {
        if found.last().is_some_and(|last| position - last > near) {
            found.push(position);
        }
    }
    found.push(1.0);
    Ok(found)
}

impl Strips {
    /// Finds what crosses each station.
    ///
    /// ENG-E-0002 for a repeated identifier or part; ENG-E-0008 for nonfinite values;
    /// ENG-E-0010 for a strip without parts, length, or local z, positions out of order, or a
    /// plane that crosses none of its parts.
    pub fn new(strips: &[Strip]) -> EResult<Self> {
        let mut result = Self::default();
        let mut ids = BTreeSet::new();
        for (index, strip) in strips.iter().enumerate() {
            let repeated = |what: String| EngineError::new("ENG-E-0002", what);
            if !ids.insert(&strip.id) {
                return Err(repeated(format!("Strip {} is repeated.", strip.id)));
            }
            if strip.parts.is_empty() {
                return Err(invalid(format!("Strip {} has no parts.", strip.id)));
            }
            let mut known = BTreeSet::new();
            for (id, _) in &strip.parts {
                if !known.insert(*id) {
                    let mut error =
                        repeated(format!("Strip {}: part {} is repeated.", strip.id, id.0));
                    error.entities.push(EntityRef::Member(*id));
                    return Err(error);
                }
            }
            let (axes, length) = frame(strip)?;
            let start = strip.ends[0];
            // Distance of each node along the axis.
            let nodes: Vec<Vec<Real>> = strip
                .parts
                .iter()
                .map(|(_, points)| {
                    let along = points.iter().map(|p| dot(&minus(*p, start), &axes[0]));
                    along.collect()
                })
                .collect();
            let mut stations = Vec::new();
            for position in positions(strip, &nodes, length)? {
                let at = position * length;
                let point: [Real; 3] = std::array::from_fn(|i| start[i] + at * axes[0][i]);
                // Just before the plane and just after it, inside the strip.
                for (after, there) in [(false, at > TOLERANCE), (true, at < length - TOLERANCE)] {
                    if !there {
                        continue;
                    }
                    let mut crossed = false;
                    for ((id, points), along) in strip.parts.iter().zip(&nodes) {
                        let outer: Vec<_> = (0..points.len())
                            .filter(|&i| {
                                if after {
                                    along[i] <= at + TOLERANCE
                                } else {
                                    along[i] >= at - TOLERANCE
                                }
                            })
                            .map(|i| (i, minus(points[i], point)))
                            .collect();
                        if outer.is_empty() || outer.len() == points.len() {
                            continue;
                        }
                        crossed = true;
                        let side = if after { -1.0 } else { 1.0 };
                        let out = |a: &Real| side * (a - at);
                        let split = along.iter().any(|a| out(a) > TOLERANCE)
                            && along.iter().any(|a| out(a) < -TOLERANCE);
                        result.cuts.entry(*id).or_default().push(Cut {
                            strip: index,
                            station: stations.len(),
                            sign: if after { -1.0 } else { 1.0 },
                            nodes: outer,
                            plane: split.then(|| Plane {
                                point,
                                outward: axes[0].map(|c| side * c),
                            }),
                        });
                    }
                    if !crossed {
                        return Err(invalid(format!(
                            "Strip {}: none of its parts crosses the plane at x/L {position}.",
                            strip.id
                        )));
                    }
                    stations.push(StationResult {
                        position,
                        forces_local: [0.0; 6],
                    });
                }
            }
            result.axes.push(axes);
            result.shape.push(StripResult {
                id: strip.id.clone(),
                stations,
            });
        }
        Ok(result)
    }

    /// Adds joints after the strips.
    ///
    /// ENG-E-0002 for a repeated identifier; ENG-E-0010 for a joint that no part has.
    pub fn with_joints(mut self, joints: &[Joint]) -> EResult<Self> {
        for joint in joints {
            if self.shape.iter().any(|s| s.id == joint.id) {
                let text = format!("Strip {} is repeated.", joint.id);
                return Err(EngineError::new("ENG-E-0002", text));
            }
            let strip = self.shape.len();
            let mut found = false;
            for (id, points) in &joint.parts {
                let arms = points.iter().map(|p| minus(*p, joint.node)).enumerate();
                let nodes: Vec<_> = arms.filter(|(_, d)| unit(*d).1 <= TOLERANCE).collect();
                found |= !nodes.is_empty();
                self.cuts.entry(*id).or_default().push(Cut {
                    strip,
                    station: 0,
                    sign: 1.0,
                    nodes,
                    plane: None,
                });
            }
            if !found {
                return Err(invalid(format!(
                    "Strip {}: no part has its node.",
                    joint.id
                )));
            }
            self.axes.push(joint.axes);
            self.shape.push(StripResult {
                id: joint.id.clone(),
                stations: vec![StationResult {
                    position: 0.0,
                    forces_local: [0.0; 6],
                }],
            });
        }
        Ok(self)
    }

    /// Stations of all the strips.
    pub fn stations(&self) -> usize {
        self.shape.iter().map(|s| s.stations.len()).sum()
    }

    pub(crate) fn crosses(&self, id: MemberId) -> bool {
        self.cuts.contains_key(&id)
    }

    /// The stations without forces yet.
    pub(crate) fn start(&self) -> Vec<StripResult> {
        self.shape.clone()
    }

    /// Adds what the nodes of an element apply on it.
    pub(crate) fn add(
        &self,
        results: &mut [StripResult],
        id: MemberId,
        action: &dyn Fn(usize) -> [Real; 6],
    ) -> EResult<()> {
        for cut in self.cuts.get(&id).into_iter().flatten() {
            let station = &mut results[cut.strip].stations[cut.station];
            for (node, arm) in &cut.nodes {
                let found = turned(moved(action(*node), *arm), &self.axes[cut.strip]);
                for (sum, value) in station.forces_local.iter_mut().zip(found) {
                    *sum += cut.sign * value;
                }
            }
            finite(&station.forces_local)?;
        }
        Ok(())
    }

    /// Whether a plane leaves loads of an element out of [`Self::add`].
    pub(crate) fn splits(&self, id: MemberId) -> bool {
        let cuts = self.cuts.get(&id).into_iter().flatten();
        cuts.into_iter().any(|cut| cut.plane.is_some())
    }

    /// Adds the loads that act on the part of an element beyond each plane between its nodes.
    /// `corners` are the ends of the loaded part of a member, or the nodes of a surface in
    /// order, whose local z is `normal`.
    pub(crate) fn add_loads(
        &self,
        results: &mut [StripResult],
        id: MemberId,
        (corners, normal): (&[[Real; 3]], [Real; 3]),
        loads: &[MemberLoad],
    ) -> EResult<()> {
        for cut in self.cuts.get(&id).into_iter().flatten() {
            let Some(plane) = &cut.plane else { continue };
            let station = &mut results[cut.strip].stations[cut.station];
            for load in loads {
                let total = if let [a, b] = corners {
                    plane.on_member([*a, *b], load)
                } else {
                    plane.on_surface(corners, normal, load)
                };
                let found = turned(total, &self.axes[cut.strip]);
                for (sum, value) in station.forces_local.iter_mut().zip(found) {
                    *sum += cut.sign * value;
                }
            }
            finite(&station.forces_local)?;
        }
        Ok(())
    }
}

/// Adds a force and a moment at a place, seen from a point.
fn push(total: &mut [Real; 6], arm: [Real; 3], [force, moment]: [[Real; 3]; 2]) {
    let [f, m] = [force, moment];
    let own = moved([f[0], f[1], f[2], m[0], m[1], m[2]], arm);
    for (total, own) in total.iter_mut().zip(own) {
        *total += own;
    }
}

impl Plane {
    fn beyond(&self, point: [Real; 3]) -> Real {
        dot(&minus(point, self.point), &self.outward)
    }

    /// Resultant about the point of the plane of what acts on a member beyond it.
    fn on_member(&self, [a, b]: [[Real; 3]; 2], load: &MemberLoad) -> [Real; 6] {
        let mut total = [0.0; 6];
        let span = minus(b, a);
        let length = math::sqrt(dot(&span, &span));
        let (load, beside) = load.on_axis();
        // The plane cuts the axis, and the forces push where they act.
        let at = |s: Real| std::array::from_fn(|i| a[i] + s * span[i]);
        let arm = |s: Real| {
            let place = minus(at(s), self.point);
            [0, 1, 2].map(|i| place[i] + beside[i])
        };
        let (start, end) = (self.beyond(a), self.beyond(b));
        // x/L of the part beyond.
        let [from, to] = match (start >= 0.0, end >= 0.0) {
            (true, true) => [0.0, 1.0],
            (false, false) => [0.0, 0.0],
            (true, false) => [0.0, start / (start - end)],
            (false, true) => [start / (start - end), 1.0],
        };
        match load {
            MemberLoad::Uniform {
                force_per_length: q,
                moment_per_length: m,
            } => {
                let piece = (to - from) * length;
                let both = [q.map(|q| q * piece), m.map(|m| m * piece)];
                push(&mut total, arm((from + to) / 2.0), both);
            }
            MemberLoad::Weight {
                force_per_length: q,
            } => {
                let piece = (to - from) * length;
                push(
                    &mut total,
                    arm((from + to) / 2.0),
                    [q.map(|q| q * piece), [0.0; 3]],
                );
            }
            MemberLoad::Trapezoidal {
                start,
                end,
                force_per_length_start: q,
                force_per_length_end: r,
            } => {
                let (low, high) = (from.max(*start), to.min(*end));
                if high > low {
                    // Two Gauss points are exact for the moment of a linear load.
                    let half = (high - low) / 2.0;
                    let reach = half / math::sqrt(3.0);
                    for s in [low + half - reach, low + half + reach] {
                        let share = (s - start) / (end - start);
                        let force = |i: usize| (q[i] + share * (r[i] - q[i])) * half * length;
                        push(&mut total, arm(s), [[0, 1, 2].map(force), [0.0; 3]]);
                    }
                }
            }
            MemberLoad::Point {
                position,
                force,
                moment,
            } if self.beyond(at(*position)) >= -TOLERANCE => {
                push(&mut total, arm(*position), [*force, *moment]);
            }
            _ => {}
        }
        total
    }

    /// The same on a flat surface.
    fn on_surface(&self, corners: &[[Real; 3]], normal: [Real; 3], load: &MemberLoad) -> [Real; 6] {
        let mut total = [0.0; 6];
        let part = clipped(corners, |p| self.beyond(p));
        // Force per area at some level, and its increase per metre below it.
        let (part, force, increase, level) = match *load {
            MemberLoad::Surface { force_per_area } => (part, force_per_area, [0.0; 3], 0.0),
            MemberLoad::Pressure {
                level,
                at_level,
                gradient,
            } => (
                clipped(&part, |p| level - p[2]),
                normal.map(|n| n * at_level),
                normal.map(|n| n * gradient),
                level,
            ),
            _ => return total,
        };
        for i in 2..part.len() {
            let [a, b, c] = [part[0], part[i - 1], part[i]];
            let area = cross(minus(b, a), minus(c, a));
            let area = math::sqrt(dot(&area, &area)) / 2.0;
            // The middles of the sides are exact for the moment of a linear pressure.
            for [p, q] in [[a, b], [b, c], [c, a]] {
                let middle: [Real; 3] = std::array::from_fn(|k| (p[k] + q[k]) / 2.0);
                let below = level - middle[2];
                let force: [Real; 3] =
                    std::array::from_fn(|k| (force[k] + increase[k] * below) * area / 3.0);
                push(&mut total, minus(middle, self.point), [force, [0.0; 3]]);
            }
        }
        total
    }
}

/// Part of a convex polygon where a linear function is not negative.
fn clipped(corners: &[[Real; 3]], inside: impl Fn([Real; 3]) -> Real) -> Vec<[Real; 3]> {
    let mut found = Vec::with_capacity(corners.len() + 1);
    for (i, a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % corners.len()];
        let (here, there) = (inside(*a), inside(b));
        if here >= 0.0 {
            found.push(*a);
        }
        if (here >= 0.0) != (there >= 0.0) {
            let s = here / (here - there);
            found.push(std::array::from_fn(|k| a[k] + s * (b[k] - a[k])));
        }
    }
    found
}
