//! Data of `randomVibration`: stationary forces known by their spectral density, and gusts of
//! wind.
use super::{
    check_case, check_ids, check_nodes, invalid, missing, modal_damping, mode_count, source,
    RayleighInput,
};
use crate::analysis_input::{mass_source, CaseFactor, MassSource};
use crate::extensions::optional;
use crate::input::{Execution, Object};
use engine_analysis::dynamics::excitation::Excitation;
use engine_analysis::dynamics::random::{FrequencyTable, SpectralMatrix};
use engine_analysis::dynamics::wind::GustPoint;
use engine_contracts::CaseRef;
use engine_core::EResult;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub mode_count: usize,
    pub mass_kind: String,
    #[serde(default, deserialize_with = "optional")]
    pub damping: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub mode_damping: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "optional")]
    pub rayleigh: Option<Object<RayleighInput>>,
    /// Time of the expected extremes, s.
    pub duration: f64,
    #[serde(default)]
    sources: Vec<Object<Source>>,
    #[serde(default)]
    correlations: Vec<Object<Correlation>>,
    #[serde(default, deserialize_with = "optional")]
    pub gusts: Option<Object<Gusts>>,
    #[serde(default, deserialize_with = "optional")]
    acceleration_weight: Option<Vec<[f64; 2]>>,
    #[serde(default)]
    pub history_nodes: Vec<u32>,
    #[serde(default)]
    pub static_loads: Vec<Object<CaseFactor>>,
    #[serde(default, deserialize_with = "mass_source")]
    pub mass_source: Option<Object<MassSource>>,
}

/// A case, or an acceleration of the ground, times a random factor.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: String,
    #[serde(default, deserialize_with = "optional")]
    case: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    direction: Option<[f64; 3]>,
    density: Vec<[f64; 2]>,
}

/// Co-spectrum of two sources.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Correlation {
    sources: [String; 2],
    /// Points `[f, value]`, which can be negative.
    density: Vec<[f64; 2]>,
}

