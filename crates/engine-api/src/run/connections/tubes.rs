//! Faces of tubes with a branch, and joints of two branches with a gap.
use super::*;
use crate::connections::{TubeFace, TubeJoint};
use engine_core::math;

pub(super) fn face(own: &TubeFace, every: bool) -> Result<Value, EngineError> {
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
    let around = own.around()?;
    let branch = own.branch_strength()?;
    if let Some(branch) = branch {
        piece["branch"] = json!(branch);
    }
    let walls = match &own.side_walls {
        Some(Object(web)) => Some((web, web.strengths()?)),
        None => None,
    };
    let mut rows = Rows::new(every);
    for Object(action) in &own.actions {
        let id = action.id.as_str();
        let mut row = json!({"action": id});
        let mut left = 1.0;
        if let Some(Object(chord)) = &own.chord {
            left = chord.factor(action.chord_stress, own.relative_width())?;
            row["chord_factor"] = json!(left);
        }
        let used = strength.used(action.force, action.moments)? / left;
        let mut worst = Worst::default();
        worst.add(used, || limit(id, "plate", None, used));
        let [along, across] = action.moments.map(f64::abs);
        for (name, demand, strength, unit) in [
            ("plate_force", action.force.abs(), Some(strength.force), "N"),
            ("plate_moment_along", along, strength.moment_along, "N·m"),
            ("plate_moment_across", across, strength.moment_across, "N·m"),
        ] {
            if let Some(strength) = strength {
                worst.part(id, name, None, (demand, strength * left, unit));
            }
        }
        if let Some((around, strength)) = &around {
            let peak = around.peak(action.force, action.moments)?;
            worst.compare(id, "punching", None, (peak, *strength, "N/m"));
        }
        if let Some(branch) = branch {
            worst.compare(id, "branch", None, (action.force.abs(), branch, "N"));
        }
        if let Some((web, strengths)) = &walls {
            let load = [action.force, action.moments[0]];
            forces::press(&mut worst, (web, strengths), (id, None), load)?;
        }
        rows.add(row, worst);
    }
    rows.write(&mut piece);
    Ok(piece)
}

pub(super) fn joint(own: &TubeJoint, every: bool) -> Result<Value, EngineError> {
    let joined = own.joined()?;
    let fitted = own.fitted(&joined)?;
    let around = own.around(&joined)?;
    let walls = own.walls()?;
    let mut rows = Rows::new(every);
    for Object(action) in &own.actions {
        let id = action.id.as_str();
        let both = [0, 1].map(|i| math::sin_cos(joined.angles[i]));
        let normal = [0, 1].map(|i| action.forces[i] * both[i].0);
        let along = action.forces[0] * both[0].1 + action.forces[1] * both[1].1;
        let mut row = json!({"action": id, "normal": normal,
            "out_of_balance": normal[0] + normal[1], "along": along});
        let mut left = 1.0;
        if let Some(Object(chord)) = &own.chord {
            left = chord.factor(action.chord_stress, joined.width)?;
            row["chord_factor"] = json!(left);
        }
        let mut worst = Worst::default();
        if let Some(strength) = fitted {
            for (i, force) in normal.iter().enumerate() {
                let compared = (force.abs(), strength * left, "N");
                worst.compare(id, "plate", Some(i), compared);
            }
        } else if let Some(factor) = joined.face.load_factor(normal, joined.plastic)? {
            let used = 1.0 / (factor * left);
            worst.add(used, || limit(id, "plate", None, used));
        }
        if let Some((around, strength)) = &around {
            for (i, around) in around.iter().enumerate() {
                let peak = around.peak(normal[i], [0.0; 2])?;
                worst.compare(id, "punching", Some(i), (peak, *strength, "N/m"));
            }
        }
        for (i, strength) in walls.iter().enumerate() {
            if let Some(strength) = strength {
                let compared = (action.forces[i].abs(), *strength, "N");
                worst.compare(id, "branch", Some(i), compared);
            }
        }
        if let Some(Object(shear)) = &own.gap_shear {
            let most = normal[0].abs().max(normal[1].abs());
            let compared = (most, shear.area * shear.stress, "N");
            worst.compare(id, "gap_shear", None, compared);
        }
        rows.add(row, worst);
    }
    let mut piece = json!({"id": own.id});
    rows.write(&mut piece);
    Ok(piece)
}
