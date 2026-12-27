//! `load_envelopes`: which cases and combinations each envelope of the results takes.
//!
//! [`crate::run`] reads the finished results, so it serves any analysis that gives them.
use crate::concrete_members::{loads, named};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Envelope {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Cases and combinations, in the order that settles a tie.
    pub of: Vec<String>,
    /// Places of the curve of each member, evenly spaced from end to end.
    #[serde(default, deserialize_with = "optional")]
    pub stations: Option<usize>,
}

/// Most places of a curve.
const MAX_STATIONS: usize = 1001;

impl Envelope {
    /// x/L of the curve of each member, if the input chose them.
    pub fn places(&self) -> Option<Vec<f64>> {
        let last = self.stations?.checked_sub(1)?;
        Some((0..=last).map(|k| k as f64 / last as f64).collect())
    }
}

/// Places of all the envelopes together, in order; none if no one chooses them.
pub(crate) fn places(e: &Execution) -> Option<Vec<f64>> {
    let each = e.load_envelopes.iter().filter_map(|o| o.0.places());
    let mut all: Vec<_> = each.flatten().collect();
    all.sort_by(f64::total_cmp);
    all.dedup();
    (!all.is_empty()).then_some(all)
}

/// Rows of the results per row of a case: twice six peaks, each with its own row of forces.
const ROWS: usize = 12;
/// Stations of a member in the row of a case.
const STATIONS: usize = 8;

/// Rows that the envelopes add to the results, with those of one case.
pub(crate) fn rows(e: &Execution, case: usize) -> usize {
    let rows = e.load_envelopes.len().saturating_mul(ROWS);
    let places = e.load_envelopes.iter().filter_map(|o| o.0.stations);
    // Each record of a case counts for some stations of a member.
    let curves = places.fold(0, usize::saturating_add).saturating_mul(ROWS);
    let curves = (curves / STATIONS).saturating_mul(e.model.members.len());
    rows.saturating_mul(case).saturating_add(curves)
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    if e.load_envelopes.is_empty() {
        return Ok(());
    }
    if !e.allow_experimental {
        return Err(EngineError::new(
            "ENG-E-0013",
            "`load_envelopes` is experimental: it needs options.allow_experimental = true.",
        ));
    }
    let known = loads(e)?;
    unique("envelope", e.load_envelopes.iter().map(|o| &o.0.id))?;
    for Object(envelope) in &e.load_envelopes {
        let place = within(format!("load_envelopes {}", envelope.id));
        if envelope.of.is_empty() {
            let text = "`of` needs at least one case or combination.";
            return Err(place(EngineError::new("ENG-E-0010", text)));
        }
        if envelope
            .stations
            .is_some_and(|n| !(2..=MAX_STATIONS).contains(&n))
        {
            let text = format!("`stations` goes from 2 to {MAX_STATIONS}.");
            return Err(place(EngineError::new("ENG-E-0010", text)));
        }
        unique("case or combination", envelope.of.iter()).map_err(&place)?;
        named(known.as_deref(), &envelope.of)
            .map_err(|text| place(EngineError::new("ENG-E-0003", text)))?;
    }
    Ok(())
}
