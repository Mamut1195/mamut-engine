//! Runs `piles`: each pile alone under its loads, and then each group.
//!
//! A load that the ground does not hold does not stop the rest: its record has a `failure` with
//! the reason instead of the values. Depths in the results are from the ground surface.
mod concrete;
mod groups;
mod supports;

pub(super) use supports::execute as under_supports;

use super::concrete_members::{warn, Worst};
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use crate::piles::{Options, Pile, PileLoad};
use engine_core::EResult;
use engine_geo::pile::bending::{Bending, Head, Push};
use engine_geo::pile::broms::Failure as Mode;
use engine_geo::pile::capacity::Shaft;
use engine_geo::pile::{axial, neutral_plane};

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
    let Some(Analysis::Piles {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent pile dispatch.").into());
    };
    singles(options, cancel, document)?;
    let mut found = Vec::with_capacity(options.groups.len());
    let mut unchecked = Vec::new();
    for Object(group) in &options.groups {
        cancel.check()?;
        let cases: Vec<_> = options.loads(&group.id).chunks(1).collect();
        found.push(groups::execute(
            options,
            group,
            &cases,
            cancel,
            &mut unchecked,
        )?);
    }
    step(cancel, progress, "piles", total - 1, total)?;
    document["pile_groups"] = json!(found);
    warn(document, &unchecked);
    Ok(())
}

/// Adds `piles` to a document with the results.
fn singles(options: &Options, cancel: &CancelToken, document: &mut Value) -> Result<(), Failure> {
    let mut piles = Vec::with_capacity(options.piles.len());
    for Object(pile) in &options.piles {
        cancel.check()?;
        piles.push(single(options, pile, cancel)?);
    }
    document["piles"] = json!(piles);
    Ok(())
}

/// The input is already checked, so an invalid value here is a load that nothing holds.
fn held<T>(result: EResult<T>) -> EResult<Result<T, String>> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(error) if error.code == "ENG-E-0010" => Ok(Err(error.message)),
        Err(error) => Err(error),
    }
}

/// Demand over resistance, with its load.
fn used(from: &str, demand: f64, resisted: f64) -> Value {
    json!({"from": from, "demand": demand, "resisted": resisted, "utilization": demand / resisted})
}

fn single(options: &Options, pile: &Pile, cancel: &CancelToken) -> Result<Value, Failure> {
    let place = within(format!("In pile {}", pile.id));
    let mut record = json!({"pile": pile.id});
    if !pile.capacities.is_empty() {
        record["capacities"] = json!(capacities(options, pile).map_err(&place)?);
    }
    if pile.neutral_plane.is_some() {
        record["neutral_planes"] = json!(neutral_planes(options, pile).map_err(&place)?);
    }
    if let Some(Object(asked)) = &pile.settlement {
        let ground = pile.axial_ground(options).map_err(&place)?;
        let model = ground.pile(false).map_err(&place)?;
        let mut found = Vec::new();
        for load in asked.loads(pile).map_err(&place)? {
            cancel.check()?;
            let state = held(model.under_load(load.axial)).map_err(&place)?;
            found.push(match state {
                Ok(state) => settled(pile, &load.id, &state, asked.profile),
                Err(reason) => json!({"from": load.id, "failure": reason}),
            });
        }
        record["settlements"] = json!(found);
        if !asked.toe_settlements.is_empty() {
            let points = model.curve(&asked.toe_settlements).map_err(&place)?;
            let point = |p: &axial::Transfer| {
                json!({"load": p.head_load, "settlement": p.head_settlement,
                    "toe_load": p.toe_load, "toe_settlement": p.toe_settlement})
            };
            record["settlement_curve"] = json!(points.iter().map(point).collect::<Vec<_>>());
        }
    }
    if let Some(Object(asked)) = &pile.lateral {
        let ground = pile.lateral_ground(options).map_err(&place)?;
        let model = ground.pile(1.0).map_err(&place)?;
        let mut found = Vec::new();
        for load in asked.loads(pile).map_err(&place)? {
            cancel.check()?;
            let state = asked.turn(load.moment).and_then(|turn| {
                let push = Push::Force(load.lateral);
                let model = model.with_compression(load.axial.max(0.0))?;
                model.solve(Head { push, turn })
            });
            found.push(match held(state).map_err(&place)? {
                Ok(state) => bent(pile, &load.id, &state, asked.profile),
                Err(reason) => json!({"from": load.id, "failure": reason}),
            });
        }
        record["lateral"] = json!(found);
    }
    if let Some(Object(asked)) = &pile.buckling {
        cancel.check()?;
        let found = asked.solve(pile, options).map_err(&place)?;
        let loads = asked.loads(pile).map_err(&place)?;
        let mut state = json!({
            "critical_load": found.load,
            "effective_length": found.effective_length,
            "loads": loads
                .iter()
                .map(|l| json!({"from": l.id, "ratio": l.axial.max(0.0) / found.load}))
                .collect::<Vec<_>>(),
        });
        if let Some(radius) = pile.gyration().map_err(&place)? {
            state["slenderness"] = json!(found.effective_length / radius);
        }
        record["buckling"] = state;
    }
    if pile.broms.is_some() {
        broms(pile).map_err(&place)?.write(&mut record, "broms");
    }
    Ok(record)
}

