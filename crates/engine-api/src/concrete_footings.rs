//! Footings of `concrete_design`: the column over each footing of `foundations`, its sections,
//! and the perimeters where it can punch.
use crate::concrete_members::named;
use crate::concrete_punching::{shape, Checked, Punching};
use crate::concrete_sections::{unique, within, Input, Options};
use crate::concrete_slabs::{not_turned, strip_section};
use crate::extensions::optional;
use crate::foundations::Footing as Base;
use crate::input::{Execution, Object};
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_design::punching::{Column, Control, Corners};
use engine_geo::footing::{Plan, Point};
use serde::Deserialize;
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2};

/// Sides of the line that stands for a quarter of a circle, inside it.
const ARC: u32 = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Footing {
    /// The one of `foundations`.
    pub footing: String,
    /// Sides of the column along those of the footing, or `diameter`.
    #[serde(default, deserialize_with = "optional")]
    size: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    diameter: Option<f64>,
    /// Cases and combinations that bend it.
    pub strength: Vec<String>,
    /// Those of service, for stresses and cracks.
    #[serde(default)]
    pub service: Vec<String>,
    /// Sections with the bars along each side, whose local z goes to the top face.
    #[serde(default, deserialize_with = "optional")]
    sections: Option<[String; 2]>,
    /// From the faces of the column to where the shear is compared, along each side, m.
    #[serde(default)]
    pub shear_distances: [f64; 2],
    /// Adds the tension of the struts of shear to the bars, there where it is compared.
    #[serde(default)]
    pub shear_tension: bool,
    /// Width centered on the column that has the bars of each direction, across them, m;
    /// without it, that of the footing.
    #[serde(default, deserialize_with = "optional")]
    bands: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    punching: Option<Object<Punching>>,
    /// Those over the `more_nodes` of a combined footing.
    #[serde(default)]
    more_columns: Vec<Object<Another>>,
    /// Asks for each case apart, not only for the worst.
    #[serde(default)]
    pub results_by_case: bool,
    /// Sections whose moment and shear are asked for.
    #[serde(default)]
    cuts: Vec<Object<Cut>>,
    /// Even sections of the diagrams along each side, both ends included.
    #[serde(default, deserialize_with = "optional")]
    pub stations: Option<usize>,
}

/// Section across the bars of a direction.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cut {
    direction: String,
    /// From the first node, along that side, m.
    at: f64,
}

/// Largest number of `stations`.
const MAX_STATIONS: usize = 101;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Another {
    node: u32,
    #[serde(default, deserialize_with = "optional")]
    size: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    diameter: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    punching: Option<Object<Punching>>,
}

/// A column over its footing.
pub(crate) struct Spot<'a> {
    pub node: u32,
    /// From the first node, along the sides of the footing.
    pub at: Point,
    /// Half its sides where it bends the footing: for a round one, those of the square inside.
    pub half: [f64; 2],
    shape: Column,
    punching: Option<&'a Punching>,
}

impl<'a> Spot<'a> {
    fn new(
        node: u32,
        at: Point,
        size: Option<[f64; 2]>,
        diameter: Option<f64>,
        punching: &'a Option<Object<Punching>>,
    ) -> EResult<Self> {
        let shape = shape(size, diameter)?;
        Ok(Self {
            node,
            at,
            half: half(&shape),
            shape,
            punching: punching.as_ref().map(|p| &p.0),
        })
    }
}

/// Half the sides of a column where it bends a footing.
pub(crate) fn half(shape: &Column) -> [f64; 2] {
    match shape {
        Column::Rectangle { size, .. } => size.map(|s| s / 2.0),
        Column::Circle { diameter, .. } => [diameter * FRAC_1_SQRT_2 / 2.0; 2],
    }
}