/// Gusts on parts of the structure, each one with the case of its mean wind.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Gusts {
    pub points: Vec<Object<Gust>>,
    /// Coefficients of the exponential coherence along the global axes.
    pub decay: [f64; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Gust {
    pub case: String,
    position: [f64; 3],
    mean_speed: f64,
    turbulence: Vec<[f64; 2]>,
}

fn table(place: &str, points: &[[f64; 2]]) -> EResult<FrequencyTable> {
    FrequencyTable::new(points.to_vec()).map_err(|mut error| {
        error.message = format!("{place}: {}", error.message);
        error
    })
}

/// Straight segments, zero outside them, with any sign.
fn value_at(points: &[[f64; 2]], f: f64) -> f64 {
    let next = points.partition_point(|p| p[0] <= f);
    match (next.checked_sub(1).map(|i| points[i]), points.get(next)) {
        (Some([f0, v0]), Some([f1, v1])) => v0 + (v1 - v0) * ((f - f0) / (f1 - f0)),
        (Some([f0, v0]), None) if f0 == f => v0,
        _ => 0.0,
    }
}

impl Options {
    pub fn weight(&self) -> EResult<Option<FrequencyTable>> {
        let weight = self.acceleration_weight.as_ref();
        weight.map(|w| table("acceleration_weight", w)).transpose()
    }

    /// The sources given by their density.
    pub fn density(&self, e: &Execution) -> EResult<(Vec<Excitation>, SpectralMatrix)> {
        let count = self.sources.len();
        let mut sources = Vec::with_capacity(count);
        let mut frequencies = vec![];
        for Object(s) in &self.sources {
            let place = format!("source {}", s.id);
            let found = source(e, &place, s.case.as_ref(), s.direction)?;
            table(&place, &s.density)?;
            if sources.contains(&found) {
                return Err(invalid(format!(
                    "{place}: another source has the same case or direction; give one density with their sum."
                )));
            }
            sources.push(found);
            frequencies.extend(s.density.iter().map(|p| p[0]));
        }
        let mut pairs = vec![];
        for Object(c) in &self.correlations {
            let [a, b] = &c.sources;
            let position = |id: &String| {
                let found = self.sources.iter().position(|s| s.0.id == *id);
                found.ok_or_else(|| missing(format!("correlations: source {id} does not exist.")))
            };
            let pair = [position(a)?, position(b)?];
            let known = pairs
                .iter()
                .any(|(p, _): &([usize; 2], _)| *p == pair || *p == [pair[1], pair[0]]);
            let ordered = c.density.windows(2).all(|p| p[0][0] < p[1][0]);
            if pair[0] == pair[1] || known || c.density.len() < 2 || !ordered {
                return Err(invalid(format!(
                    "correlation of {a} and {b}: it needs two different sources, once, and two points or more with ascending frequencies."
                )));
            }
            frequencies.extend(c.density.iter().map(|p| p[0]));
            pairs.push((pair, &c.density));
        }
        frequencies.sort_by(f64::total_cmp);
        frequencies.dedup();
        let matrix = |f: &f64| {
            let mut matrix = vec![0.0; count * count];
            for (i, Object(s)) in self.sources.iter().enumerate() {
                matrix[i * count + i] = value_at(&s.density, *f);
            }
            for ([a, b], points) in &pairs {
                let value = value_at(points, *f);
                matrix[a * count + b] = value;
                matrix[b * count + a] = value;
            }
            matrix
        };
        let values = frequencies.iter().map(matrix).collect();
        Ok((sources, SpectralMatrix::new(count, frequencies, values)?))
    }
}

impl Gusts {
    pub fn sources(&self) -> Vec<Excitation> {
        let points = self.points.iter();
        points
            .map(|p| Excitation::Case(CaseRef(p.0.case.clone())))
            .collect()
    }

    pub fn points(&self) -> EResult<Vec<GustPoint>> {
        let point = |Object(p): &Object<Gust>| {
            Ok(GustPoint {
                position: p.position,
                mean_speed: p.mean_speed,
                turbulence: table(&format!("gust of case {}", p.case), &p.turbulence)?,
            })
        };
        self.points.iter().map(point).collect()
    }
}

pub(super) fn validate(e: &Execution, o: &Options) -> EResult<()> {
    mode_count(Some(o.mode_count))?;
    modal_damping(o.damping, o.mode_damping.as_ref(), o.rayleigh.as_ref())?;
    if o.duration <= 0.0 {
        return Err(invalid(
            "randomVibration: `duration` is the time of the expected extremes, s, and must be positive.",
        ));
    }
    check_nodes(e, "history_nodes", &o.history_nodes)?;
    o.weight()?;
    match (&o.gusts, o.sources.is_empty()) {
        (None, false) => {
            check_ids("sources", o.sources.iter().map(|s| &s.0.id))?;
            o.density(e).map(|_| ())
        }
        (Some(Object(gusts)), true) if o.correlations.is_empty() => {
            for (i, Object(point)) in gusts.points.iter().enumerate() {
                let place = format!("gusts.points[{i}]");
                check_case(e, &place, &point.case)?;
                if gusts.points[..i].iter().any(|p| p.0.case == point.case) {
                    return Err(invalid(format!("{place}: case {} is repeated.", point.case)));
                }
                if point.mean_speed <= 0.0 {
                    return Err(invalid(format!("{place}: `mean_speed` must be positive.")));
                }
                if o.static_loads.iter().any(|t| t.0.case == point.case) {
                    return Err(invalid(format!(
                        "{place}: the results already have case {} once, as the mean wind; take it out of static_loads.",
                        point.case
                    )));
                }
            }
            if gusts.points.is_empty() || gusts.decay.iter().any(|c| *c < 0.0) {
                return Err(invalid(
                    "gusts: it needs `points`, and `decay` that is not negative.",
                ));
            }
            gusts.points().map(|_| ())
        }
        _ => Err(invalid(
            "randomVibration needs either `sources`, with `correlations` if they are related, or `gusts`.",
        )),
    }
}
