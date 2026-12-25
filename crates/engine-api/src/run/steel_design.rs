//! Compares the members of `steel_design` with the forces of the finished analysis.
use super::concrete_members::{
    forces::{diagram, forces, Bar, Forces},
    length,
};
use super::steel::{profiles, Comparer, Item, Load, Place};
use super::*;
use crate::input::Object;
use crate::steel_design::{Check, Options};

/// Adds `steel_profiles` and `steel_members` to a document with the results.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<(), Failure> {
    let library = options.library()?;
    let mut comparer = Comparer::new(&library);
    let mut found = Vec::new();
    for Object(check) in &options.members {
        let mut items = Vec::with_capacity(check.members.len());
        for &id in &check.members {
            cancel.check()?;
            items.push(item(e, check, id, document)?);
        }
        let records = comparer.group(&check.asked(), &items, cancel)?;
        for (mut record, id) in records.into_iter().zip(&check.members) {
            record["member"] = json!(id);
            found.push(record);
        }
    }
    document["steel_profiles"] = profiles(&library);
    document["steel_members"] = json!(found);
    Ok(())
}

/// A member with its forces in every case and combination of its check.
fn item<'a>(
    e: &input::Execution,
    check: &'a Check,
    id: u32,
    document: &Value,
) -> Result<Item<'a>, Failure> {
    let index = e.model.members.iter().position(|m| m.id.0 == id);
    let index =
        index.ok_or_else(|| EngineError::new("ENG-E-0012", "Validation missed a member."))?;
    let bar = Bar::Member(id, index);
    let length = length(e, bar)?;
    let mut loads = Vec::with_capacity(check.strength.len());
    for name in &check.strength {
        let all = forces(document, name, bar)?;
        if all.is_empty() {
            let message = format!("steel_design: {name} has no forces of {bar}.");
            return Err(EngineError::new("ENG-E-0010", message).into());
        }
        // Both extremes of a spectrum go one after the other, and do not act at once.
        for extreme in all.chunk_by(|a, b| a.side == b.side) {
            loads.push(load(extreme, length));
        }
    }
    Ok(Item {
        name: bar.to_string(),
        length,
        loads,
    })
}

fn load<'a>(found: &[Forces<'a>], length: f64) -> Load<'a> {
    let side = found[0].side;
    let place = |f: &Forces<'_>| Place {
        position: f.position,
        rows: f.bending.clone(),
        // The shear of a spectrum can come with any of its rows.
        shear: if side.is_some() {
            f.largest
        } else {
            [f.shear[0], f.shear[1], f.torsion]
        },
    };
    let diagrams = side
        .is_none()
        .then(|| [0, 1].map(|axis| diagram(found, axis, length).0));
    Load {
        from: found[0].from,
        side,
        places: found.iter().map(place).collect(),
        diagrams,
    }
}
