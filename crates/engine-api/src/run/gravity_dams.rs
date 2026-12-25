//! Runs `gravityDams`: the state of each section in each combination, against its limits, and
//! which one governs.
use super::concrete_members::Worst;
use super::foundations::compare;
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::gravity_dams::{name, Combination, Dam, Options, Section};
use crate::input::Object;
use engine_geo::footing::Friction;
use engine_hydro::dam::{self, combine, tipping, Action, Cause, Cracking, Face, Total};

/// Checks in the order of the results.
const CHECKS: [&str; 5] = ["sliding", "overturning", "compression", "tension", "crack"];

pub(crate) fn budget(_: &input::Execution) -> usize {
    4
}

pub(crate) fn execute(
    e: &input::Execution,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    document: &mut Value,
    total: usize,
) -> Result<(), Failure> {
    let Some(Analysis::GravityDams {
        options: Object(Options { dams }),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent dam dispatch.").into());
    };
    let mut found = Vec::with_capacity(dams.len());
    for Object(dam) in dams {
        let place = within(format!("In dam {}", dam.id));
        let solid = dam.build().map_err(&place)?;
        let mut sections = Vec::with_capacity(dam.sections.len());
        for Object(section) in &dam.sections {
            cancel.check()?;
            let there = within(format!("section {}", section.id));
            let record = compared(dam, &solid, section).map_err(there);
            sections.push(record.map_err(&place)?);
        }
        let governs = governing(&sections);
        found.push(json!({"dam": dam.id, "governs": governs, "sections": sections}));
    }
    step(cancel, progress, "gravityDams", total - 1, total)?;
    document["gravity_dams"] = json!(found);
    Ok(())
}

fn face(face: Face) -> &'static str {
    match face {
        Face::Upstream => "upstream",
        Face::Downstream => "downstream",
    }
}

/// The section, the check, and the combination that are closest to failing, or past it.
fn governing(sections: &[Value]) -> Value {
    let mut most = Worst::default();
    for section in sections {
        let id = &section["section"];
        if let Some(from) = section["unstable"].get(0) {
            // Nothing balances it, so it is worse than any utilization.
            most.add(
                f64::INFINITY,
                || json!({"section": id, "check": "equilibrium", "from": from}),
            );
        }
        for check in CHECKS {
            let found = &section[check];
            if let Some(share) = found["utilization"].as_f64() {
                most.add(share, || {
                    json!({"section": id, "check": check, "from": found["from"],
                        "utilization": share})
                });
            }
        }
    }
    most.0.map_or(Value::Null, |(_, record)| record)
}

/// A section in balance in a combination.
struct State {
    total: Total,
    /// Normal stresses at both faces; zero on the one that opens.
    normal: [f64; 2],
    /// Length in compression.
    compressed: f64,
    crack: Option<dam::Crack>,
}

/// `None` if nothing balances it.
fn balance(
    cut: &dam::Section,
    loading: &dam::Loading,
    actions: &[Action],
    combination: &Combination,
) -> Result<Option<State>, EngineError> {
    let factors = &combination.factors.0;
    let factor = |cause: Cause| factors.of(cause);
    let total = combine(actions, factor)?;
    if cut.resultant(&total)?.normal <= 0.0 {
        return Ok(None);
    }
    let normal = cut.normal_stresses(&total)?;
    let whole = State {
        total,
        normal,
        compressed: cut.length(),
        crack: None,
    };
    if normal[0].min(normal[1]) >= -combination.limits.0.tension {
        return Ok(Some(whole));
    }
    Ok(match cut.crack(loading, actions, factor)? {
        // Tension of rounding.
        Cracking::Closed => Some(whole),
        Cracking::Through => None,
        Cracking::Open(crack) => Some(State {
            total: crack.total,
            normal: match crack.face {
                Face::Upstream => [0.0, crack.max_stress],
                Face::Downstream => [crack.max_stress, 0.0],
            },
            compressed: crack.compressed,
            crack: Some(crack),
        }),
    })
}

