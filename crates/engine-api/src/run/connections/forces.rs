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
            let compared = (action.moment, strength, "N·m");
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
    let mut sides = Vec::with_capacity(2);
    for (demand, push) in [(pushes, true), (pulls, false)] {
        if demand <= 0.0 {
            continue;
        }
        sides.push((demand, push));
        for (name, strength) in strengths.against(push) {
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
    let most = sides
        .iter()
        .fold([0.0; 2], |most: [f64; 2], (demand, push)| {
            if *demand > most[0].abs() {
                [if *push { -demand } else { *demand }, 0.0]
            } else {
                most
            }
        });
    Ok([most[0], rest])
}
