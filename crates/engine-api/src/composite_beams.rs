//! `compositeBeams`: beams of two parts whose connectors slip.
//!
//! Here are the input and its checks, turned into what `engine-design` takes. [`crate::run`]
//! calculates. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_design::composite::{BeamLoad, BeamPart, BeamSupport, CompositeBeam, Connectors};
use serde::Deserialize;

/// Most stations of a beam.
const MAX_STATIONS: usize = 1001;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub beams: Vec<Object<Beam>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Beam {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub length: f64,
    pub upper: Object<Part>,
    pub lower: Object<Part>,
    #[serde(default)]
    connectors: Vec<Object<Stretch>>,
    supports: Vec<Object<Support>>,
    pub loads: Vec<Object<Load>>,
    #[serde(default = "twenty_one")]
    pub stations: usize,
    #[serde(default = "two_hundred")]
    elements: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Part {
    pub modulus: f64,
    pub area: f64,
    pub inertia: f64,
    pub centroid: f64,
    /// Levels where its stresses are given.
    #[serde(default, deserialize_with = "optional")]
    pub faces: Option<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stretch {
    /// The whole beam without it.
    #[serde(default, deserialize_with = "optional")]
    range: Option<[f64; 2]>,
    stiffness: f64,
    #[serde(default, deserialize_with = "optional")]
    strength: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Support {
    at: f64,
    #[serde(default)]
    clamped: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Load {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default)]
    uniform: Vec<Object<Uniform>>,
    #[serde(default)]
    points: Vec<Object<Point>>,
    #[serde(default)]
    strain: f64,
    /// Before the upper part and the connectors work.
    #[serde(default)]
    pub lower_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Uniform {
    #[serde(default, deserialize_with = "optional")]
    range: Option<[f64; 2]>,
    force: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    at: f64,
    force: f64,
}

fn twenty_one() -> usize {
    21
}

fn two_hundred() -> usize {
    200
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

impl Part {
    fn build(&self) -> BeamPart {
        BeamPart {
            axial: self.modulus * self.area,
            bending: self.modulus * self.inertia,
            centroid: self.centroid,
        }
    }

    /// Stresses at its two faces for an axial force and a moment about its centroid.
    pub fn stresses(&self, axial: f64, moment: f64) -> Option<[f64; 2]> {
        let at = |level: f64| axial / self.area - moment * (level - self.centroid) / self.inertia;
        self.faces.map(|faces| faces.map(at))
    }

    fn check(&self) -> EResult<()> {
        let positive = [self.modulus, self.area, self.inertia];
        if positive.iter().any(|v| *v <= 0.0) {
            return Err(invalid(
                "`modulus`, `area`, and `inertia` must be strictly positive.",
            ));
        }
        Ok(())
    }
}

impl Load {
    pub fn build(&self, length: f64) -> BeamLoad {
        let whole = [0.0, length];
        BeamLoad {
            uniform: self
                .uniform
                .iter()
                .map(|Object(u)| {
                    let [from, to] = u.range.unwrap_or(whole);
                    (from, to, u.force)
                })
                .collect(),
            points: self
                .points
                .iter()
                .map(|Object(p)| (p.at, p.force))
                .collect(),
            strain: self.strain,
        }
    }
}

impl Beam {
    pub fn build(&self) -> EResult<CompositeBeam> {
        self.upper.0.check().map_err(within("`upper`".into()))?;
        self.lower.0.check().map_err(within("`lower`".into()))?;
        let connectors = self.connectors.iter().map(|Object(c)| Connectors {
            range: c.range.unwrap_or([0.0, self.length]),
            stiffness: c.stiffness,
            strength: c.strength,
        });
        let supports = self.supports.iter().map(|Object(s)| BeamSupport {
            at: s.at,
            clamped: s.clamped,
        });
        CompositeBeam::new(
            self.length,
            [self.upper.0.build(), self.lower.0.build()],
            connectors.collect(),
            supports.collect(),
            self.elements,
        )
    }

    pub fn places(&self) -> Vec<f64> {
        let last = (self.stations - 1) as f64;
        (0..self.stations)
            .map(|i| self.length * i as f64 / last)
            .collect()
    }

    fn check(&self) -> EResult<()> {
        if !(2..=MAX_STATIONS).contains(&self.stations) {
            return Err(invalid(format!(
                "`stations` goes from 2 to {MAX_STATIONS}."
            )));
        }
        self.build()?;
        if self.loads.is_empty() {
            return Err(invalid("it needs at least one of `loads`."));
        }
        unique("load", self.loads.iter().map(|l| &l.0.id))?;
        for Object(load) in &self.loads {
            let inside = |v: &f64| (0.0..=self.length).contains(v);
            let ranges = load.uniform.iter().filter_map(|u| u.0.range);
            let points = load.points.iter().map(|p| p.0.at);
            let mut places = ranges.clone().flatten().chain(points);
            if !places.all(|p| inside(&p)) || ranges.clone().any(|[a, b]| a >= b) {
                return Err(invalid(format!(
                    "load {}: its places go from 0 to the length, and each range from a place to a later one.",
                    load.id
                )));
            }
        }
        Ok(())
    }
}

impl Options {
    /// Stations of the results, for the limit on their memory. The engine adds those where
    /// something changes.
    pub fn rows(&self) -> usize {
        let rows = |Object(b): &Object<Beam>| {
            let points: usize = b.loads.iter().map(|l| l.0.points.len()).sum();
            let changes = b.supports.len().saturating_add(2 * b.connectors.len());
            let each = b.stations.saturating_add(changes);
            b.loads.len().saturating_mul(each).saturating_add(points)
        };
        self.beams.iter().map(rows).fold(0, usize::saturating_add)
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::CompositeBeams {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "compositeBeams requires an empty structural model, cases, and combinations.",
        ));
    }
    if options.beams.is_empty() {
        return Err(invalid("compositeBeams needs at least one of `beams`."));
    }
    unique("beam", options.beams.iter().map(|b| &b.0.id))?;
    for Object(beam) in &options.beams {
        beam.check().map_err(within(format!("Beam {}", beam.id)))?;
    }
    Ok(())
}
