//! Base plates, T-stubs, yield lines, and holes.
use super::*;
use crate::connections::{BasePlate, HeldBolt, PlateMethod, Tee, TubeFace, Whitmore};
use engine_connections::base_plate::bending;
use engine_connections::contact::ContactState;
use engine_connections::tee::{Failure as TeeFailure, Prying};
use engine_connections::yield_line::plastic_moment;
use engine_connections::Action;

const SIDES: [&str; 4] = ["right", "left", "top", "bottom"];

pub(super) fn execute(
    options: &Options,
    groups: &mut Groups<'_>,
    found: &mut Map<String, Value>,
    cancel: &CancelToken,
) -> Result<(), Failure> {
    let mut list = Vec::new();
    for Object(plate) in &options.base_plates {
        let place = within(format!("base plate {}", plate.id));
        list.push(base_plate(
            plate,
            groups,
            options.all_limits,
            &place,
            cancel,
        )?);
    }
    found.insert("base_plates".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.tees {
        cancel.check()?;
        list.push(tee(own, options.all_limits).map_err(within(format!("tee {}", own.id)))?);
    }
    found.insert("tees".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.held_bolts {
        cancel.check()?;
        list.push(
            held_bolt(own, options.all_limits).map_err(within(format!("held bolt {}", own.id)))?,
        );
    }
    found.insert("held_bolts".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.end_plates {
        cancel.check()?;
        let place = within(format!("end plate {}", own.id));
        let work = own.plate().moment().map_err(&place)?.work;
        let strength = work * own.plastic().map_err(&place)?;
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            rows.compare(&action.id, "plate", (action.moment, strength, "N·m"));
        }
        let mut piece = json!({"id": own.id, "strength": strength});
        rows.write(&mut piece);
        list.push(piece);
    }
    found.insert("end_plates".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.tube_faces {
        cancel.check()?;
        list.push(
            tube_face(own, options.all_limits).map_err(within(format!("tube face {}", own.id)))?,
        );
    }
    found.insert("tube_faces".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.yield_lines {
        cancel.check()?;
        let strength = own.strength();
        let strength = strength.map_err(within(format!("yield line {}", own.id)))?;
        let mut piece = json!({"id": own.id, "strength": strength});
        pulls(&own.actions, "plate", strength, options.all_limits).write(&mut piece);
        list.push(piece);
    }
    found.insert("yield_lines".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.block_shears {
        cancel.check()?;
        let block = own.weakest();
        let block = block.map_err(within(format!("block shear {}", own.id)))?;
        let mut piece = json!({"id": own.id, "strength": block.strength,
            "tension_area": block.tension_area, "shear_gross": block.shear_gross,
            "shear_net": block.shear_net, "torn": block.torn});
        pulls(&own.actions, "block", block.strength, options.all_limits).write(&mut piece);
        list.push(piece);
    }
    found.insert("block_shears".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.whitmore_sections {
        cancel.check()?;
        let place = within(format!("whitmore section {}", own.id));
        list.push(whitmore_section(own, options.all_limits).map_err(place)?);
    }
    found.insert("whitmore_sections".into(), json!(list));
    Ok(())
}

fn pulls(
    actions: &[Object<crate::connections::Pull>],
    name: &'static str,
    strength: f64,
    every: bool,
) -> Rows {
    let mut rows = Rows::new(every);
    for Object(action) in actions {
        rows.compare(&action.id, name, (action.force, strength, "N"));
    }
    rows
}

fn base_plate(
    plate: &BasePlate,
    groups: &mut Groups<'_>,
    every: bool,
    place: &impl Fn(EngineError) -> EngineError,
    cancel: &CancelToken,
) -> Result<Value, Failure> {
    let contact = plate.contact().map_err(place)?;
    // With a holding, its own limits have the rods.
    let (holding, strengths) = if plate.holds() {
        (Some(plate.holding().map_err(place)?), vec![])
    } else {
        (None, plate.anchor_strengths())
    };
    let mut rows = Rows::new(every);
    for Object(load) in &plate.actions {
        cancel.check()?;
        let given = load.action();
        let place = |error| place(within(format!("action {}", load.id))(error));
        let mut row = json!({"action": load.id});
        // The couples of the lugs come back to the plate.
        let held = match &holding {
            Some(holding) => match holding.transfer.solve(&contact, &given) {
                Ok(found) => Some(found),
                Err(error) if error.code == "ENG-E-0007" => None,
                Err(error) => return Err(place(error).into()),
            },
            None => None,
        };
        let action = held.as_ref().map_or(
            Action::out_of_plane(given.force[2], [given.moment[0], given.moment[1]], given.at),
            |held| held.action,
        );
        let mut worst = Worst::default();
        let loaded = action.force != [0.0; 3] || action.moment != [0.0; 3];
        if plate.method == PlateMethod::Plastic && loaded {
            let rest = action.times(0.0);
            let factor = contact.strength(&action, &rest).map_err(place)?.factor;
            if factor <= 0.0 {
                rows.unstable.push(load.id.clone());
                rows.rows.push(row);
                continue;
            }
            let used = 1.0 / factor;
            worst.add(used, || limit(&load.id, "plastic", None, used));
        }
        let solved = match (&held, &holding) {
            (Some(held), _) => Ok(held.state.clone()),
            (None, Some(_)) => Err(EngineError::new("ENG-E-0007", "")),
            (None, None) => contact.state(&action),
        };
        let state = match solved {
            Ok(state) => Some(state),
            // Nothing balances the action: with the method `plastic`, its utilization says so.
            Err(error) if error.code == "ENG-E-0007" => None,
            Err(error) => return Err(place(error).into()),
        };
        if let Some(state) = state {
            if plate.method == PlateMethod::Elastic {
                press(&mut worst, plate, &strengths, &state, &load.id);
            }
            bend(&mut row, &mut worst, plate, &contact, &state, &load.id).map_err(place)?;
            if let (Some(holding), Some(held)) = (&holding, &held) {
                let own = anchorage::Case {
                    plate,
                    holding,
                    held,
                    given: &given,
                    action: &load.id,
                };
                let steady = own.compare(&mut row, &mut worst, groups).map_err(place)?;
                if !steady {
                    rows.unstable.push(load.id.clone());
                }
            }
            row["state"] = json!({
                "motion": {"translation": state.motion.translation,
                    "rotation": state.motion.rotation},
                "anchors": state.anchors, "compression": state.compression,
                "peak_pressure": state.peak_pressure, "contact_area": state.contact_area,
                "stiffness": state.stiffness});
            if let Some(at) = state.compression_at {
                row["state"]["compression_at"] = json!(at);
            }
        } else if plate.method == PlateMethod::Elastic
            || holding.is_some() && worst.most.as_ref().is_none_or(|m| m.utilization <= 1.0)
        {
            rows.unstable.push(load.id.clone());
        }
        rows.add(row, worst);
    }
    let mut piece = json!({"id": plate.id});
    rows.write(&mut piece);
    Ok(piece)
}

/// Elastic pressure and tensions against their strengths.
fn press(
    worst: &mut Worst,
    plate: &BasePlate,
    strengths: &[Option<f64>],
    state: &ContactState,
    action: &str,
) {
    if let Some(strength) = plate.strength {
        let used = state.peak_pressure / strength;
        worst.add(used, || {
            limit(action, "pressure", None, used).of(state.peak_pressure, strength, "Pa")
        });
    }
    for (i, (tension, strength)) in state.anchors.iter().zip(strengths).enumerate() {
        if let Some(strength) = strength {
            let used = tension / strength;
            worst.add(used, || {
                limit(action, "anchor", Some(i), used).of(*tension, *strength, "N")
            });
        }
    }
}

/// Bending at the four sides of the column, against the strength of the plate.
fn bend(
    row: &mut Value,
    worst: &mut Worst,
    plate: &BasePlate,
    contact: &engine_connections::contact::Contact,
    state: &ContactState,
    action: &str,
) -> Result<(), EngineError> {
    let Some(Object(asked)) = &plate.bending else {
        return Ok(());
    };
    // Anchors with prying bend their own part of the plate, compared apart.
    let mut whole = state.clone();
    for (tension, own) in whole.anchors.iter_mut().zip(plate.anchor_prying()) {
        if own {
            *tension = 0.0;
        }
    }
    let mut sides = Vec::new();
    for (i, line) in asked.lines().into_iter().enumerate() {
        let found = bending(contact, state, line)?;
        let most = bending(contact, &whole, line)?.most_per_width(asked.anchor_width)?;
        sides.push(
            json!({"side": SIDES[i], "width": found.width, "pressure": found.pressure,
            "anchors": found.anchors, "shear": found.shear, "moment_per_width": most}),
        );
        if let Some(stress) = asked.stress {
            let strength = plastic_moment(plate.thickness(), stress)?;
            let used = most / strength;
            // N·m per m.
            worst.add(used, || {
                limit(action, "plate", Some(i), used).of(most, strength, "N")
            });
        }
    }
    row["bending"] = json!(sides);
    Ok(())
}

fn prying(state: &Prying) -> Value {
    json!({"prying": state.prying, "bolt": state.bolt, "stem": state.stem,
        "bolt_line": state.bolt_line})
}

fn tee(own: &Tee, every: bool) -> Result<Value, EngineError> {
    let flange = own.flange()?;
    let elastic = own.elastic()?;
    let strength = flange.strength()?;
    let failure = match strength.failure {
        TeeFailure::Flange => "flange",
        TeeFailure::FlangeAndBolt => "flange_and_bolt",
        TeeFailure::Bolt => "bolt",
    };
    let mut piece = json!({"id": own.id, "strength": strength.total, "failure": failure,
        "flange": strength.flange, "flange_and_bolt": strength.flange_and_bolt,
        "bolt": strength.bolt});
    if let Some(elastic) = &elastic {
        piece["stiffness"] = json!(elastic.stiffness()?);
    }
    let mut rows = Rows::new(every);
    for Object(action) in &own.actions {
        let used = action.force / strength.total;
        let mut row = json!({"action": action.id});
        if used <= 1.0 {
            row["plastic"] = prying(&flange.at(action.force)?);
        }
        if let Some(elastic) = &elastic {
            let (state, opening) = elastic.at(action.force)?;
            row["elastic"] = prying(&state);
            row["opening"] = json!(opening);
        }
        let mut worst = Worst::default();
        // The one that governs first, and then the other mechanisms.
        worst.compare(
            &action.id,
            failure,
            None,
            (action.force, strength.total, "N"),
        );
        for (name, load) in [
            ("flange", strength.flange),
            ("flange_and_bolt", strength.flange_and_bolt),
            ("bolt", strength.bolt),
        ] {
            if name != failure {
                worst.part(&action.id, name, None, (action.force, load, "N"));
            }
        }
        rows.add(row, worst);
    }
    rows.write(&mut piece);
    Ok(piece)
}

fn held_bolt(own: &HeldBolt, every: bool) -> Result<Value, EngineError> {
    let plastic = own.plastic()?;
    let (strength, fan) = own.plate().strength(plastic)?;
    let mut piece = json!({"id": own.id, "strength": strength,
        "mechanism": if fan { "fan" } else { "straight" },
        "effective_length": strength / plastic * own.arm / 2.0});
    pulls(&own.actions, "plate", strength, every).write(&mut piece);
    Ok(piece)
}

fn tube_face(own: &TubeFace, every: bool) -> Result<Value, EngineError> {
    let strength = own.face().strength(own.plastic()?)?;
    let mut piece = json!({"id": own.id, "force": strength.force});
    for (name, moment) in [
        ("moment_along", strength.moment_along),
        ("moment_across", strength.moment_across),
    ] {
        if let Some(moment) = moment {
            piece[name] = json!(moment);
        }
    }
    let mut rows = Rows::new(every);
    for Object(action) in &own.actions {
        let used = strength.used(action.force, action.moments)?;
        let mut worst = Worst::default();
        worst.add(used, || limit(&action.id, "plate", None, used));
        let [along, across] = action.moments.map(f64::abs);
        for (name, demand, strength, unit) in [
            ("plate_force", action.force.abs(), Some(strength.force), "N"),
            ("plate_moment_along", along, strength.moment_along, "N·m"),
            ("plate_moment_across", across, strength.moment_across, "N·m"),
        ] {
            if let Some(strength) = strength {
                worst.part(&action.id, name, None, (demand, strength, unit));
            }
        }
        rows.add(json!({"action": action.id}), worst);
    }
    rows.write(&mut piece);
    Ok(piece)
}

fn whitmore_section(own: &Whitmore, every: bool) -> Result<Value, EngineError> {
    let found = own.strength()?;
    let section = &found.section;
    let mut piece = json!({"id": own.id, "width": section.width, "spread": section.spread,
        "ends": section.ends});
    if let Some(strength) = found.gross {
        piece["strength"] = json!(strength);
    }
    if let Some(strength) = found.net {
        piece["net_strength"] = json!(strength);
    }
    if let Some((length, buckling)) = &found.buckling {
        piece["buckling"] = members::buckled(buckling);
        piece["free_length"] = json!(length);
    }
    let mut rows = Rows::new(every);
    for Object(action) in &own.actions {
        let mut worst = Worst::default();
        let (force, pushed) = (action.force.abs(), action.force < 0.0);
        let buckling = found.buckling.as_ref().map(|(_, b)| b.strength);
        for (name, strength) in [
            ("section", found.gross),
            ("net_section", found.net.filter(|_| !pushed)),
            ("buckling", buckling.filter(|_| pushed)),
        ] {
            if let Some(strength) = strength {
                worst.compare(&action.id, name, None, (force, strength, "N"));
            }
        }
        rows.add(json!({"action": action.id}), worst);
    }
    rows.write(&mut piece);
    Ok(piece)
}
