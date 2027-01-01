//! Connections of members: they divide their forces and send them to the groups.
use super::*;
use crate::connections::{Gusset, Joint, Panel};
use engine_connections::bracing::GussetForces;
use engine_connections::shares::{combined, EndForces};
use engine_connections::shear::{double_angle, plate_stress, through_plate, Hinged};
use engine_connections::splice::plates;
use engine_connections::Action;

pub(super) fn execute(
    options: &Options,
    groups: &mut Groups<'_>,
    cancel: &CancelToken,
) -> Result<Map<String, Value>, Failure> {
    let mut found = send(options, groups, cancel)?;
    let mut list = Vec::new();
    for Object(own) in &options.panels {
        cancel.check()?;
        list.push(panel(own, options).map_err(within(format!("panel {}", own.id)))?);
    }
    found.insert("panels".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.joints {
        let place = within(format!("joint {}", own.id));
        list.push(joint(own, options.all_limits, &place, cancel)?);
    }
    found.insert("joints".into(), json!(list));
    Ok(found)
}

/// The connections that send forces to groups.
pub(super) fn send(
    options: &Options,
    groups: &mut Groups<'_>,
    cancel: &CancelToken,
) -> Result<Map<String, Value>, Failure> {
    let mut found = Map::new();
    found.insert("gussets".into(), json!(gussets(options, groups)?));
    cancel.check()?;
    found.insert("splices".into(), json!(splices(options, groups)?));
    cancel.check()?;
    let list = shear_plates(options, groups)?;
    found.insert("shear_plates".into(), json!(list));
    cancel.check()?;
    let list = double_angles(options, groups)?;
    found.insert("double_angles".into(), json!(list));
    Ok(found)
}

type Found = Result<Vec<Value>, EngineError>;

fn forces(action: &Action) -> Value {
    json!({"force": action.force, "moment": action.moment, "at": action.at})
}

fn end(end: &EndForces) -> Value {
    json!({"axial": end.axial, "shear": end.shear, "moment": end.moment})
}

fn gussets(options: &Options, groups: &mut Groups<'_>) -> Found {
    let mut list = Vec::new();
    for Object(own) in &options.gussets {
        let place = within(format!("gusset {}", own.id));
        let plate = own.plate();
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            let place = |error| place(within(format!("action {}", action.id))(error));
            let found = plate
                .uniform(action.force, own.angle, action.shift)
                .and_then(|f| f.with_beam(action.beam_shear, action.beam_axial))
                .map_err(place)?;
            let mut worst = Worst::default();
            gusset_edges(&mut worst, own, &action.id, &found).map_err(place)?;
            for (group, load) in [
                (&own.beam_group, &found.on_beam),
                (&own.column_group, &found.on_column),
                (&own.end_group, &found.beam_on_column),
            ] {
                if let Some(id) = group {
                    let sent = groups.send(id, &own.id, &action.id, load);
                    worst.merge(sent.map_err(place)?);
                }
            }
            let row = json!({"action": action.id, "on_beam": forces(&found.on_beam),
                "on_column": forces(&found.on_column),
                "beam_on_column": forces(&found.beam_on_column),
                "column_moment": found.column_moment});
            rows.add(row, worst);
        }
        let mut piece = json!({"id": own.id, "uniform_length": plate.uniform_length(own.angle).map_err(place)?});
        rows.write(&mut piece);
        list.push(piece);
    }
    Ok(list)
}

/// Compares the edges of a gusset, and the webs behind them.
fn gusset_edges(
    worst: &mut Worst,
    own: &Gusset,
    action: &str,
    found: &GussetForces,
) -> Result<(), EngineError> {
    let [beam, column] = [&found.on_beam, &found.on_column];
    // Across each joint, along it, and about its center.
    let across = [
        [beam.force[1], beam.force[0], beam.moment[2]],
        [column.force[0], column.force[1], column.moment[2]],
    ];
    let faces = [
        ["beam_face", "beam_face_normal", "beam_face_shear"],
        ["column_face", "column_face_normal", "column_face_shear"],
    ];
    for ((face, names), [axial, shear, moment]) in [&own.beam_face, &own.column_face]
        .into_iter()
        .zip(faces)
        .zip(across)
    {
        if let Some(Object(face)) = face {
            let (section, resisted) = face.section()?;
            let forces = EndForces {
                axial,
                shear,
                moment,
            };
            let place = (action, None);
            members::stresses(worst, names, place, &section, &resisted, (&forces, 0.0))?;
        }
    }
    for (i, (web, [force, _, moment])) in [&own.beam_web, &own.column_web]
        .into_iter()
        .zip(across)
        .enumerate()
    {
        if let Some(Object(web)) = web {
            let strengths = web.strengths()?;
            let place = (action, Some(i));
            forces::press(worst, (web, &strengths), place, [force, moment])?;
        }
    }
    Ok(())
}

