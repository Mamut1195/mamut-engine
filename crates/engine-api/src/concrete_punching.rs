//! Punching of the slabs of `concrete_design`: the outline of a slab from its shells, and the
//! control perimeters around a column.
//!
//! The force comes from what the node of the column gives to the shells of the slab, which the
//! analysis reads as a strip of its own; see [`joints`]. It counts the columns above and below,
//! the supports, and the beams, in any case and for each mode of a spectrum.
//! [`engine_design::punching`] has the mechanics.
use crate::concrete_sections::within;
use crate::concrete_slabs::{Column, Slab};
use crate::extensions::optional;
use crate::input::{Execution, Object};
use crate::shell_sections::Body;
use engine_analysis::strips::Joint;
use engine_core::math;
use engine_core::{EResult, EngineError, MemberId};
use engine_design::punching::{
    Column as Shape, Control, Corners, Perimeter, Reinforcement, Slab as Around,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

/// Corners closer than this to the line of their neighbors are not corners, m.
const STRAIGHT: f64 = 1e-6;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Punching {
    #[serde(deserialize_with = "crate::extensions::nonempty")]
    corners: String,
    /// Part of the moments about the first bars and about the normal to them that the shear
    /// around the column carries; bending carries the rest.
    pub moment_shares: [f64; 2],
    /// What the slab goes beyond its shells at the free edges, m.
    #[serde(default)]
    overhang: f64,
    /// Largest distance from the faces of the column to an opening that counts, m; without
    /// it, all of them do.
    #[serde(default, deserialize_with = "optional")]
    opening_distance: Option<f64>,
    perimeters: Vec<Object<PerimeterInput>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PerimeterInput {
    /// From the faces of the column, m.
    distance: f64,
    /// Effective depth, m.
    depth: f64,
    /// Shear stress that the concrete resists, Pa.
    strength: f64,
    #[serde(default, deserialize_with = "optional")]
    reinforcement: Option<Object<ReinforcementInput>>,
}

/// Studs or vertical legs that cross a perimeter.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReinforcementInput {
    /// Of a row around the column, m².
    area: f64,
    /// Between rows, m.
    spacing: f64,
    strength: f64,
    strut_cot: f64,
}

/// A perimeter ready to compare.
pub(crate) struct Checked {
    pub distance: f64,
    pub depth: f64,
    /// Stress that it resists, Pa.
    pub resisted: f64,
    pub perimeter: Perimeter,
    /// Shape of the perimeter before the edges cut it.
    pub control: Control,
    /// See [`Punching::moment_shares`].
    pub moment_shares: [f64; 2],
}

type Point = [f64; 2];

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

/// Strip with what the node of a column gives to its slab.
pub(crate) fn strip(slab: &Slab, column: &Column) -> String {
    format!("concrete_design.slabs.{}.{}", slab.id, column.id)
}

/// The strips that punching needs, besides those of the model. The force goes along the axes of
/// [`Slab::view`].
pub(crate) fn joints(e: &Execution) -> EResult<Vec<Joint>> {
    let mut joints = Vec::new();
    let Some(options) = &e.concrete_design else {
        return Ok(joints);
    };
    for Object(slab) in &options.slabs {
        let columns = slab.columns.iter().map(|c| &c.0);
        for column in columns.filter(|c| c.punching.is_some()) {
            let view = slab.view(e, column.node)?;
            let mut parts = Vec::new();
            for shell in e.shells.iter().filter(|s| s.nodes.contains(&column.node)) {
                if slab.shells.contains(&shell.id) {
                    let points = shell.nodes.iter().map(|id| view.point(*id));
                    parts.push((MemberId(shell.id), points.collect::<EResult<_>>()?));
                }
            }
            if parts.is_empty() {
                return Err(invalid(format!(
                    "slab {}, column {}: its node is not in the slab.",
                    slab.id, column.id
                )));
            }
            joints.push(Joint {
                id: strip(slab, column),
                parts,
                node: view.origin,
                axes: view.axes,
            });
        }
    }
    Ok(joints)
}

impl Punching {
    /// The control perimeters of a column, from its node, in the axes of the slab.
    pub fn perimeters(&self, e: &Execution, slab: &Slab, column: &Column) -> EResult<Vec<Checked>> {
        let shape = shape(column.size, column.diameter)?;
        let Floor { mut loops, borders } = floor(e, slab, column)?;
        for Object(perimeter) in &self.perimeters {
            let leaves = |border: &&[Point; 2]| gap(&border[..], &shape) < perimeter.distance;
            let far = borders.iter().filter(leaves);
            let far = far.map(|[a, b]| to_segment([0.0; 2], *a, *b));
            if let Some(far) = far.reduce(f64::min) {
                return Err(invalid(format!(
                    "the perimeter at {} m leaves the shells of the slab, which end {far} m from the column's node: \
                     put in this slab all those around it, with one solid zone.",
                    perimeter.distance
                )));
            }
        }
        let mut outer = loops.swap_remove(0);
        if self.overhang < 0.0 {
            return Err(invalid("`overhang` cannot be negative."));
        }
        if self.overhang > 0.0 {
            outer = grown(&outer, self.overhang);
        }
        if let Some(most) = self.opening_distance {
            loops.retain(|hole| gap(hole, &shape) <= most);
        }
        let around = Around {
            outline: Some(outer),
            openings: loops,
        };
        self.around(shape, &around, |_, control| Some(edges(control, &around)))
    }

    /// Those of a footing, whose outline is known. They close around the column, and the edges
    /// only cut them: the ground pushes on what is inside. `reach` says which ones lie on the
    /// footing, and the others are left out.
    pub fn in_footing(
        &self,
        shape: Shape,
        outline: Vec<Point>,
        reach: &[bool],
    ) -> EResult<Vec<Checked>> {
        if self.overhang != 0.0 || self.opening_distance.is_some() {
            return Err(invalid(
                "`overhang` and `opening_distance` are only for slabs.",
            ));
        }
        let around = Around {
            outline: Some(outline),
            openings: vec![],
        };
        self.around(shape, &around, |i, _| reach[i].then(Vec::new))
    }

    pub fn distances(&self) -> impl Iterator<Item = f64> + '_ {
        self.perimeters.iter().map(|p| p.0.distance)
    }

    fn around(
        &self,
        shape: Shape,
        around: &Around,
        edges: impl Fn(usize, &Control) -> Option<Vec<Vec<usize>>>,
    ) -> EResult<Vec<Checked>> {
        if self.perimeters.is_empty() {
            return Err(invalid("`punching` needs `perimeters`."));
        }
        let corners = match self.corners.as_str() {
            "rounded" => Corners::Rounded,
            "square" => Corners::Square,
            _ => return Err(invalid("`corners` is `rounded` or `square`.")),
        };
        let mut found = Vec::with_capacity(self.perimeters.len());
        for (i, Object(input)) in self.perimeters.iter().enumerate() {
            let place = within(format!("punching.perimeters[{i}]"));
            let control = Control {
                column: shape,
                distance: input.distance,
                corners,
            };
            let Some(edges) = edges(i, &control) else {
                continue;
            };
            let checked = input.build(&control, around, &edges, self.moment_shares);
            found.push(checked.map_err(place)?);
        }
        Ok(found)
    }
}