fn compared(dam: &Dam, solid: &dam::Dam, section: &Section) -> Result<Value, EngineError> {
    let cut = dam.cut(solid, section)?;
    // The pressure of an earthquake can be slow to add up, so each loading is taken once.
    let mut loadings: Vec<Option<(dam::Loading, Vec<Action>)>> = vec![None; dam.loadings.len()];
    let mut listed = Vec::new();
    let mut worst: [Worst; 5] = Default::default();
    let mut combinations = Vec::with_capacity(dam.combinations.len());
    let mut unstable = Vec::new();
    for Object(combination) in &dam.combinations {
        let from = &combination.id;
        let place = within(format!("combination {from}"));
        let i = dam.place(combination).map_err(&place)?;
        if loadings[i].is_none() {
            let loading = dam.loading(&dam.loadings[i].0, section).map_err(&place)?;
            let actions = cut.actions(&loading).map_err(&place)?;
            listed.extend(actions.iter().map(|a| {
                json!({"loading": dam.loadings[i].0.id, "action": name(a.cause),
                    "horizontal": a.horizontal, "vertical": a.vertical,
                    "restoring": a.restoring, "overturning": a.overturning})
            }));
            loadings[i] = Some((loading, actions));
        }
        let Some((loading, actions)) = &loadings[i] else {
            continue;
        };
        let state = balance(&cut, loading, actions, combination).map_err(&place)?;
        let total = match &state {
            Some(state) => state.total,
            None => combine(actions, |cause| combination.factors.0.of(cause))?,
        };
        let resultant = cut.resultant(&total).map_err(&place)?;
        let mut record = json!({"combination": from, "normal": resultant.normal,
            "shear": resultant.shear, "moment": total.moment});
        if let Some(a) = resultant.from_downstream {
            record["from_downstream"] = json!(a);
        }
        match &state {
            Some(state) => {
                record["stresses"] = json!(state.normal);
                record["compressed"] = json!(state.compressed);
                let stands = checks(
                    &mut worst,
                    &cut,
                    section,
                    loading,
                    actions,
                    combination,
                    state,
                )
                .map_err(&place)?;
                if !stands {
                    unstable.push(from);
                }
            }
            None => unstable.push(from),
        }
        combinations.push(record);
    }
    let mut record = json!({"section": section.id, "upstream": cut.upstream,
        "downstream": cut.downstream, "length": cut.length(), "actions": listed,
        "combinations": combinations});
    for (check, worst) in CHECKS.into_iter().zip(worst) {
        worst.write(&mut record, check);
    }
    if !unstable.is_empty() {
        record["unstable"] = json!(unstable);
    }
    Ok(record)
}

/// Notes the checks of a combination, and says whether something resists each action.
fn checks(
    worst: &mut [Worst; 5],
    cut: &dam::Section,
    section: &Section,
    loading: &dam::Loading,
    actions: &[Action],
    combination: &Combination,
    state: &State,
) -> Result<bool, EngineError> {
    let (from, limits) = (&combination.id, &combination.limits.0);
    let factor = |cause: Cause| combination.factors.0.of(cause);
    let [sliding, overturning, compression, tension, crack] = worst;
    let resultant = cut.resultant(&state.total)?;
    let slide = cut.sliding(
        &state.total,
        Friction::Coefficient(section.friction),
        section.cohesion,
        state.compressed,
        // The rock downstream only holds a dam that goes toward it.
        section.passive.filter(|_| resultant.shear > 0.0),
    )?;
    let mut stands = compare(
        sliding,
        from,
        slide.demand,
        slide.resistance / limits.sliding,
    );
    // The water of the crack in the place of that of the closed section.
    let mut moved = actions.to_vec();
    if let Some(uplift) = state.crack.and_then(|c| c.uplift) {
        for action in moved.iter_mut().filter(|a| a.cause == Cause::Uplift) {
            *action = uplift;
        }
    }
    let tips = tipping(&moved, factor)?;
    stands &= compare(
        overturning,
        from,
        tips.overturning,
        tips.resisting / limits.overturning,
    );
    let faces = cut.face_stresses(loading, state.normal, factor)?;
    let open = state.crack.map(|c| c.face);
    for (side, stress) in [Face::Upstream, Face::Downstream].into_iter().zip(faces) {
        // An open face carries nothing.
        if open == Some(side) {
            continue;
        }
        let share = stress.major / limits.compression;
        if share > 0.0 {
            compression.add(share, || {
                json!({"from": from, "face": face(side), "stress": stress.major,
                    "utilization": share})
            });
        }
        if stress.normal < 0.0 && limits.tension > 0.0 {
            let share = -stress.normal / limits.tension;
            tension.add(share, || {
                json!({"from": from, "face": face(side), "stress": -stress.normal,
                    "utilization": share})
            });
        }
    }
    if let Some(c) = &state.crack {
        let fraction = c.compressed / cut.length();
        let share = limits.compressed / fraction;
        crack.add(share, || {
            json!({"from": from, "face": face(c.face), "length": c.length,
                "compressed": fraction, "utilization": share})
        });
    }
    Ok(stands)
}