fn splices(options: &Options, groups: &mut Groups<'_>) -> Found {
    let mut list = Vec::new();
    for Object(own) in &options.splices {
        let place = within(format!("splice {}", own.id));
        let section = own.section().map_err(&place)?;
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            let place = |error| place(within(format!("action {}", action.id))(error));
            let (whole, spliced) = own.forces(action).map_err(place)?;
            let found = &spliced.plates;
            let mut worst = Worst::default();
            if let Some(Object(contact)) = &own.contact {
                let web = &whole.web;
                let bend = 6.0 * web.moment.abs() / (section.web * section.web_height);
                // At the worst edge of each flange, which its own moment also presses.
                let inertias = own.inertias();
                let edge = |i: usize| {
                    let [_, moment] = spliced.across[i];
                    moment.abs() * own.half_width(i) / inertias[i]
                };
                let pressures = [
                    edge(0) - whole.top / section.flanges[0],
                    edge(1) - whole.bottom / section.flanges[1],
                    bend - web.axial / section.web,
                ];
                for (i, pressure) in pressures.into_iter().enumerate() {
                    let compared = (pressure.max(0.0), contact.stress, "Pa");
                    worst.compare(&action.id, "contact", Some(i), compared);
                }
            }
            if let Some([top, bottom]) = own.flange_strengths {
                for (name, force, strength) in [
                    ("top_flange", found.top, top),
                    ("bottom_flange", found.bottom, bottom),
                ] {
                    worst.compare(&action.id, name, None, (force.abs(), strength, "N"));
                }
            }
            if let Some(id) = &own.web_group {
                let sent = groups.send(id, &own.id, &action.id, &found.web_group);
                worst.merge(sent.map_err(place)?);
            }
            let mut row = json!({"action": action.id, "top": found.top, "bottom": found.bottom,
                "web": end(&found.web)});
            if own.lateral {
                row["flanges"] = json!([end(&spliced.flange(0)), end(&spliced.flange(1))]);
            }
            for (key, force, areas) in [
                ("top_plates", found.top, &own.top_plates),
                ("bottom_plates", found.bottom, &own.bottom_plates),
            ] {
                if !areas.is_empty() {
                    row[key] = json!(plates(force, areas).map_err(place)?);
                }
            }
            rows.add(row, worst);
        }
        let mut piece = json!({"id": own.id});
        rows.write(&mut piece);
        list.push(piece);
    }
    Ok(list)
}

