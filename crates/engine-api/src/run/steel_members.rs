//! Runs `steelMembers`: the properties of the profiles, and each member against its loads.
use super::steel::{profiles, Comparer, Item, Load, Place};
use super::*;
use crate::analysis_input::Analysis;
use crate::input::Object;
use crate::steel_members::{LoadInput, MemberInput};
use engine_design::member::Piece;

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
    let Some(Analysis::SteelMembers {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent steel dispatch.").into());
    };
    let library = options.library()?;
    let mut comparer = Comparer::new(&library);
    let mut found = Vec::with_capacity(options.members.len());
    for Object(member) in &options.members {
        let records = comparer.group(&member.asked(), &[item(member)], cancel)?;
        for mut record in records {
            record["id"] = json!(member.id);
            found.push(record);
        }
    }
    step(cancel, progress, "steelMembers", total - 1, total)?;
    document["steel_profiles"] = profiles(&library);
    document["steel_members"] = json!(found);
    Ok(())
}

fn item(member: &MemberInput) -> Item<'_> {
    Item {
        name: format!("member {}", member.id),
        length: member.length,
        loads: member
            .loads
            .iter()
            .map(|input| load(&input.0, member.length))
            .collect(),
    }
}

/// Forces of the points, with straight lines between them in the diagrams.
fn load(input: &LoadInput, length: f64) -> Load<'_> {
    let places: Vec<_> = input
        .points
        .iter()
        .map(|Object(point)| {
            let [axial, vy, vz, torsion, my, mz] = point.force;
            Place {
                position: point.position,
                rows: vec![[axial, my, mz]],
                shear: [vy, vz, torsion],
            }
        })
        .collect();
    let line = |from: (f64, f64), to: (f64, f64)| Piece {
        from: from.0 * length,
        to: to.0 * length,
        values: [from.1, (from.1 + to.1) / 2.0, to.1],
    };
    let diagram = |k: usize| {
        let at = |p: &Place| (p.position, p.rows[0][k]);
        match &places[..] {
            [alone] => vec![line((0.0, at(alone).1), (1.0, at(alone).1))],
            _ => places
                .windows(2)
                .filter(|pair| pair[1].position > pair[0].position)
                .map(|pair| line(at(&pair[0]), at(&pair[1])))
                .collect(),
        }
    };
    let diagrams = Some([diagram(1), diagram(2)]);
    Load {
        from: &input.id,
        side: None,
        places,
        diagrams,
    }
}
