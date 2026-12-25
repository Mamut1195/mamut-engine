//! `siteResponse`: columns of soil shaken by several records.
//!
//! Here are the input and its checks; [`crate::run`] solves it. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::retaining_walls::{check_positive, invalid, missing};
use engine_core::EResult;
use engine_geo::site_response::{self, ColumnLayer, CurvePoint, Input, Iteration, Rock};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    #[serde(default)]
    curves: Vec<Object<Curve>>,
    pub columns: Vec<Object<Column>>,
    pub records: Vec<Object<Record>>,
    #[serde(default, deserialize_with = "optional")]
    tolerance: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    max_iterations: Option<usize>,
    /// Hz.
    #[serde(default)]
    pub frequencies: Vec<f64>,
    /// Writes the accelerations of the surface.
    #[serde(default)]
    pub histories: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Curve {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    /// Strain, modulus ratio, and damping.
    points: Vec<[f64; 3]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Column {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub layers: Vec<Object<Layer>>,
    rock: Object<Base>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layer {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    thickness: f64,
    density: f64,
    velocity: f64,
    #[serde(default, deserialize_with = "optional")]
    curve: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    damping: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Base {
    kind: String,
    #[serde(default, deserialize_with = "optional")]
    density: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    velocity: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    damping: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    step: f64,
    accelerations: Vec<f64>,
    place: String,
    strain_ratio: f64,
    /// The record as it is.
    #[serde(default = "whole")]
    factor: f64,
}

fn whole() -> f64 {
    1.0
}

/// A record ready to run.
pub(crate) struct Motion {
    pub record: site_response::Record,
    pub input: Input,
    pub iteration: Iteration,
}

impl Base {
    fn build(&self) -> EResult<Rock> {
        match self.kind.as_str() {
            "elastic" => {
                let need = |value: Option<f64>, name: &str| {
                    value.ok_or_else(|| missing(format!("an elastic `rock` needs `{name}`.")))
                };
                Ok(Rock::Elastic {
                    density: need(self.density, "density")?,
                    velocity: need(self.velocity, "velocity")?,
                    damping: self.damping.unwrap_or(0.0),
                })
            }
            "rigid" => {
                if [self.density, self.velocity, self.damping] != [None; 3] {
                    return Err(invalid(
                        "a rigid `rock` takes no `density`, `velocity`, or `damping`.",
                    ));
                }
                Ok(Rock::Rigid)
            }
            other => Err(invalid(format!(
                "`rock.kind` {other} is not elastic or rigid."
            ))),
        }
    }
}

impl Column {
    pub fn build(&self, options: &Options) -> EResult<site_response::Column> {
        let build = |Object(layer): &Object<Layer>| {
            let curve = match (&layer.curve, layer.damping) {
                (Some(id), None) => options.curve(id),
                (None, Some(damping)) => site_response::Curve::linear(damping),
                _ => Err(invalid("it needs `curve` or `damping`, and not both.")),
            };
            Ok(ColumnLayer {
                thickness: layer.thickness,
                density: layer.density,
                velocity: layer.velocity,
                curve: curve.map_err(within(format!("layer {}", layer.id)))?,
            })
        };
        let column = site_response::Column {
            layers: self.layers.iter().map(build).collect::<EResult<_>>()?,
            rock: self.rock.0.build()?,
        };
        column.check()?;
        Ok(column)
    }
}

impl Record {
    pub fn build(&self, options: &Options) -> EResult<Motion> {
        let input = match self.place.as_str() {
            "outcrop" => Input::Outcrop,
            "within" => Input::Within,
            other => {
                return Err(invalid(format!(
                    "`place` {other} is not outcrop or within."
                )))
            }
        };
        let usual = Iteration::default();
        Ok(Motion {
            record: site_response::Record {
                acceleration: self.accelerations.iter().map(|a| self.factor * a).collect(),
                step: self.step,
            },
            input,
            iteration: Iteration {
                strain_ratio: self.strain_ratio,
                tolerance: options.tolerance.unwrap_or(usual.tolerance),
                limit: options.max_iterations.unwrap_or(usual.limit),
            },
        })
    }

    fn check(&self, options: &Options) -> EResult<()> {
        check_positive(&[("step", self.step), ("strain_ratio", self.strain_ratio)])?;
        if self.strain_ratio > 1.0 {
            return Err(invalid("`strain_ratio` must not be above 1."));
        }
        if self.accelerations.len() < 2 {
            return Err(invalid("`accelerations` needs two values or more."));
        }
        self.build(options).map(|_| ())
    }
}

impl Options {
    fn curve(&self, id: &str) -> EResult<site_response::Curve> {
        let found = self.curves.iter().find(|c| c.0.id == id);
        let Object(curve) = found.ok_or_else(|| missing(format!("curve {id} is missing.")))?;
        let point = |p: &[f64; 3]| CurvePoint {
            strain: p[0],
            modulus: p[1],
            damping: p[2],
        };
        site_response::Curve::new(curve.points.iter().map(point).collect())
            .map_err(within(format!("curve {id}")))
    }

    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let layers = self.columns.iter().map(|c| c.0.layers.len());
        let layers = layers.fold(0, usize::saturating_add);
        let rows = layers.saturating_mul(self.records.len());
        if !self.histories {
            return rows;
        }
        // A history takes much less than a row for each acceleration.
        let points = self.records.iter().map(|r| r.0.accelerations.len() / 16);
        let points = points.fold(0, usize::saturating_add);
        rows.saturating_add(points.saturating_mul(self.columns.len()))
    }

    fn check(&self) -> EResult<()> {
        if self.columns.is_empty() || self.records.is_empty() {
            return Err(invalid("`columns` and `records` cannot be empty."));
        }
        unique("curve", self.curves.iter().map(|c| &c.0.id))?;
        unique("column", self.columns.iter().map(|c| &c.0.id))?;
        unique("record", self.records.iter().map(|r| &r.0.id))?;
        check_positive(&[("tolerance", self.tolerance.unwrap_or(1.0))])?;
        if !(1..=1000).contains(&self.max_iterations.unwrap_or(1)) {
            return Err(invalid("`max_iterations` must be from 1 to 1000."));
        }
        for frequency in &self.frequencies {
            check_positive(&[("frequencies", *frequency)])?;
        }
        for Object(column) in &self.columns {
            let place = within(format!("column {}", column.id));
            unique("layer", column.layers.iter().map(|l| &l.0.id)).map_err(&place)?;
            column.build(self).map_err(place)?;
        }
        for Object(record) in &self.records {
            record
                .check(self)
                .map_err(within(format!("record {}", record.id)))?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::SiteResponse {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    e.without_structure("siteResponse")?;
    options.check().map_err(within("siteResponse".into()))
}
