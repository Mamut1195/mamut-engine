//! Hinges of beams, and columns against beams.
use super::*;
use engine_connections::plastic_hinge::HingeForces;

pub(super) fn execute(
    options: &Options,
    found: &mut Map<String, Value>,
    cancel: &CancelToken,
) -> Result<(), Failure> {
    let mut list = Vec::new();
    for Object(own) in &options.beam_hinges {
        cancel.check()?;
        let place = within(format!("beam hinge {}", own.id));
        let [modulus, moment] = own.hinge.0.moment().map_err(&place)?;
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            let both = own.forces(action).map_err(&place)?;
            let mut worst = Worst::default();
            for (i, side) in both.iter().enumerate() {
                if let Some(strength) = own.face_strength {
                    let compared = (side.face_moment.abs(), strength, "N·m");
                    worst.compare(&action.id, "face_moment", Some(i), compared);
                }
                if let Some(strength) = own.shear_strength {
                    let most = side.shear.abs().max(side.face_shear.abs());
                    worst.compare(&action.id, "beam_shear", Some(i), (most, strength, "N"));
                }
            }
            let row = json!({"action": action.id, "with_gravity": side(&both[0]),
                "against_gravity": side(&both[1])});
            rows.add(row, worst);
        }
        let mut piece = json!({"id": own.id, "modulus": modulus, "moment": moment});
        rows.write(&mut piece);
        list.push(piece);
    }
    found.insert("beam_hinges".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.column_beams {
        let place = within(format!("column and beam {}", own.id));
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            let columns = own.strength(action).map_err(&place)?;
            let beams = own.demand(options, action).map_err(&place)?;
            let mut worst = Worst::default();
            let compared = (own.ratio * beams, columns, "N·m");
            worst.compare(&action.id, "column_beam", None, compared);
            let mut row = json!({"action": action.id, "columns": columns, "beams": beams});
            if beams > 0.0 {
                row["ratio"] = json!(columns / beams);
            }
            rows.add(row, worst);
        }
        let mut piece = json!({"id": own.id});
        rows.write(&mut piece);
        list.push(piece);
    }
    found.insert("column_beams".into(), json!(list));
    Ok(())
}

fn side(at: &HingeForces) -> Value {
    json!({"shear": at.shear, "face_shear": at.face_shear, "face_moment": at.face_moment,
        "axis_moment": at.axis_moment})
}