/// Outline of a column from its center.
pub(crate) fn shape(size: Option<[f64; 2]>, diameter: Option<f64>) -> EResult<Shape> {
    let center = [0.0; 2];
    match (size, diameter) {
        (Some(size), None) => Ok(Shape::Rectangle {
            center,
            size,
            angle: 0.0,
        }),
        (None, Some(diameter)) => Ok(Shape::Circle { center, diameter }),
        _ => Err(invalid("it needs one of `size` and `diameter`.")),
    }
}

impl PerimeterInput {
    /// `edges` are the sets of free edges where the perimeter can end.
    fn build(
        &self,
        control: &Control,
        around: &Around,
        edges: &[Vec<usize>],
        shares: [f64; 2],
    ) -> EResult<Checked> {
        if self.strength.is_nan() || self.strength < 0.0 {
            return Err(invalid("`strength` cannot be negative."));
        }
        let sets: Vec<&[usize]> = edges.iter().map(Vec::as_slice).collect();
        let perimeter = control.shortest(around, &sets).map_err(|mut error| {
            if error.message.contains("center must be inside") {
                error.message.push_str(
                    " The shells end at the node of the column: give `overhang`, what the slab goes beyond them.",
                );
            }
            error
        })?;
        // Checks the depth and the shares.
        let none = engine_design::punching::Loads {
            shear: 0.0,
            moment_x: 0.0,
            moment_y: 0.0,
        };
        perimeter.stresses(none, self.depth, shares)?;
        let steel = match &self.reinforcement {
            Some(Object(r)) => Reinforcement {
                area: r.area,
                spacing: r.spacing,
                strength: r.strength,
                cot: r.strut_cot,
            }
            .stress(perimeter.length())?,
            None => 0.0,
        };
        let resisted = self.strength + steel;
        if resisted == 0.0 {
            return Err(invalid("It needs `strength` or `reinforcement`."));
        }
        Ok(Checked {
            distance: self.distance,
            depth: self.depth,
            resisted,
            perimeter,
            control: *control,
            moment_shares: shares,
        })
    }
}