/// Side along which the columns of a combined footing are in a row; `None` with one column.
pub(crate) fn row(spots: &[Spot<'_>]) -> EResult<Option<usize>> {
    if spots.len() < 2 {
        return Ok(None);
    }
    let ends = |i: usize, sign: f64| spots.iter().map(move |s| sign * s.at[i] + s.half[i]);
    // Room that a line along each side has inside all the columns.
    let shared = [1, 0].map(|i| {
        let least = |sign| ends(i, sign).fold(f64::INFINITY, f64::min);
        least(1.0) + least(-1.0)
    });
    let along = usize::from(shared[1] > shared[0]);
    if shared[along] <= 0.0 {
        return Err(invalid(
            "the columns must be in a row along one of its sides. With several rows it bends as a slab: model it with shells.",
        ));
    }
    Ok(Some(along))
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

impl Footing {
    pub fn base<'e>(&self, e: &'e Execution) -> EResult<&'e Base> {
        let all = e.foundations.as_ref();
        let all = all.ok_or_else(|| invalid("`footings` needs those of `foundations`."))?;
        all.footing(&self.footing)
    }

    pub fn sections<'a>(&self, options: &'a Options) -> EResult<Option<[&'a Input; 2]>> {
        let Some([first, second]) = &self.sections else {
            return Ok(None);
        };
        Ok(Some([options.section(first)?, options.section(second)?]))
    }

    /// Side and place of each of its `cuts`.
    pub fn cuts(&self) -> EResult<Vec<(usize, f64)>> {
        let cut = |Object(cut): &Object<Cut>| match cut.direction.as_str() {
            "along" => Ok((0, cut.at)),
            "across" => Ok((1, cut.at)),
            other => Err(invalid(format!(
                "`direction` of `cuts` must be along or across, not {other}."
            ))),
        };
        self.cuts.iter().map(cut).collect()
    }

    /// Cases of strength and of service, once each.
    pub fn cases(&self) -> Vec<String> {
        let mut all: Vec<String> = Vec::new();
        for name in self.strength.iter().chain(&self.service) {
            if !all.contains(name) {
                all.push(name.clone());
            }
        }
        all
    }

    /// Rows of its cases, `cuts`, and `stations`.
    pub fn rows(&self) -> usize {
        let columns = 1 + self.more_columns.len();
        let places = self.cuts.len() + 2 * self.stations.unwrap_or(0);
        let places = places + usize::from(self.results_by_case);
        (self.strength.len() + self.service.len()).saturating_mul(columns * places)
    }

    /// Its columns, in the order of the nodes of the footing.
    pub fn spots(&self, e: &Execution, base: &Base) -> EResult<Vec<Spot<'_>>> {
        let more = || self.more_columns.iter().map(|c| &c.0);
        if let Some(other) = more().find(|c| !base.more_nodes.contains(&c.node)) {
            let text = format!(
                "node {} of `more_columns` is not one of the `more_nodes` of the footing.",
                other.node
            );
            return Err(invalid(text));
        }
        let mut spots = Vec::with_capacity(1 + base.more_nodes.len());
        for (node, at) in base.nodes().zip(base.spots(e)?) {
            if node == base.node {
                spots.push(Spot::new(
                    node,
                    at,
                    self.size,
                    self.diameter,
                    &self.punching,
                )?);
                continue;
            }
            let mut own = more().filter(|c| c.node == node);
            let (Some(c), None) = (own.next(), own.next()) else {
                let text = format!("`more_columns` needs the column of node {node} once.");
                return Err(invalid(text));
            };
            spots.push(Spot::new(node, at, c.size, c.diameter, &c.punching)?);
        }
        Ok(spots)
    }

    /// Width whose bars take the whole moment of direction `i` at one of the columns, inside
    /// the footing. That of two neighbors in a row ends halfway between them.
    pub fn width(&self, base: &Base, spots: &[Spot<'_>], i: usize, k: usize) -> f64 {
        let across = 1 - i;
        let Some(bands) = self.bands else {
            return base.size[across];
        };
        let own = spots[k].at;
        let [mut low, mut high] = limits(base, across, own);
        if row(spots).ok().flatten() == Some(across) {
            for other in spots {
                let middle = (other.at[across] - own[across]) / 2.0;
                if middle > 0.0 {
                    high = high.min(middle);
                } else if middle < 0.0 {
                    low = low.max(middle);
                }
            }
        }
        high.min(bands[i] / 2.0) - low.max(-bands[i] / 2.0)
    }

    /// The perimeters that lie on the footing around a column, from its node, with the part of
    /// the plan inside each. One that goes beyond every side does not punch.
    pub fn perimeters(
        &self,
        base: &Base,
        spots: &[Spot<'_>],
        k: usize,
    ) -> EResult<Vec<(Checked, Plan)>> {
        let own = &spots[k];
        let Some(punching) = own.punching else {
            return Ok(vec![]);
        };
        let [x, y] = own.at;
        let mut reach = Vec::new();
        for distance in punching.distances() {
            let half = match own.shape {
                Column::Rectangle { size, .. } => size.map(|s| s / 2.0 + distance),
                Column::Circle { diameter, .. } => [diameter / 2.0 + distance; 2],
            };
            let lies = [0, 1].iter().any(|&k| {
                let [low, high] = limits(base, k, own.at);
                low < -half[k] || half[k] < high
            });
            let meets = |other: &&Spot<'_>| {
                other.node != own.node
                    && [0, 1]
                        .iter()
                        .all(|&i| (other.at[i] - own.at[i]).abs() < half[i] + other.half[i])
            };
            if let Some(other) = spots.iter().find(meets).filter(|_| lies) {
                return Err(invalid(format!(
                    "node {}: the perimeter at {distance} m reaches the column of node {}. Leave it out: there the shear across the whole width governs.",
                    own.node, other.node
                )));
            }
            reach.push(lies);
        }
        let outline = base
            .plan()?
            .vertices()
            .iter()
            .map(|v| [v[0] - x, v[1] - y])
            .collect();
        let found = punching.in_footing(own.shape, outline, &reach)?;
        let inside = |checked: Checked| {
            let points = inside(&checked.control, base, own.at);
            Ok((checked, Plan::polygon(points)?))
        };
        found.into_iter().map(inside).collect()
    }

    fn check(&self, e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
        let base = self.base(e)?;
        if self.strength.is_empty() {
            return Err(invalid("it needs `strength`."));
        }
        for names in [&self.strength, &self.service] {
            named(known, names).map_err(|text| EngineError::new("ENG-E-0003", text))?;
        }
        let spots = self.spots(e, base)?;
        for spot in &spots {
            for (k, half) in spot.half.into_iter().enumerate() {
                let [low, high] = limits(base, k, spot.at);
                let positive = half.is_finite() && half > 0.0;
                // A column at the edge of the footing is over it, whatever the rounding.
                let reach = half - 1e-9 * base.size[k];
                if !positive || low > -reach || reach > high {
                    let text =
                        format!("the column of node {} must be over the footing.", spot.node);
                    return Err(invalid(text));
                }
            }
        }
        if row(&spots)?.is_some() && self.bands.is_none() {
            return Err(invalid(
                "a combined footing needs `bands`: near each column, the bars across the row take its load in their own width.",
            ));
        }
        let tied = e.foundations.as_ref();
        let tied = tied.and_then(|f| f.straps_of(&base.id).next());
        if let (Some(strap), true) = (tied, self.punching.is_some()) {
            return Err(invalid(format!(
                "`punching` has no meaning with strap {}, which crosses the perimeter and carries part of the load. Compare the shear of the strap in `straps`.",
                strap.id
            )));
        }
        check_stations(self.stations)?;
        for (side, at) in self.cuts()? {
            let [low, high] = limits(base, side, [0.0; 2]);
            if !(low..=high).contains(&at) {
                let direction = ["along", "across"][side];
                return Err(invalid(format!(
                    "a cut {direction} at {at} m is not on the footing, which goes from {low} m to {high} m from its node."
                )));
            }
        }
        if base.strip {
            if spots.iter().any(|s| s.punching.is_some()) {
                return Err(invalid("the wall over a `strip` does not punch it."));
            }
            let covered = 2.0 * spots[0].half[1];
            if covered < base.size[1] * (1.0 - 1e-9) {
                return Err(invalid(format!(
                    "over a `strip`, `size` has the thickness of the wall and the length of the slice, {} m.",
                    base.size[1]
                )));
            }
        }
        let distances = self.shear_distances.iter();
        if distances.into_iter().any(|d| !d.is_finite() || *d < 0.0) {
            return Err(invalid("`shear_distances` cannot be negative."));
        }
        // The bars of each direction go across the other side of the column.
        for spot in &spots {
            let across = [spot.half[1], spot.half[0]];
            for (band, half) in self.bands.into_iter().flatten().zip(across) {
                if !band.is_finite() || band < 2.0 * half {
                    return Err(invalid("`bands` must be at least as wide as the column."));
                }
            }
        }
        let sections = self.sections(options)?;
        let sheared = |sections: &[&Input; 2]| sections.iter().all(|s| s.shear.is_some());
        if self.shear_tension && !sections.as_ref().is_some_and(sheared) {
            return Err(invalid("`shear_tension` needs `sections` with `shear`."));
        }
        if !self.service.is_empty() && self.sections.is_none() {
            return Err(invalid("`service` needs `sections`."));
        }
        for section in sections.into_iter().flatten() {
            let strength = strip_section(options, section, !self.service.is_empty())?;
            not_turned(section, &strength, base.thickness)?;
        }
        (0..spots.len()).try_for_each(|k| self.perimeters(base, &spots, k).map(|_| ()))
    }
}

