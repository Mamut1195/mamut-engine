//! Groups of `piles`: the forces of each load in every pile, and the worst of them.
use super::concrete::{self, Held};
use super::{held, used};
use crate::concrete_sections::within;
use crate::input::Object;
use crate::piles::{BlockInput, Group, GroupLoad, Model, Options};
use crate::run::concrete_members::{Unchecked, Worst};
use crate::run::Failure;
use crate::CancelToken;
use engine_core::math;
use engine_core::{EResult, EngineError};
use engine_geo::pile::group::{self, Equilibrium, PileForces};
use serde_json::{json, Value};

/// Of the largest force, for piles whose stiffness changes.
const TOLERANCE: f64 = 1e-6;
const MOST_ROUNDS: usize = 500;

/// A group in equilibrium under one load.
pub(super) struct State<'a> {
    pub load: &'a GroupLoad,
    /// Pushing down on the piles, N.
    vertical: f64,
    pub found: Equilibrium,
}

/// Largest values of a pile, each with its load.
#[derive(Default)]
struct Extremes {
    compression: Worst,
    tension: Worst,
    shear: Worst,
    moment: Worst,
}

/// Each of `cases` has one load, or, for a spectrum, the ends of the box that has every load that
/// can act. In that box this takes only what is largest at its ends: see ENG-GEO-017.
pub(super) fn execute(
    options: &Options,
    group: &Group,
    cases: &[&[Object<GroupLoad>]],
    cancel: &CancelToken,
    unchecked: &mut Vec<Unchecked>,
) -> Result<Value, Failure> {
    let place = within(format!("In group {}", group.id));
    let grounds = group.grounds(options).map_err(&place)?;
    let models = group.models(options, &grounds).map_err(&place)?;
    let members = group.members(&models).map_err(&place)?;
    let piles = group::Group::new(members).map_err(&place)?;
    // The model of each pile, in their order.
    let own = group
        .piles
        .iter()
        .map(|Object(m)| Ok(&models[group.head(m)?]));
    let own = own.collect::<EResult<Vec<&Model<'_>>>>().map_err(&place)?;

    let (mut records, mut states) = (Vec::new(), Vec::new());
    if cases.iter().any(|case| case.len() > 1) {
        apart(group, &own).map_err(&place)?;
    }
    for (case, Object(load)) in cases
        .iter()
        .flat_map(|c| c.iter().map(move |load| (c, load)))
    {
        cancel.check()?;
        let place = within(format!("In group {}, load {}", group.id, load.id));
        let total = group.total(load).map_err(&place)?;
        let found = if own.iter().any(|m| m.changes()) {
            piles.iterate(total, TOLERANCE, MOST_ROUNDS, |i, at| {
                own[i].stiffness(Some(at))
            })
        } else {
            piles.solve(total)
        };
        let found = match held(found).map_err(&place)? {
            Ok(found) => found,
            Err(reason) if case.len() > 1 => {
                return Err(place(EngineError::new("ENG-E-0010", reason)).into());
            }
            Err(reason) => {
                records.push(json!({"load": load.id, "force": total.force,
                    "moment": total.moment, "failure": reason}));
                continue;
            }
        };
        if case.len() > 1 {
            pressed(&own, &found).map_err(&place)?;
        } else {
            let forces = group.piles.iter().zip(&found.piles);
            let forces: Vec<Value> = forces.map(|(p, f)| pile(&p.0.id, f)).collect();
            records.push(
                json!({"load": load.id, "force": total.force, "moment": total.moment,
                "displacement": found.displacement, "rotation": found.rotation,
                "piles": forces}),
            );
        }
        states.push(State {
            load,
            vertical: 0.0 - total.force[2],
            found,
        });
    }
    let mut record = json!({"group": group.id, "loads": records});
    record["piles"] = json!(worst(group, &own, &states, cancel, &place)?);
    if group.cap.is_some() {
        cap(&mut record, group, &states).map_err(&place)?;
    }
    if group.struts.is_some() {
        struts(&mut record, group, &states).map_err(&place)?;
    }
    if let Some(Object(asked)) = &group.concrete {
        let spectra = cases.iter().filter(|case| case.len() > 1);
        let spectra: Vec<_> = spectra.map(|case| case[0].0.id.as_str()).collect();
        let held = Held {
            options,
            group,
            models: &own,
            states: &states,
            spectra: &spectra,
            cancel,
        };
        record["concrete"] =
            concrete::execute(&held, asked, unchecked).map_err(|mut failure| {
                for d in &mut failure.1 {
                    d.cause = format!("In group {}, concrete: {}", group.id, d.cause);
                }
                failure
            })?;
    }
    if let Some(Object(asked)) = &group.block {
        record["block"] = block(options, group, asked, &models, &states).map_err(&place)?;
    }
    Ok(record)
}

