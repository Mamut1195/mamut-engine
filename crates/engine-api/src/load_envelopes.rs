//! `load_envelopes`: which cases and combinations each envelope of the results takes.
//!
//! [`crate::run`] reads the finished results, so it serves any analysis that gives them.
use crate::concrete_members::{loads, named};
use crate::concrete_sections::{unique, within};
use crate::extensions::nonempty;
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
}

/// Rows of the results per row of a case: twice six peaks, each with its own row of forces.
const ROWS: usize = 12;

/// Rows that the envelopes add to the results, with those of one case.
pub(crate) fn rows(e: &Execution, case: usize) -> usize {
    let rows = e.load_envelopes.len().saturating_mul(ROWS);
    rows.saturating_mul(case)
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
        unique("case or combination", envelope.of.iter()).map_err(&place)?;
        named(known.as_deref(), &envelope.of)
            .map_err(|text| place(EngineError::new("ENG-E-0003", text)))?;
    }
    Ok(())
}