fn shear_plates(options: &Options, groups: &mut Groups<'_>) -> Found {
    let mut list = Vec::new();
    for Object(own) in &options.shear_plates {
        let place = within(format!("shear plate {}", own.id));
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            let place = |error| place(within(format!("action {}", action.id))(error));
            let beam = Hinged {
                force: action.force,
                hinge: own.hinge,
            };
            let mut worst = Worst::default();
            let mut sections = Vec::new();
            for (i, Object(at)) in own.sections.iter().enumerate() {
                let inside = beam.in_plate(at.at).map_err(place)?;
                let stress = plate_stress(&inside, at.height, at.thickness).map_err(place)?;
                let mut section = end(&inside);
                section["edges"] = json!(stress.edges);
                section["shear_stress"] = json!(stress.shear);
                sections.push(section);
                if let (Some(normal), Some(shear)) = (at.normal_stress, at.shear_stress) {
                    let [top, bottom] = stress.edges.map(f64::abs);
                    let shares = [top.max(bottom) / normal, stress.shear.abs() / shear];
                    let used = combined(&shares, at.interaction).map_err(place)?;
                    worst.add(used, || limit(&action.id, "section", Some(i), used));
                    let (own, at) = (&action.id, Some(i));
                    let peak = top.max(bottom);
                    worst.part(own, "section_normal", at, (peak, normal, "Pa"));
                    worst.part(own, "section_shear", at, (stress.shear.abs(), shear, "Pa"));
                }
                let place_of = (action.id.as_str(), Some(i));
                let checked = at.checked();
                members::compare(&mut worst, &checked, place_of, &inside, 0.0, rows.every)
                    .map_err(place)?;
            }
            let load = Action::in_plane(action.force, own.hinge);
            for id in &own.groups {
                let sent = groups.send(id, &own.id, &action.id, &load);
                worst.merge(sent.map_err(place)?);
            }
            let mut row = json!({"action": action.id, "sections": sections});
            if let Some(Object(through)) = &own.through {
                let [near, far] = through.faces;
                let distance = own.hinge[0] - near;
                let faces = through_plate(action.force, distance, near - far).map_err(place)?;
                for (k, id) in through.groups.iter().flatten().enumerate() {
                    let at = [through.faces[k], own.hinge[1]];
                    let load = Action::in_plane(faces[k], at);
                    let sent = groups.send(id, &own.id, &action.id, &load);
                    worst.merge(sent.map_err(place)?);
                }
                row["faces"] = json!(faces);
            }
            rows.add(row, worst);
        }
        let mut piece = json!({"id": own.id});
        rows.write(&mut piece);
        list.push(piece);
    }
    Ok(list)
}

fn double_angles(options: &Options, groups: &mut Groups<'_>) -> Found {
    let mut list = Vec::new();
    for Object(own) in &options.double_angles {
        let place = within(format!("double angle {}", own.id));
        let web = groups.centroid(&own.web_group).map_err(&place)?;
        let support = groups.centroid(&own.support_group).map_err(&place)?;
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            let place = |error| place(within(format!("action {}", action.id))(error));
            let found = double_angle(action.force, own.height, web, support).map_err(place)?;
            let mut worst = Worst::default();
            for (id, load) in [
                (&own.web_group, &found.web_leg),
                (&own.support_group, &found.support_leg),
            ] {
                let sent = groups.send(id, &own.id, &action.id, load);
                worst.merge(sent.map_err(place)?);
            }
            let row = json!({"action": action.id, "web_leg": forces(&found.web_leg),
                "support_leg": forces(&found.support_leg)});
            rows.add(row, worst);
        }
        let mut piece = json!({"id": own.id});
        rows.write(&mut piece);
        list.push(piece);
    }
    Ok(list)
}

fn panel(own: &Panel, options: &Options) -> Result<Value, EngineError> {
    let panel = own.panel();
    let strength = panel.strength()?;
    let mut rows = Rows::new(options.all_limits);
    for Object(action) in &own.actions {
        let shear = panel
            .panel
            .demand(own.moments(options, action)?, action.column_shear)?;
        let mut worst = Worst::default();
        worst.compare(&action.id, "panel", None, (shear.abs(), strength, "N"));
        let mut row = json!({"action": action.id, "shear": shear});
        if !own.doublers.is_empty() {
            let shares = panel.shares(shear)?;
            let mut plates = Vec::with_capacity(shares.len());
            for (i, (plate, taken)) in panel.doublers.iter().zip(shares).enumerate() {
                let Object(input) = &own.doublers[i];
                let flow = plate.flow(taken);
                let asked = if input.develop {
                    plate.flow(plate.strength())
                } else {
                    flow.abs()
                };
                for (name, weld) in [
                    ("doubler_side_weld", &input.side_weld),
                    ("doubler_end_weld", &input.end_weld),
                ] {
                    if let Some(Object(weld)) = weld {
                        worst.compare(&action.id, name, Some(i), (asked, weld.flow()?, "N/m"));
                    }
                }
                plates.push(json!({"shear": taken, "flow": flow}));
            }
            row["doublers"] = json!(plates);
        }
        rows.add(row, worst);
    }
    let mut piece = json!({"id": own.id, "strength": strength, "stiffness": panel.stiffness()?,
        "rotational_stiffness": panel.stiffness()? * panel.panel.height});
    rows.write(&mut piece);
    Ok(piece)
}