/// Free edges, alone and in pairs that meet, near enough to shorten a perimeter.
fn edges(control: &Control, around: &Around) -> Vec<Vec<usize>> {
    let outline = around.outline.as_deref().unwrap_or_default();
    let count = outline.len();
    let size = match control.column {
        Shape::Rectangle { size, .. } => math::hypot(size[0], size[1]),
        Shape::Circle { diameter, .. } => diameter,
    };
    // Two legs to an edge farther than half the perimeter are longer than what they replace.
    let reach = PI * (size / 2.0 + control.distance);
    let near: Vec<bool> = (0..count)
        .map(|i| to_segment([0.0; 2], outline[i], outline[(i + 1) % count]) <= reach)
        .collect();
    let mut sets = Vec::new();
    for i in (0..count).filter(|i| near[*i]) {
        sets.push(vec![i]);
        let next = (i + 1) % count;
        if near[next] {
            sets.push(vec![i, next]);
        }
    }
    sets
}

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn turn(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn area(points: &[Point]) -> f64 {
    let next = points.iter().cycle().skip(1);
    points
        .iter()
        .zip(next)
        .map(|(a, b)| turn(*a, *b))
        .sum::<f64>()
        / 2.0
}

/// Distance from a point to a segment.
fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (side, arm) = (minus(b, a), minus(p, a));
    let whole = side[0] * side[0] + side[1] * side[1];
    let share = ((arm[0] * side[0] + arm[1] * side[1]) / whole).clamp(0.0, 1.0);
    math::hypot(arm[0] - share * side[0], arm[1] - share * side[1])
}

/// Distance from the faces of a column to an opening.
fn gap(hole: &[Point], column: &Shape) -> f64 {
    let sides = (0..hole.len()).map(|i| (hole[i], hole[(i + 1) % hole.len()]));
    match *column {
        Shape::Circle { center, diameter } => {
            let least = sides.map(|(a, b)| to_segment(center, a, b));
            least.fold(f64::INFINITY, f64::min) - diameter / 2.0
        }
        Shape::Rectangle { size, .. } => {
            let half = size.map(|s| s / 2.0);
            let corners = [[1.0, 1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, -1.0]];
            let corners = corners.map(|[x, y]| [x * half[0], y * half[1]]);
            let outside = |p: Point| {
                let d = [0, 1].map(|i| (p[i].abs() - half[i]).max(0.0));
                math::hypot(d[0], d[1])
            };
            let least = sides.map(|(a, b)| {
                let from = corners.map(|c| to_segment(c, a, b));
                from.into_iter().fold(outside(a), f64::min)
            });
            least.fold(f64::INFINITY, f64::min)
        }
    }
}

/// A counterclockwise outline with its sides moved outward.
fn grown(points: &[Point], by: f64) -> Vec<Point> {
    let count = points.len();
    let normal = |i: usize| {
        let side = minus(points[(i + 1) % count], points[i]);
        let length = math::hypot(side[0], side[1]);
        [side[1] / length, -side[0] / length]
    };
    let corner = |i: usize| {
        let (a, b) = (normal((i + count - 1) % count), normal(i));
        // The corner moves so that it stays on both sides.
        let scale = by / (1.0 + a[0] * b[0] + a[1] * b[1]);
        [0, 1].map(|k| points[i][k] + scale * (a[k] + b[k]))
    };
    (0..count).map(corner).collect()
}

/// A slab and the shells that go on from it at its level, from the node of a column.
struct Floor {
    /// Edges that no other shell shares, as closed lines: the outer one, counterclockwise, and
    /// the openings.
    loops: Vec<Vec<Point>>,
    /// Edges between the slab and the rest, such as those of a solid zone among ribs.
    borders: Vec<[Point; 2]>,
}