fn capacities(options: &Options, pile: &Pile) -> EResult<Vec<Value>> {
    let one = |Object(estimate): &Object<_>| {
        let estimate: &crate::piles::Estimate = estimate;
        let found = pile.capacity(options, estimate)?;
        let (compression, tension) = found.factored()?;
        let mut record = json!({"capacity": estimate.id, "shaft": found.shaft.resistance(),
            "toe": found.toe, "weight": found.weight, "compression": compression});
        if let (Some(shaft), Some(tension)) = (&found.tension, tension) {
            record["shaft_in_tension"] = json!(shaft.resistance());
            record["tension"] = json!(tension);
        }
        let pieces = found.shaft.pieces().iter();
        let piece = |p: &_| {
            let p: &engine_geo::pile::capacity::Friction = p;
            json!({"depths": p.depths, "resistance": p.resistance})
        };
        record["friction"] = json!(pieces.map(piece).collect::<Vec<_>>());
        let (mut pushed, mut pulled) = <(Worst, Worst)>::default();
        for load in pile.loads(estimate.loads.as_deref())? {
            let force = load.axial;
            if force > 0.0 {
                pushed.add(force, || used(&load.id, force, compression));
            } else if let (true, Some(tension)) = (force < 0.0, tension) {
                pulled.add(-force, || used(&load.id, -force, tension));
            }
        }
        pushed.write(&mut record, "in_compression");
        pulled.write(&mut record, "in_tension");
        Ok(record)
    };
    pile.capacities.iter().map(one).collect()
}

fn neutral_planes(options: &Options, pile: &Pile) -> EResult<Vec<Value>> {
    let Some(Object(asked)) = &pile.neutral_plane else {
        return Ok(vec![]);
    };
    let capacity = pile.capacity(options, pile.estimate(&asked.capacity)?)?;
    let (ratio, positive) = (asked.negative_ratio.unwrap_or(1.0), &capacity.shaft);
    let negative = positive.pieces().iter().map(|p| {
        let mut p = *p;
        p.resistance = p.resistance.map(|r| ratio * r);
        p
    });
    let negative = Shaft::new(pile.perimeter, negative.collect())?;
    let toe = asked.toe_ratio.unwrap_or(1.0) * capacity.toe;
    let depth = pile.toe_depth();
    let one = |load: &PileLoad| {
        let found = neutral_plane::find(&negative, positive, depth, load.axial, toe);
        Ok(match held(found)? {
            Ok(p) => {
                json!({"from": load.id, "depth": p.depth.max(pile.head_depth), "drag_force": p.drag_force,
                "largest_force": p.largest_force, "toe_force": p.toe_force})
            }
            Err(reason) => json!({"from": load.id, "failure": reason}),
        })
    };
    asked.loads(pile)?.into_iter().map(one).collect()
}

/// The core has its depths from the head.
fn settled(pile: &Pile, from: &str, state: &axial::Transfer, profile: bool) -> Value {
    let largest = state.largest_force();
    let mut record = json!({"from": from, "settlement": state.head_settlement,
        "toe_load": state.toe_load, "toe_settlement": state.toe_settlement,
        "largest_force": largest.force, "largest_force_depth": pile.head_depth + largest.depth});
    if let Some(depth) = state.neutral_plane {
        record["neutral_plane"] = json!(pile.head_depth + depth);
    }
    if profile {
        let station = |s: &axial::Station| {
            json!({"depth": pile.head_depth + s.depth, "force": s.force, "settlement": s.settlement,
                "friction": s.friction})
        };
        record["stations"] = json!(state.stations.iter().map(station).collect::<Vec<_>>());
    }
    record
}

/// Moments change their sign: here they are positive as that of a force above the head, and then
/// the shear is their slope.
fn bent(pile: &Pile, from: &str, state: &Bending, profile: bool) -> Value {
    let head = state.stations[0];
    let largest = state.largest_moment();
    let mut sheared = head;
    for &station in &state.stations {
        if station.shear.abs() > sheared.shear.abs() {
            sheared = station;
        }
    }
    let mut record = json!({"from": from, "displacement": head.displacement,
        "slope": head.slope, "head_moment": 0.0 - head.moment,
        "moment": 0.0 - largest.moment, "moment_depth": pile.head_depth + largest.depth,
        "shear": sheared.shear, "shear_depth": pile.head_depth + sheared.depth,
        "beyond_curves": state.beyond_curves});
    if profile {
        let station = |s: &engine_geo::pile::bending::Station| {
            json!({"depth": pile.head_depth + s.depth, "displacement": s.displacement, "slope": s.slope,
                "moment": 0.0 - s.moment, "shear": s.shear, "ground": s.ground})
        };
        record["stations"] = json!(state.stations.iter().map(station).collect::<Vec<_>>());
    }
    record
}

fn broms(pile: &Pile) -> EResult<Worst> {
    let mut worst = Worst::default();
    let Some(Object(asked)) = &pile.broms else {
        return Ok(worst);
    };
    for load in asked.loads(pile)? {
        if let Some((found, resisted)) = asked.resistance(pile, load)? {
            let demand = load.lateral.abs();
            worst.add(demand / resisted, || {
                let mut record = used(&load.id, demand, resisted);
                record["failure_mode"] = json!(match found.failure {
                    Mode::Short => "short",
                    Mode::Intermediate => "intermediate",
                    Mode::Long => "long",
                });
                record["moment"] = json!(found.moment);
                record["moment_depth"] = json!(pile.head_depth.max(0.0) + found.depth);
                record["head_moment"] = json!(found.head_moment);
                record
            });
        }
    }
    Ok(worst)
}
