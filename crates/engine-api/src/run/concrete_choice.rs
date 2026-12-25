//! Chooses the bars and stirrups of a section among its options.
//!
//! Takes the stirrups with least steel that resist, and with them the bars with least steel
//! that resist. The stirrups go first because they set the angle of the struts, and with it
//! the tension that shear adds to the bars. Every candidate is checked as any other section.
use super::*;
use crate::concrete_sections::{Built, Choice, Input, Options, ServiceInput};
use crate::input::Object;
use engine_design::section::{Section, ServiceState};

/// A section ready to compare and, if it had options, those that it took.
pub(super) struct Chosen {
    pub parts: Built,
    pub choice: Choice,
    pub record: Option<Value>,
}

/// Whether a candidate resists what it should.
type Verdict = Result<bool, EngineError>;

/// If no option resists, takes the one with most steel and the record says it.
pub(super) fn choose(
    options: &Options,
    input: &Input,
    cancel: &CancelToken,
    mut stirrups: impl FnMut(&Built) -> Verdict,
    mut bars: impl FnMut(&Built) -> Verdict,
) -> Result<Chosen, Failure> {
    let mut choice = Choice::default();
    if !input.has_options() {
        let parts = options.build(input, &choice)?;
        return Ok(Chosen {
            parts,
            choice,
            record: None,
        });
    }
    choice.bars = vec![0; input.bar_options().len()];
    let hoops = stirrup_orders(input)?;
    let mut enough = false;
    for option in hoops {
        cancel.check()?;
        choice.stirrups = option;
        enough = stirrups(&options.build(input, &choice)?)?;
        if enough {
            break;
        }
    }
    let candidates = bar_orders(input)?;
    let mut last = None;
    for (area, taken) in candidates {
        cancel.check()?;
        choice.bars = taken;
        let parts = options.build(input, &choice)?;
        let resists = bars(&parts)?;
        last = Some((parts, area, resists));
        if resists {
            break;
        }
    }
    let Some((parts, area, resists)) = last else {
        return Err(EngineError::new("ENG-E-0012", "A section has no option to check.").into());
    };
    let record = Some(describe(input, &choice, area, enough && resists)?);
    Ok(Chosen {
        parts,
        choice,
        record,
    })
}

/// Options of the stirrups, from the least steel.
pub(super) fn stirrup_orders(input: &Input) -> Result<Vec<usize>, EngineError> {
    let mut hoops = Vec::with_capacity(input.stirrup_options());
    for option in 0..input.stirrup_options() {
        hoops.push((input.stirrup_area(option)?, option));
    }
    hoops.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(hoops.into_iter().map(|(_, option)| option).collect())
}

/// Every way of taking one option for each group of bars, with its area, from the least steel.
pub(super) fn bar_orders(input: &Input) -> Result<Vec<(f64, Vec<usize>)>, EngineError> {
    let mut candidates = vec![(0.0, vec![])];
    for (group, &count) in input.bar_options().iter().enumerate() {
        let area = |option| input.bar_area(group, option);
        let area = (0..count).map(area).collect::<Result<Vec<_>, _>>()?;
        let grow = |(sum, taken): &(f64, Vec<usize>)| {
            let (sum, taken) = (*sum, taken.clone());
            area.iter().enumerate().map(move |(option, a)| {
                let mut taken = taken.clone();
                taken.push(option);
                (sum + a, taken)
            })
        };
        candidates = candidates.iter().flat_map(grow).collect();
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(candidates)
}

/// Record of the options that a section took.
pub(super) fn describe(
    input: &Input,
    choice: &Choice,
    area: f64,
    enough: bool,
) -> Result<Value, EngineError> {
    let mut record = input.describe(choice)?;
    record["bar_area"] = json!(area);
    record["enough"] = json!(enough);
    Ok(record)
}

/// Whether every item passes, starting with the one that failed last: it is often the one
/// that rules out the next candidate too.
pub(super) fn every<T>(items: &[T], first: &mut usize, pass: impl Fn(&T) -> Verdict) -> Verdict {
    if items.get(*first).is_some_and(|_| *first > 0) && !pass(&items[*first])? {
        return Ok(false);
    }
    for (i, item) in items.iter().enumerate() {
        if !pass(item)? {
            *first = i;
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether a value stays within its limit. A section that finds no equilibrium does not.
pub(super) fn within_limit(value: Result<f64, EngineError>, limit: f64) -> Verdict {
    match value {
        Ok(value) => Ok(value <= limit),
        Err(error) if error.code == "ENG-E-0007" => Ok(false),
        Err(error) => Err(error),
    }
}

/// Widest crack of a service state, at the bars or the face, if the section asks for it.
pub(super) fn widest_crack(
    asked: &ServiceInput,
    section: &Section,
    state: &ServiceState,
) -> Result<Option<f64>, EngineError> {
    let width = match (&asked.cracks, asked.bond()) {
        (Some(Object(c)), _) => Some(state.crack_width(c.spacing, c.stiffening)?),
        (None, Some(bond)) => section.cracks(state, &bond)?.map(|c| c.width),
        (None, None) => None,
    };
    Ok(width.map(|w| w.bar.max(w.face)))
}

/// Whether the cracks under some forces stay within `widest_crack`.
pub(super) fn cracks_fit(asked: Option<&ServiceInput>, parts: &Built, force: [f64; 3]) -> Verdict {
    let (Some(asked), Some(section)) = (asked, &parts.service) else {
        return Ok(true);
    };
    let Some(limit) = asked.widest_crack else {
        return Ok(true);
    };
    let state = section.service_state(force);
    let width = state.and_then(|state| widest_crack(asked, section, &state));
    within_limit(width.map(|w| w.unwrap_or(0.0)), limit)
}