fn floor(e: &Execution, slab: &Slab, column: &Column) -> EResult<Floor> {
    let view = slab.view(e, column.node)?;
    let sections = crate::shell_sections::build(e)?;
    // Those of the level, by their sides.
    let mut level: BTreeMap<u32, (&crate::shells::Input, Vec<Point>)> = BTreeMap::new();
    let mut beside: BTreeMap<[u32; 2], Vec<u32>> = BTreeMap::new();
    // Solid ones of the slab.
    let mut own = BTreeSet::new();
    let sorted = |[a, b]: [u32; 2]| [a.min(b), a.max(b)];
    for shell in &e.shells {
        let points = shell.nodes.iter().map(|id| view.at(*id));
        let points = points.collect::<EResult<Vec<_>>>()?;
        let body = Body::of(shell, &sections)?;
        let thickness = body.thickness();
        if points.iter().any(|p| p[2].abs() > thickness) {
            continue;
        }
        let around = shell.nodes.contains(&column.node);
        if matches!(body, Body::Section(ready) if ready.ribbed.is_some()) {
            if around {
                return Err(invalid(format!(
                    "shell {} is around it and has ribs: punching needs a solid zone.",
                    shell.id
                )));
            }
        } else if slab.shells.contains(&shell.id) {
            own.insert(shell.id);
        } else if around {
            return Err(invalid(format!(
                "shell {} is around it and not in the slab.",
                shell.id
            )));
        }
        for side in shell.sides() {
            beside.entry(sorted(side)).or_default().push(shell.id);
        }
        let flat = points.iter().map(|p| [p[0], p[1]]).collect();
        level.insert(shell.id, (shell, flat));
    }
    let mut left: Vec<u32> = own.iter().copied().collect();
    let mut joined = BTreeSet::new();
    let mut borders = Vec::new();
    let mut sides: BTreeMap<[u32; 2], u32> = BTreeMap::new();
    while let Some(id) = left.pop() {
        let Some((shell, flat)) = level.get(&id) else {
            continue;
        };
        if !joined.insert(id) {
            continue;
        }
        for side in shell.sides() {
            let others = beside[&sorted(side)].iter().filter(|other| **other != id);
            for other in others {
                left.push(*other);
                if own.contains(&id) && !own.contains(other) {
                    let [a, b] = [view.at(side[0])?, view.at(side[1])?];
                    borders.push([[a[0], a[1]], [b[0], b[1]]]);
                }
            }
        }
        let against = area(flat) < 0.0;
        for [a, b] in shell.sides() {
            let [a, b] = if against { [b, a] } else { [a, b] };
            // The shell at the other side goes the opposite way.
            if sides.remove(&[b, a]).is_none() {
                sides.insert([a, b], a);
            }
        }
    }
    let mut next: BTreeMap<u32, u32> = BTreeMap::new();
    for [a, b] in sides.into_keys() {
        if next.insert(a, b).is_some() {
            return Err(invalid(format!(
                "the edge of the slab meets itself at node {a}."
            )));
        }
    }
    let (mut outer, mut holes): (Option<(f64, Vec<Point>)>, _) = (None, vec![]);
    while let Some((start, mut node)) = next.pop_first() {
        let mut points = Vec::new();
        for id in std::iter::once(start).chain(std::iter::from_fn(|| {
            let here = node;
            node = next.remove(&here)?;
            Some(here)
        })) {
            let [x, y, _] = view.at(id)?;
            points.push([x, y]);
        }
        let points = straight(points);
        let size = area(&points);
        if size < 0.0 {
            holes.push(points);
        } else if surrounds(&points) && outer.as_ref().is_none_or(|(most, _)| size < *most) {
            outer = Some((size, points));
        }
    }
    let (_, outer) = outer.ok_or_else(|| invalid("its node is not in the slab."))?;
    let mut all = vec![outer];
    all.extend(holes);
    Ok(Floor {
        loops: all,
        borders,
    })
}

/// Whether the origin is inside a closed line, or on it.
fn surrounds(points: &[Point]) -> bool {
    let sides = || (0..points.len()).map(|i| (points[i], points[(i + 1) % points.len()]));
    let on = sides().any(|(a, b)| to_segment([0.0; 2], a, b) <= STRAIGHT);
    let crossed = sides().filter(|(a, b)| {
        (a[1] > 0.0) != (b[1] > 0.0) && a[0] - a[1] * (b[0] - a[0]) / (b[1] - a[1]) > 0.0
    });
    on || crossed.count() % 2 == 1
}

/// Without the points that lie on the line of their neighbors.
fn straight(points: Vec<Point>) -> Vec<Point> {
    let count = points.len();
    let corner = |i: usize| {
        let [a, b, c] = [
            points[(i + count - 1) % count],
            points[i],
            points[(i + 1) % count],
        ];
        let side = minus(c, a);
        turn(side, minus(b, a)).abs() > STRAIGHT * math::hypot(side[0], side[1])
    };
    (0..count)
        .filter(|i| corner(*i))
        .map(|i| points[i])
        .collect()
}
