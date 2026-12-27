//! Concentrated forces on webs, and flanges of columns.
use super::*;
use crate::connections::{Web, WebStrengths};
use engine_connections::web::with_moment;

pub(super) fn execute(
    options: &Options,
    found: &mut Map<String, Value>,
    cancel: &CancelToken,
) -> Result<(), Failure> {
    let mut list = Vec::new();
    for Object(own) in &options.web_forces {
        cancel.check()?;
        let place = within(format!("web force {}", own.id));
        let Object(web) = &own.web;
        let strengths = web.strengths().map_err(&place)?;
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            let mut worst = Worst::default();
            let mut row = json!({"action": action.id});
            let taken = press(
                &mut worst,
                (web, &strengths),
                (&action.id, None),
                [action.force, action.moment],
            );
            let [force, stiffeners] = taken.map_err(&place)?;
            row["force"] = json!(force);
            if web.stiffeners.is_some() {
                row["stiffener_force"] = json!(stiffeners);
            }
            rows.add(row, worst);
        }
        let mut piece = json!({"id": own.id});
        for (name, strength) in [
            ("yielding", strengths.yielding),
            ("crippling", strengths.crippling),
            ("buckling", strengths.buckling),
            ("flange_bending", strengths.flange),
        ] {
            if let Some(strength) = strength {
                piece[name] = json!(strength);
            }
        }
        rows.write(&mut piece);
        list.push(piece);
    }
    found.insert("web_forces".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.column_flanges {
        cancel.check()?;
        let place = within(format!("column flange {}", own.id));
        let work = own.flange().moment().map_err(&place)?.work;
        let strength = work * own.plastic().map_err(&place)?;
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            let demand = own.demand(action).map_err(&place)?;
            let compared = (demand, strength, "N·m");
            rows.compare(&action.id, "flange_bending", compared);
        }
        let mut piece = json!({"id": own.id, "strength": strength});
        rows.write(&mut piece);
        list.push(piece);
    }
    found.insert("column_flanges".into(), json!(list));
    Ok(())
}

/// Compares a force and a moment on a web with its strengths, and returns the force that counts,
/// with its sign, and the part of it that the stiffeners take, N.
///
/// With stiffeners, the web takes what it can and they take the rest, so its strengths are listed
/// and do not govern.
pub(super) fn press(
    worst: &mut Worst,
    (web, strengths): (&Web, &WebStrengths),
    (action, index): (&str, Option<usize>),
    [force, moment]: [f64; 2],
) -> Result<[f64; 2], EngineError> {
    // A moment pushes one half and pulls the other one.
    let pulls = with_moment(force, moment, web.bearing)?;
    let pushes = with_moment(-force, moment, web.bearing)?;
    let mut rest = 0.0;
    let mut sides = [(pushes, true), (pulls, false)];
    if pulls > pushes {
        sides.reverse();
    }
    // What both halves can reach goes once, with the worse of them, which comes first.
    let mut seen = Vec::new();
    for (demand, push) in sides {
        if demand <= 0.0 {
            continue;
        }
        for (name, strength) in strengths.against(push) {
            if seen.contains(&name) {
                continue;
            }
            seen.push(name);
            let compared = (demand, strength, "N");
            if web.stiffeners.is_some() {
                worst.part(action, name, index, compared);
                rest = f64::max(rest, demand - strength);
            } else {
                worst.compare(action, name, index, compared);
            }
        }
    }
    if let Some(Object(plates)) = &web.stiffeners {
        // They do not take more than what comes, unless a code sets it.
        rest = rest.max(plates.least);
        let push = pushes > 0.0;
        for (name, share, strength, unit) in plates.parts(web.thickness, push)? {
            worst.compare(action, name, index, (rest * share, strength, unit));
        }
    }
    let (most, push) = sides[0];
    let most = if most <= 0.0 {
        0.0
    } else if push {
        -most
    } else {
        most
    };
    Ok([most, rest])
}