/// Checks the number of even sections of a diagram.
pub(crate) fn check_stations(stations: Option<usize>) -> EResult<()> {
    if stations.is_some_and(|n| !(2..=MAX_STATIONS).contains(&n)) {
        return Err(invalid(format!(
            "`stations` must be between 2 and {MAX_STATIONS}."
        )));
    }
    Ok(())
}

/// Ends of a footing along one of its sides, from a point.
pub(crate) fn limits(base: &Base, side: usize, from: Point) -> [f64; 2] {
    let (center, half) = (base.offset[side] - from[side], base.size[side] / 2.0);
    [center - half, center + half]
}

/// The part of the footing inside a perimeter that closes around the column. Arcs become lines
/// inside them, so it is never larger. `at` is the node of the column.
fn inside(control: &Control, base: &Base, at: Point) -> Vec<Point> {
    let (half, radius) = match control.column {
        Column::Rectangle { size, .. } => (size.map(|s| s / 2.0), control.distance),
        Column::Circle { diameter, .. } => ([0.0; 2], diameter / 2.0 + control.distance),
    };
    let round = matches!(control.column, Column::Circle { .. })
        || matches!(control.corners, Corners::Rounded);
    let mut points: Vec<Point> = Vec::new();
    for (quarter, [sx, sy]) in [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]]
        .into_iter()
        .enumerate()
    {
        let corner = [sx * half[0], sy * half[1]];
        let steps = if round { ARC } else { 0 };
        for step in 0..=steps {
            let arm = if round {
                let share = f64::from(step) / f64::from(ARC);
                let (sin, cos) = math::sin_cos((quarter as f64 + share) * FRAC_PI_2);
                [radius * cos, radius * sin]
            } else {
                [sx * radius, sy * radius]
            };
            // The shape is convex and holds the node, so this stays inside both.
            let point = [0, 1].map(|k| {
                let [low, high] = limits(base, k, at);
                (corner[k] + arm[k]).clamp(low, high)
            });
            let near = |p: &Point| math::hypot(p[0] - point[0], p[1] - point[1]) < 1e-9;
            if !points.last().is_some_and(near) && !points.first().is_some_and(near) {
                points.push(point);
            }
        }
    }
    points
}

pub(crate) fn validate(e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
    unique("footing", options.footings.iter().map(|f| &f.0.footing))?;
    for Object(footing) in &options.footings {
        let place = format!("concrete_design.footings {}", footing.footing);
        footing.check(e, options, known).map_err(within(place))?;
    }
    Ok(())
}
