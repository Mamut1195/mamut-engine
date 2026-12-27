//! Faces of tubes with a branch, and joints of several branches.
use super::*;
use crate::connections::{Overlapped, RoundJoint, TubeFace, TubeJoint};
use engine_connections::round_tube::{interaction, mean_radius, Ring};
use engine_connections::yield_line::plastic_moment;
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

/// Two branches of which one lands in part on the other.
fn overlapped(own: &TubeJoint, found: &Overlapped, every: bool) -> Result<Value, EngineError> {
    let mut rows = Rows::new(every);
    for Object(action) in &own.actions {
        let id = action.id.as_str();
        let both = found.joint.branches.map(|b| math::sin_cos(b.angle));
        let normal = [0, 1].map(|i| action.forces[i] * both[i].0);
        let along = action.forces[0] * both[0].1 + action.forces[1] * both[1].1;
        let [out_of_balance, moment] = found.joint.on_face(action.forces)?;
        let row = json!({"action": id, "normal": normal, "out_of_balance": out_of_balance,
            "along": along, "face_moment": moment});
        let mut worst = Worst::default();
        for (i, strength) in found.strengths.iter().enumerate() {
            let compared = (action.forces[i].abs(), *strength, "N");
            worst.compare(id, "branch", Some(i), compared);
        }
        if let Some(strength) = found.seam {
            worst.compare(id, "seam", None, (along.abs(), strength, "N"));
        }
        rows.add(row, worst);
    }
    let mut piece = json!({"id": own.id, "overlap": found.joint.ratio(),
        "foot": found.joint.foot()});
    rows.write(&mut piece);
    Ok(piece)
}