fn joint(
    own: &Joint,
    every: bool,
    place: &impl Fn(EngineError) -> EngineError,
    cancel: &CancelToken,
) -> Result<Value, Failure> {
    let both = [false, true].map(|turned| own.sheared(turned, None));
    let [above, below] = both;
    let (above, below) = (above.map_err(place)?, below.map_err(place)?);
    let mut rows = Rows::new(every);
    for Object(action) in &own.actions {
        cancel.check()?;
        let place = |error| place(within(format!("action {}", action.id))(error));
        let turned = action.moment < 0.0;
        let sign = if turned { -1.0 } else { 1.0 };
        let sheared;
        let whole = match (action.shear_ratio, turned) {
            (None, false) => &above,
            (None, true) => &below,
            (ratio, turned) => {
                sheared = own.sheared(turned, ratio).map_err(place)?;
                &sheared
            }
        };
        let joint = &whole.rows;
        let moment = action.moment.abs();
        let mut row = json!({"action": action.id});
        if let Some(ratio) = action.shear_ratio {
            row["shear_ratio"] = json!(ratio);
        }
        let mut worst = Worst::default();
        let [push, pull] = joint.axial_range();
        let strength = if (push..=pull).contains(&action.axial) {
            joint.strength(action.axial).map_err(place)?
        } else {
            0.0
        };
        if strength <= 0.0 {
            rows.unstable.push(action.id.clone());
            rows.rows.push(row);
            continue;
        }
        let used = moment / strength;
        worst.compare(&action.id, "joint", None, (moment, strength, "N·m"));
        row["strength"] = json!(sign * strength);
        let initial = joint.initial_stiffness().map_err(place)?;
        // The other beam can turn the joint against its moment: then it has no stiffness.
        let left = 1.0 - whole.back * initial;
        if left > 0.0 {
            row["initial_stiffness"] = json!(initial / left);
        }
        if let Some(most) = joint.rotation_capacity(action.axial).map_err(place)? {
            let most = whole.seen(most, action.axial).map_err(place)?;
            row["rotation_capacity"] = json!(sign * most);
        }
        if own.secant && moment == 0.0 && left > 0.0 {
            row["secant_stiffness"] = row["initial_stiffness"].clone();
        }
        if used <= 1.0 {
            let turn = joint.rotation(moment, action.axial).map_err(place)?;
            if let Some(turn) = turn {
                let state = joint.at(turn, action.axial).map_err(place)?;
                let turn = whole.seen(turn, action.axial).map_err(place)?;
                row["rotation"] = json!(sign * turn);
                if own.secant && moment > 0.0 && turn > 0.0 {
                    row["secant_stiffness"] = json!(moment / turn);
                }
                row["opening"] = json!(state.opening);
                row["forces"] = json!(state.forces);
                for (i, (row, force)) in joint.rows().iter().zip(&state.forces).enumerate() {
                    if row.law.strength() > 0.0 {
                        let compared = (force.abs(), row.law.strength(), "N");
                        worst.part(&action.id, "row", Some(i), compared);
                    }
                }
            }
        }
        // A rotation does not give the moment when the other beam turns the panel.
        if !own.rotations.is_empty() && whole.back == 0.0 {
            let mut curve = Vec::with_capacity(own.rotations.len());
            for rotation in &own.rotations {
                let state = joint.at(*rotation, action.axial).map_err(place)?;
                if state.broken.is_empty() {
                    curve.push([sign * rotation, sign * state.moment]);
                }
            }
            row["curve"] = json!(curve);
        }
        rows.add(row, worst);
    }
    let mut piece = json!({"id": own.id});
    if let Some(rows) = own.components().map_err(place)? {
        let one = |[stiffness, strength]: &[f64; 2]| json!({"stiffness": stiffness, "strength": strength});
        piece["components"] = rows
            .iter()
            .map(|row| row.iter().map(one).collect::<Value>())
            .collect();
    }
    rows.write(&mut piece);
    Ok(piece)
}