/// Rejects what may be worse between the extremes of a spectrum than at them.
fn apart(group: &Group, models: &[&Model<'_>]) -> EResult<()> {
    let why = if models.iter().any(|m| m.changes()) {
        "the curves of a pile need forces that act together. Give the `axial` and `lateral` of its heads"
    } else if group.struts.is_some() {
        "`struts` need forces that act together, because a tie may be worse between the extremes. Take them out, or use `sections`"
    } else {
        return Ok(());
    };
    let text = format!("{why}: those of a spectrum are extremes that do not act together.");
    Err(EngineError::new("ENG-E-0010", text))
}

/// Between ends where no pile pulls, none does, and the forces are linear.
fn pressed(models: &[&Model<'_>], found: &Equilibrium) -> EResult<()> {
    let settlements = || found.piles.iter().map(|p| p.settlement);
    let least = -1e-12 * settlements().fold(0.0, |m: f64, s| m.max(s.abs()));
    if models
        .iter()
        .zip(settlements())
        .any(|(m, s)| m.has_sides() && s < least)
    {
        return Err(EngineError::new(
            "ENG-E-0010",
            "a pile pulls at some extremes of a spectrum, which do not act together, and there `tension` must be same.",
        ));
    }
    Ok(())
}

/// Moments with the sign of those of a pile alone.
fn pile(id: &str, f: &PileForces) -> Value {
    json!({"pile": id, "axial": f.axial, "settlement": f.settlement,
        "displacement": f.planes.map(|p| p.displacement), "shear": f.planes.map(|p| p.shear),
        "moment": f.planes.map(|p| 0.0 - p.moment), "torsion": f.torsion,
        "separated": f.separated})
}

fn worst(
    group: &Group,
    models: &[&Model<'_>],
    states: &[State<'_>],
    cancel: &CancelToken,
    place: &impl Fn(engine_core::EngineError) -> engine_core::EngineError,
) -> Result<Vec<Value>, Failure> {
    let mut records = Vec::with_capacity(group.piles.len());
    for (i, (Object(member), model)) in group.piles.iter().zip(models).enumerate() {
        cancel.check()?;
        let mut most = Extremes::default();
        for state in states {
            let (from, forces) = (&state.load.id, &state.found.piles[i]);
            let axial = forces.axial;
            let compared = |demand: f64, resisted: Option<f64>| match resisted {
                Some(resisted) => used(from, demand, resisted),
                None => json!({"from": from, "demand": demand}),
            };
            if axial > 0.0 {
                let resisted = model.resisted.map(|r| r.compression);
                most.compression.add(axial, || compared(axial, resisted));
            }
            if axial < 0.0 {
                let resisted = model.resisted.and_then(|r| r.tension);
                most.tension.add(-axial, || compared(-axial, resisted));
            }
            let [first, second] = forces.planes;
            let shear = math::hypot(first.shear, second.shear);
            most.shear
                .add(shear, || json!({"from": from, "demand": shear}));
            match model.deepest(forces).map_err(place)? {
                Some((moment, at)) => most.moment.add(
                    moment,
                    || json!({"from": from, "demand": moment, "distance": at}),
                ),
                None => {
                    let moment = math::hypot(first.moment, second.moment);
                    most.moment
                        .add(moment, || json!({"from": from, "demand": moment}));
                }
            }
        }
        let mut record = json!({"pile": member.id});
        most.compression.write(&mut record, "compression");
        most.tension.write(&mut record, "tension");
        most.shear.write(&mut record, "shear");
        most.moment.write(&mut record, "moment");
        records.push(record);
    }
    Ok(records)
}

/// Sections and control perimeters, each with its worst loads.
fn cap(record: &mut Value, group: &Group, states: &[State<'_>]) -> EResult<()> {
    let Some(Object(asked)) = &group.cap else {
        return Ok(());
    };
    if asked.sections.is_empty() && asked.punching.is_empty() {
        return Ok(());
    }
    let bare = group.bare_cap()?;
    let mut caps = Vec::with_capacity(states.len());
    for state in states {
        let piles: Vec<_> = state.found.piles.iter().map(|p| p.on_cap).collect();
        caps.push((&state.load.id, group.loaded_cap(&bare, state.load, &piles)?));
    }
    let mut sections = Vec::with_capacity(asked.sections.len());
    for Object(section) in &asked.sections {
        let (mut bottom, mut top, mut shear) = <(Worst, Worst, Worst)>::default();
        let level = asked.middle.unwrap_or(0.0);
        let cut = bare.cut_section(section.point, section.normal, level)?;
        let mut own = json!({"section": section.id});
        for (from, cap) in &caps {
            let f = cut.forces(cap)?;
            own["width"] = json!(f.width);
            let at =
                || json!({"from": from, "moment": f.moment, "shear": f.shear, "axial": f.axial});
            if f.moment > 0.0 {
                bottom.add(f.moment, at);
            }
            if f.moment < 0.0 {
                top.add(-f.moment, at);
            }
            shear.add(f.shear.abs(), at);
        }
        bottom.write(&mut own, "bottom");
        top.write(&mut own, "top");
        shear.write(&mut own, "shear");
        sections.push(own);
    }
    let mut perimeters = Vec::with_capacity(asked.punching.len());
    for Object(punching) in &asked.punching {
        let (mut force, mut moment) = <(Worst, Worst)>::default();
        let (outline, about) = group.perimeter(punching)?;
        let cut = bare.cut_perimeter(outline.clone(), about)?;
        for (from, cap) in &caps {
            let inside = cut.forces(cap)?;
            let [mx, my, _] = inside.moment;
            let vertical = inside.force[2];
            let at = || json!({"from": from, "force": vertical, "moment": [mx, my]});
            force.add(vertical.abs(), at);
            moment.add(math::hypot(mx, my), at);
        }
        let mut own = json!({"punching": punching.id, "outline": outline});
        force.write(&mut own, "force");
        moment.write(&mut own, "moment");
        perimeters.push(own);
    }
    if !sections.is_empty() {
        record["sections"] = json!(sections);
    }
    if !perimeters.is_empty() {
        record["punching"] = json!(perimeters);
    }
    Ok(())
}

fn struts(record: &mut Value, group: &Group, states: &[State<'_>]) -> EResult<()> {
    let Some(Object(asked)) = &group.struts else {
        return Ok(());
    };
    let mut struts: Vec<Worst> = group.piles.iter().map(|_| Worst::default()).collect();
    let mut ties: Vec<Worst> = Vec::new();
    let mut failures = Vec::new();
    for state in states {
        let from = &state.load.id;
        let reactions = state.found.piles.iter().map(|p| p.on_cap.force[2]);
        let reactions: Vec<f64> = reactions.collect();
        let found = match held(group.struts(asked, &reactions))? {
            Ok(found) => found,
            Err(reason) => {
                failures.push(json!({"from": from, "failure": reason}));
                continue;
            }
        };
        for (i, (worst, strut)) in struts.iter_mut().zip(&found.struts).enumerate() {
            let pile = &group.piles[i].0.id;
            worst.add(strut.force, || {
                json!({"pile": pile, "from": from, "force": strut.force,
                    "angle": strut.angle, "top": strut.top})
            });
        }
        ties.resize_with(found.ties.len(), Worst::default);
        for (worst, tie) in ties.iter_mut().zip(&found.ties) {
            let piles = tie.piles.map(|i| &group.piles[i].0.id);
            worst.add(
                tie.force,
                || json!({"piles": piles, "from": from, "force": tie.force}),
            );
        }
    }
    let list =
        |all: Vec<Worst>| -> Vec<Value> { all.into_iter().filter_map(|w| Some(w.0?.1)).collect() };
    record["struts"] = json!(list(struts));
    record["ties"] = json!(list(ties));
    if !failures.is_empty() {
        record["struts_failures"] = json!(failures);
    }
    Ok(())
}

fn block(
    options: &Options,
    group: &Group,
    asked: &BlockInput,
    models: &[Model<'_>],
    states: &[State<'_>],
) -> EResult<Value> {
    let mut record = json!({});
    if let Some(found) = group.block_capacity(asked, options, models)? {
        record["piles"] = json!(found.piles);
        record["block"] = json!(found.block);
        let mut worst = Worst::default();
        for state in states.iter().filter(|s| s.vertical > 0.0) {
            worst.add(state.vertical, || {
                used(&state.load.id, state.vertical, found.governing)
            });
        }
        worst.write(&mut record, "in_compression");
    }
    if let Some(Object(settlement)) = &asked.settlement {
        let mut worst = Worst::default();
        for state in states.iter().filter(|s| s.vertical > 0.0) {
            let named = |names: &Vec<String>| names.contains(&state.load.id);
            if settlement.loads.as_ref().is_none_or(named) {
                let found = settlement.of(asked, options, state.vertical)?;
                worst.add(
                    found,
                    || json!({"from": state.load.id, "load": state.vertical, "settlement": found}),
                );
            }
        }
        worst.write(&mut record, "settlement");
    }
    Ok(record)
}
