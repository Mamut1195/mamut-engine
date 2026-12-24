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

    /// Half the sides of the column where it bends the footing: for a round one, those of the
    /// square inside it.
    pub fn faces(&self) -> EResult<[f64; 2]> {
        Ok(match shape(self.size, self.diameter)? {
            Column::Rectangle { size, .. } => size.map(|s| s / 2.0),
            Column::Circle { diameter, .. } => [diameter * FRAC_1_SQRT_2 / 2.0; 2],
        })
    }

    /// Width whose bars take the whole moment of each direction, inside the footing.
    pub fn widths(&self, base: &Base) -> [f64; 2] {
        let Some(bands) = self.bands else {
            return [base.size[1], base.size[0]];
        };
        [0, 1].map(|i| {
            let [low, high] = limits(base, 1 - i);
            high.min(bands[i] / 2.0) - low.max(-bands[i] / 2.0)
        })
    }

    /// The perimeters that lie on the footing, with the part of its plan inside each. One that
    /// goes beyond every side does not punch.
    pub fn perimeters(&self, base: &Base) -> EResult<Vec<(Checked, Plan)>> {
        let Some(Object(punching)) = &self.punching else {
            return Ok(vec![]);
        };
        let plan = base.plan()?;
        let shape = shape(self.size, self.diameter)?;
        let reach = punching.distances().map(|distance| {
            let half = match shape {
                Column::Rectangle { size, .. } => size.map(|s| s / 2.0 + distance),
                Column::Circle { diameter, .. } => [diameter / 2.0 + distance; 2],
            };
            [0, 1].iter().any(|&k| {
                let [low, high] = limits(base, k);
                low < -half[k] || half[k] < high
            })
        });
        let reach: Vec<bool> = reach.collect();
        let found = punching.in_footing(shape, plan.vertices().to_vec(), &reach)?;
        let inside = |checked: Checked| {
            let points = inside(&checked.control, base);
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
        let half = self.faces()?;
        for (k, half) in half.into_iter().enumerate() {
            let [low, high] = limits(base, k);
            let positive = half.is_finite() && half > 0.0;
            if !positive || low > -half || half > high {
                return Err(invalid("the column must be over the footing."));
            }
        }
        let distances = self.shear_distances.iter();
        if distances.into_iter().any(|d| !d.is_finite() || *d < 0.0) {
            return Err(invalid("`shear_distances` cannot be negative."));
        }
        // The bars of each direction go across the other side of the column.
        for (band, half) in self.bands.into_iter().flatten().zip([half[1], half[0]]) {
            if !band.is_finite() || band < 2.0 * half {
                return Err(invalid("`bands` must be at least as wide as the column."));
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
        self.perimeters(base).map(|_| ())
    }
}

/// Ends of a footing along one of its sides, from the node.
pub(crate) fn limits(base: &Base, side: usize) -> [f64; 2] {
    let (center, half) = (base.offset[side], base.size[side] / 2.0);
    [center - half, center + half]
}

/// The part of the footing inside a perimeter that closes around the column. Arcs become lines
/// inside them, so it is never larger.
fn inside(control: &Control, base: &Base) -> Vec<Point> {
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
                let [low, high] = limits(base, k);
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
