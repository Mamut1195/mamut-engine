//! `recordSpectrum`: response spectra of records of accelerations.
//!
//! Here are the input and its checks; [`crate::run`] solves it with
//! [`engine_analysis::dynamics::response_spectrum`]. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::nonempty;
use crate::input::{Execution, Object};
use crate::retaining_walls::{check_positive, invalid};
use engine_core::EResult;
use serde::Deserialize;

/// Steps of all the oscillators together: some seconds of work.
const MOST_STEPS: f64 = 5e8;
/// Parts of a period in the search of peaks, as in the analysis.
const POINTS_PER_PERIOD: f64 = 40.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub records: Vec<Object<Record>>,
    /// Ratios to the critical one.
    pub damping: Vec<f64>,
    /// s; zero is a rigid body.
    pub periods: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub time_step: f64,
    /// From t = 0.
    accelerations: Vec<f64>,
    /// The record as it is.
    #[serde(default = "whole")]
    factor: f64,
}

fn whole() -> f64 {
    1.0
}

impl Record {
    pub fn scaled(&self) -> Vec<f64> {
        self.accelerations.iter().map(|a| a * self.factor).collect()
    }
}

impl Options {
    /// Rows of the results.
    pub fn rows(&self) -> usize {
        let spectra = self.records.len().saturating_mul(self.damping.len());
        spectra.saturating_mul(self.periods.len())
    }

    fn check(&self) -> EResult<()> {
        unique("record", self.records.iter().map(|r| &r.0.id))?;
        if self.records.is_empty() || self.damping.is_empty() || self.periods.is_empty() {
            return Err(invalid(
                "it needs `records`, `damping`, and `periods`, each with one or more.",
            ));
        }
        if !self.damping.iter().all(|z| (0.0..1.0).contains(z)) {
            return Err(invalid("`damping` goes from 0 to less than 1."));
        }
        if !self.periods.iter().all(|t| t.is_finite() && *t >= 0.0) {
            return Err(invalid("`periods` cannot be negative."));
        }
        let mut steps = 0.0;
        for Object(record) in &self.records {
            check_positive(&[("time_step", record.time_step)])
                .map_err(within(format!("record {}", record.id)))?;
            if record.accelerations.len() < 2 {
                return Err(invalid(format!(
                    "record {} needs two `accelerations` or more.",
                    record.id
                )));
            }
            let points = record.accelerations.len() as f64;
            for period in self.periods.iter().filter(|t| **t > 0.0) {
                steps += points * (POINTS_PER_PERIOD * record.time_step / period).ceil();
            }
        }
        if steps * self.damping.len() as f64 > MOST_STEPS {
            return Err(invalid(
                "too much work: take fewer periods, or none much shorter than `time_step`.",
            ));
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::RecordSpectrum {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    e.without_structure("recordSpectrum")?;
    options.check().map_err(within("recordSpectrum".into()))
}