pub(super) fn joint(own: &TubeJoint, every: bool) -> Result<Value, EngineError> {
    if let Some(found) = own.overlapped()? {
        return overlapped(own, &found, every);
    }
    let joined = own.joined()?;
    let fitted = own.fitted(&joined)?;
    let turning = own.turning(&joined)?;
    let around = own.around(&joined)?;
    let walls = own.walls()?;
    // What the face resists of each branch without the other, only to list it.
    let mut alone = [None; 2];
    if every && fitted.is_none() {
        for (i, strength) in alone.iter_mut().enumerate() {
            let mut force = [0.0; 2];
            force[i] = 1.0;
            *strength = joined.face.load_factor(force, joined.plastic)?;
        }
    }
    let mut rows = Rows::new(every);
    for Object(action) in &own.actions {
        let id = action.id.as_str();
        let both = [0, 1].map(|i| math::sin_cos(joined.angles[i]));
        let normal = [0, 1].map(|i| action.forces[i] * both[i].0);
        let along = action.forces[0] * both[0].1 + action.forces[1] * both[1].1;
        let moments = [0, 1].map(|i| action.on_face(i, joined.angles[i]));
        let turns = moments.map(|m| m != [0.0; 2]);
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
        } else {
            let factor = joined.face.load_factor(normal, joined.plastic)?;
            let force = factor.map(|factor| 1.0 / (factor * left));
            // The plastic limit is convex, so the sum of the parts is safe.
            let mut turned = 0.0;
            if let Some(strengths) = &turning {
                for (strength, moments) in strengths.iter().zip(moments) {
                    turned += strength.used(0.0, moments)? / left;
                }
            }
            if force.is_some() || turned > 0.0 {
                let used = force.unwrap_or(0.0) + turned;
                worst.add(used, || limit(id, "plate", None, used));
            }
            for (i, strength) in alone.iter().enumerate().filter(|(i, _)| normal[*i] != 0.0) {
                if let Some(strength) = strength {
                    let compared = (normal[i].abs(), strength * left, "N");
                    worst.part(id, "plate_branch", Some(i), compared);
                }
            }
            if let (Some(strengths), true) = (&turning, turns != [false; 2]) {
                if let Some(used) = force {
                    worst.part(id, "plate_force", None, (used, 1.0, "1"));
                }
                for (i, strength) in strengths.iter().enumerate().filter(|(i, _)| turns[*i]) {
                    let [along, across] = moments[i].map(f64::abs);
                    for (name, demand, strength) in [
                        ("plate_moment_along", along, strength.moment_along),
                        ("plate_moment_across", across, strength.moment_across),
                    ] {
                        if let Some(strength) = strength {
                            worst.part(id, name, Some(i), (demand, strength * left, "N·m"));
                        }
                    }
                }
            }
        }
        if let Some((around, strength)) = &around {
            for (i, around) in around.iter().enumerate() {
                let peak = around.peak(normal[i], moments[i])?;
                worst.compare(id, "punching", Some(i), (peak, *strength, "N/m"));
            }
        }
        for (i, strength) in walls.iter().enumerate() {
            if let Some(strength) = strength {
                let force = action.forces[i].abs();
                let bent = own.bent(i, action.moments[i])?;
                let compared = match bent {
                    // The axial force goes in N/m too, over the walls that work.
                    Some([bent, wall]) => (force / strength * wall + bent, wall, "N/m"),
                    None => (force, *strength, "N"),
                };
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

pub(super) fn round(own: &RoundJoint, every: bool) -> Result<Value, EngineError> {
    let branches = own.branches();
    let chord = own.chord();
    let plastic = plastic_moment(own.thickness, own.stress)?;
    let mut fits = Vec::new();
    for i in 0..branches.len() {
        fits.push(own.fitted(i)?);
    }
    let mut rows = Rows::new(every);
    for Object(action) in &own.actions {
        let id = action.id.as_str();
        let loads: Vec<_> = branches
            .iter()
            .enumerate()
            .map(|(i, b)| action.on_chord(i, b.angle))
            .collect();
        let normal: Vec<f64> = loads.iter().map(|(normal, _)| *normal).collect();
        let parts = branches.iter().zip(&action.forces);
        let along: f64 = parts.map(|(b, f)| f * math::cos(b.angle)).sum();
        let mut row = json!({"action": id, "normal": normal, "along": along});
        let left = own.left(action)?;
        let least = left
            .as_ref()
            .map(|left| left.iter().copied().fold(1.0, f64::min));
        if let Some(least) = least {
            row["chord_factor"] = json!(least);
        }
        let mut worst = Worst::default();
        if let Some(Object(ring)) = &own.ring {
            let mut around = Vec::new();
            for (branch, (normal, moments)) in branches.iter().zip(&loads) {
                around.extend(branch.saddles(chord, *normal, moments[1])?);
            }
            let bent = Ring {
                radius: mean_radius(chord)?,
                loads: around,
            };
            let demand = bent.least_moment()? / ring.length;
            let strength = plastic * least.unwrap_or(1.0);
            worst.compare(id, "ring", None, (demand, strength, "N·m/m"));
        }
        for (i, (branch, (normal, moments))) in branches.iter().zip(&loads).enumerate() {
            if let (Some(strengths), Some(Object(fit))) = (&fits[i], &own.branches[i].0.fit) {
                let left = left.as_ref().map_or(1.0, |left| left[i]);
                // The fits give all three over the sine of the angle.
                let demands = [
                    normal.abs(),
                    moments[0].abs() * math::sin(branch.angle),
                    moments[1].abs(),
                ];
                let mut shares = [0.0; 3];
                for ((share, demand), strength) in shares.iter_mut().zip(demands).zip(strengths) {
                    *share = strength.map_or(0.0, |s| demand / (s * left));
                }
                let used = interaction(shares, fit.exponents)?;
                worst.add(used, || limit(id, "chord_fit", Some(i), used));
                for ((name, unit), (demand, strength)) in [
                    ("chord_fit_axial", "N"),
                    ("chord_fit_in_plane", "N·m"),
                    ("chord_fit_out_of_plane", "N·m"),
                ]
                .into_iter()
                .zip(demands.into_iter().zip(strengths))
                {
                    if let Some(strength) = strength {
                        worst.part(id, name, Some(i), (demand, strength * left, unit));
                    }
                }
            }
            if let Some(Object(punching)) = &own.punching {
                let peak = branch.peak(*normal, *moments)?;
                let strength = punching.stress * own.thickness;
                worst.compare(id, "punching", Some(i), (peak, strength, "N/m"));
            }
        }
        rows.add(row, worst);
    }
    let mut piece = json!({"id": own.id});
    rows.write(&mut piece);
    Ok(piece)
}
