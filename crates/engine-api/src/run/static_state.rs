//! Cases that accompany an earthquake: `static_loads` in time and in the combinations of a
//! spectrum.
use super::advanced::{check_cancel, combined_loads, loaded_view};
use super::*;
use crate::analysis_input::CaseFactor;
use crate::input::Object;
use engine_analysis::static_state::{StaticLoads, StaticState};
use engine_core::MemberId;
use std::collections::BTreeMap;

/// The terms of `static_loads`, which must be cases of the model without repeating any.
pub(super) fn terms<'a>(
    execution: &input::Execution,
    static_loads: &'a [Object<CaseFactor>],
) -> Result<Vec<(&'a str, f64)>, Failure> {
    let cases = &execution.model.cases;
    let mut terms: Vec<(&str, f64)> = Vec::with_capacity(static_loads.len());
    for Object(term) in static_loads {
        let name = term.case.as_str();
        let (code, cause) = if !cases.iter().any(|c| c.name == name) {
            ("ENG-E-0003", "does not exist")
        } else if terms.iter().any(|(earlier, _)| *earlier == name) {
            ("ENG-E-0010", "is repeated")
        } else {
            terms.push((name, term.factor));
            continue;
        };
        let cause = format!("static_loads: case {name} {cause}.");
        return Err(EngineError::new(code, cause).into());
    }
    Ok(terms)
}

/// One state per group of terms, all of them read at the same sections. `stations` are more
/// sections of some members.
pub(super) fn solve(
    groups: &[Vec<(&str, f64)>],
    system: &mut LinearSystem<Backend>,
    (members, stations): (&[Member], &BTreeMap<MemberId, Vec<f64>>),
    (shells, cuts): (&[crate::shells::Built], &Cuts),
    execution: &input::Execution,
    cancel: &CancelToken,
) -> Result<Vec<StaticState>, Failure> {
    let mut found = Vec::with_capacity(groups.len());
    for terms in groups {
        cancel.check()?;
        found.push((
            combined_loads(members, execution, terms)?,
            crate::shells::scaled_loads(shells, &execution.model.cases, terms)?,
        ));
    }
    let loads: Vec<_> = groups
        .iter()
        .zip(&found)
        .map(|(terms, (loads, surfaces))| StaticLoads {
            terms: terms
                .iter()
                .map(|&(case, factor)| (CaseRef(case.into()), factor))
                .collect(),
            members: members
                .iter()
                .zip(loads)
                .map(|(m, loads)| {
                    let view = loaded_view(m, loads);
                    let own = stations.get(&m.id).map(Vec::as_slice);
                    MemberRecovery {
                        stations: own.or(view.stations),
                        ..view
                    }
                })
                .collect(),
            surfaces: crate::shells::views_with(shells, surfaces.iter().map(Vec::as_slice)),
        })
        .collect();
    let states = StaticState::solve_with_check(system, &loads, cuts, &mut || check_cancel(cancel));
    cancel.check()?;
    Ok(states?)
}
