//! Sections and bars with holes.
use super::*;
use crate::connections::{Checked, Distribution, Resisted, Sized};
use engine_connections::shares::{combined, EndForces};

pub(super) fn execute(
    options: &Options,
    found: &mut Map<String, Value>,
    cancel: &CancelToken,
) -> Result<(), Failure> {
    let mut list = Vec::new();
    for Object(own) in &options.sections {
        cancel.check()?;
        let place = within(format!("section {}", own.id));
        let checked = own.checked().map_err(&place)?;
        let mut piece = json!({"id": own.id});
        let whole = checked.whole().map_err(&place)?;
        piece["gross"] = properties(&whole);
        if let Some(net) = checked.net().map_err(&place)? {
            piece["net"] = properties(&net);
        }
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            let place = |error| place(within(format!("action {}", action.id))(error));
            let forces = own.forces(action);
            let height = own.height.unwrap_or(whole.0.centroid);
            let mut worst = Worst::default();
            let to = (action.id.as_str(), None);
            compare(&mut worst, &checked, to, &forces, height, rows.every).map_err(place)?;
            let row = json!({"action": action.id, "axial": forces.axial,
                "shear": forces.shear, "moment": forces.moment});
            rows.add(row, worst);
        }
        rows.write(&mut piece);
        list.push(piece);
    }
    found.insert("sections".into(), json!(list));
    let mut list = Vec::new();
    for Object(own) in &options.ties {
        cancel.check()?;
        let strength = own.strength().map_err(within(format!("tie {}", own.id)))?;
        let mut piece = json!({"id": own.id, "area": strength.area,
            "net_area": strength.net_area, "lag": strength.lag});
        if let Some(buckling) = &strength.buckling {
            piece["buckling"] = buckled(buckling);
        }
        let mut rows = Rows::new(options.all_limits);
        for Object(action) in &own.actions {
            let mut worst = Worst::default();
            let force = action.force.abs();
            if let Some(stress) = own.stress {
                let compared = (force, stress * strength.area, "N");
                worst.compare(&action.id, "gross_section", None, compared);
            }
            if action.force < 0.0 {
                if let Some(buckling) = &strength.buckling {
                    let compared = (force, buckling.strength, "N");
                    worst.compare(&action.id, "buckling", None, compared);
                }
            } else if let Some(stress) = own.net_stress {
                let compared = (force, stress * strength.lag * strength.net_area, "N");
                worst.compare(&action.id, "net_section", None, compared);
            }
            rows.add(json!({"action": action.id}), worst);
        }
        rows.write(&mut piece);
        list.push(piece);
    }
    found.insert("ties".into(), json!(list));
    Ok(())
}

fn properties((section, shear): &Sized) -> Value {
    json!({"area": section.area, "shear_area": shear, "centroid": section.centroid,
        "inertia": section.inertia, "plastic_modulus": section.plastic})
}

pub(super) fn buckled(found: &engine_design::steel::MemberStrength) -> Value {
    json!({"slenderness": found.slenderness, "reduction": found.reduction,
        "strength": found.strength})
}

/// Names of a limit of several stresses and of its parts.
type Names = [&'static str; 3];

/// Compares the forces of a section with its whole area, its net one, and its buckling. `every`
/// also finds what each stress uses of the buckling without the other.
pub(super) fn compare(
    worst: &mut Worst,
    checked: &Checked<'_>,
    (action, index): (&str, Option<usize>),
    forces: &EndForces,
    height: f64,
    every: bool,
) -> Result<(), EngineError> {
    if let Some(gross) = &checked.gross {
        let names = ["section", "section_normal", "section_shear"];
        stresses(
            worst,
            names,
            (action, index),
            &checked.whole()?,
            gross,
            (forces, height),
        )?;
    }
    if let (Some(net), Some(section)) = (checked.net, checked.net()?) {
        let names = ["net_section", "net_section_normal", "net_section_shear"];
        let resisted = net.resisted();
        stresses(
            worst,
            names,
            (action, index),
            &section,
            &resisted,
            (forces, height),
        )?;
    }
    if let Some(buckling) = checked.buckling(forces, height)? {
        let used = 1.0 / buckling.strength;
        worst.add(used, || limit(action, "buckling", index, used));
        if every {
            let names = ["buckling_normal", "buckling_shear"];
            let parts = checked.buckling_parts(forces, height)?;
            for (name, part) in names.into_iter().zip(parts) {
                if let Some([stress, strength]) = part {
                    worst.part(action, name, index, (stress, strength, "Pa"));
                }
            }
        }
    }
    Ok(())
}

/// Compares the normal stress of some forces at a height, and their mean shear stress.
pub(super) fn stresses(
    worst: &mut Worst,
    [name, normal, tangent]: Names,
    (action, index): (&str, Option<usize>),
    (section, shear_area): &Sized,
    resisted: &Resisted,
    (forces, height): (&EndForces, f64),
) -> Result<(), EngineError> {
    let stress = match resisted.distribution {
        Distribution::Elastic => {
            let [top, bottom] = section.edges(forces, height)?.map(f64::abs);
            top.max(bottom)
        }
        Distribution::Plastic => section.plastic_stress(forces, height)?,
    };
    let shear = forces.shear.abs() / shear_area;
    let shares = [
        stress / resisted.normal_stress,
        shear / resisted.shear_stress,
    ];
    let used = combined(&shares, resisted.interaction)?;
    worst.add(used, || limit(action, name, index, used));
    worst.part(
        action,
        normal,
        index,
        (stress, resisted.normal_stress, "Pa"),
    );
    worst.part(action, tangent, index, (shear, resisted.shear_stress, "Pa"));
    Ok(())
}
