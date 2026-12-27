//! `load_envelopes`: which cases and combinations each envelope of the results takes.
//!
//! [`crate::run`] reads the finished results, so it serves any analysis that gives them.
use crate::concrete_members::{loads, named};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_contracts::MemberLoad;
use engine_core::{EResult, EngineError, MemberId};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Envelope {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Cases and combinations, in the order that settles a tie.
    pub of: Vec<String>,
    /// Places of the curve of each member, evenly spaced from end to end. Each force or moment
    /// at a point of it adds two, before and after its [`jumps`].
    #[serde(default, deserialize_with = "optional")]
    pub stations: Option<usize>,
}

/// Most places of a curve.
const MAX_STATIONS: usize = 1001;

/// Even places from end to end, x/L; none for fewer than two.
pub(crate) fn even(count: usize) -> Vec<f64> {
    let last = count.saturating_sub(1);
    let place = |k| k as f64 / last as f64;
    (0..=last).filter(|_| last > 0).map(place).collect()
}

/// Checks a number of places called `field`.
pub(crate) fn check_places(field: &str, count: Option<usize>) -> EResult<()> {
    if count.is_some_and(|n| !(2..=MAX_STATIONS).contains(&n)) {
        let text = format!("`{field}` goes from 2 to {MAX_STATIONS}.");
        return Err(EngineError::new("ENG-E-0010", text));
    }
    Ok(())
}

impl Envelope {
    /// x/L of the curve of a member with these [`jumps`], if the input chose them.
    pub fn places(&self, jumps: &[f64]) -> Option<Vec<f64>> {
        self.stations.map(|n| merged(even(n), jumps))
    }
}

/// All of them in order, each once.
pub(crate) fn merged(mut places: Vec<f64>, more: &[f64]) -> Vec<f64> {
    places.extend(more);
    places.sort_by(f64::total_cmp);
    places.dedup();
    places
}

/// Both sides, x/L, of every load at a point of a member in any case. As in the results of a
/// case, the place of the load has the forces before it, and the next `f64`, those after it.
pub(crate) fn jumps(e: &Execution) -> BTreeMap<MemberId, Vec<f64>> {
    let mut found: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (id, load) in e.loads.iter().flatten() {
        if let MemberLoad::Point { position, .. } = *load.on_axis().0 {
            let sides = [position, f64::from_bits(position.to_bits() + 1)];
            found.entry(*id).or_default().extend(sides);
        }
    }
    found
}

/// Even places of all the envelopes together, in order; none if no one chooses them.
pub(crate) fn places(e: &Execution) -> Option<Vec<f64>> {
    let each = e.load_envelopes.iter().filter_map(|o| o.0.places(&[]));
    let all = merged(each.flatten().collect(), &[]);
    (!all.is_empty()).then_some(all)
}

/// Rows of the results per row of a case: twice six peaks, each with its own row of forces.
const ROWS: usize = 12;
/// Stations of a member in the row of a case.
pub(crate) const STATIONS: usize = 8;

/// Rows that the envelopes add to the results, with those of one case.
pub(crate) fn rows(e: &Execution, case: usize) -> usize {
    let rows = e.load_envelopes.len().saturating_mul(ROWS);
    let places = e.load_envelopes.iter().filter_map(|o| o.0.stations);
    // Each record of a case counts for some stations of a member.
    let curves = places.fold(0, usize::saturating_add).saturating_mul(ROWS);
    let curves = (curves / STATIONS).saturating_mul(e.model.members.len());
    let chosen = e.load_envelopes.iter().filter(|o| o.0.stations.is_some());
    let sides = jumps(e)
        .values()
        .fold(0, |sum, own| own.len().saturating_add(sum));
    let sides = sides.saturating_mul(ROWS) / STATIONS;
    let curves = curves.saturating_add(sides.saturating_mul(chosen.count()));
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
        check_places("stations", envelope.stations).map_err(&place)?;
        unique("case or combination", envelope.of.iter()).map_err(&place)?;
        named(known.as_deref(), &envelope.of)
            .map_err(|text| place(EngineError::new("ENG-E-0003", text)))?;
    }
    Ok(())
}
