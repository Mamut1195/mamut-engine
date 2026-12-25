//! Compares every wall of a building in every case, and gives the worst of each pier, of each
//! story, and of the building.
use super::*;
use crate::masonry::building::{Building, Case};
use engine_design::masonry::building::{Prepared, StoryState};

pub(super) fn execute(
    input: &Building,
    options: &Options,
    sections: &Sections,
    cancel: &CancelToken,
) -> Result<Value, Failure> {
    let place = within(format!("In building {}", input.id));
    let built = input.build(options, sections).map_err(&place)?;
    let ready = built.prepare().map_err(&place)?;
    let mut states = Vec::with_capacity(input.cases.len());
    for Object(case) in &input.cases {
        let load = input.load(case).map_err(&place)?;
        states.push((case, ready.forces(&load).map_err(&place)?));
    }
    let mut governing = Worst::default();
    let mut stories = Vec::with_capacity(input.stories.len());
    for index in 0..input.stories.len() {
        let (record, worst) = story(input, &ready, &states, index, cancel, &place)?;
        if let Some((used, mut found)) = worst.0 {
            found["story"] = json!(index);
            governing.add(used, || found);
        }
        stories.push(record);
    }
    let mut record = json!({"building": input.id, "stories": stories});
    governing.write(&mut record, "governing");
    Ok(record)
}

fn story(
    input: &Building,
    ready: &Prepared<'_, '_>,
    states: &[(&Case, Vec<StoryState>)],
    index: usize,
    cancel: &CancelToken,
    place: &dyn Fn(EngineError) -> EngineError,
) -> Result<(Value, Worst), Failure> {
    let mut record = json!({"density": ready.density(index).map_err(place)?});
    let mut cases = Vec::with_capacity(states.len());
    for (case, stories) in states {
        let state = &stories[index];
        let mut entry = json!({"case": case.id, "force": state.force});
        if let Some(floor) = &state.floor {
            entry["torque"] = json!(floor.torque);
            entry["displacement"] = json!(floor.displacement);
            entry["turn"] = json!(floor.turn);
            record["center"] = json!(floor.center);
            record["torsional_stiffness"] = json!(floor.torsional_stiffness);
        }
        cases.push(entry);
    }
    let mut governing = Worst::default();
    let mut walls = Vec::with_capacity(input.stories[index].0.walls.len());
    for (i, Object(wall)) in input.stories[index].0.walls.iter().enumerate() {
        cancel.check()?;
        let sizes = ready.piers(index, i);
        let mut piers: Vec<Worst> = sizes.iter().map(|_| Worst::default()).collect();
        let mut forces = Vec::with_capacity(states.len());
        for (case, stories) in states {
            let state = &stories[index].walls[i];
            forces.push(json!({"case": case.id, "direct": state.direct,
                "torsion": state.torsion, "shear": state.shear, "moment": state.moment,
                "moment_above": state.moment_above,
                "compression": [state.compression + state.weight, state.compression]}));
            let found = ready.compare(index, i, state).map_err(place)?;
            for (pier, (found, worst)) in found.iter().zip(&mut piers).enumerate() {
                worst.add(found.utilization, || {
                    let mut record = strengths(&found.strengths, wall.reinforces(pier));
                    record["from"] = json!(case.id);
                    record["length"] = json!(sizes[pier].0);
                    record["between"] = json!(sizes[pier].1);
                    record["shear"] = json!(found.shear);
                    record["compression"] = json!(found.compression);
                    record["moments"] = json!(found.moments);
                    record["mode"] = json!(mode_name(found.mode));
                    write_share(&mut record, found.utilization);
                    record
                });
                governing.add(found.utilization, || {
                    let mut record = json!({"wall": wall.id, "pier": pier, "from": case.id,
                        "mode": mode_name(found.mode)});
                    write_share(&mut record, found.utilization);
                    record
                });
            }
        }
        let piers = piers.into_iter().filter_map(|worst| Some(worst.0?.1));
        walls.push(
            json!({"wall": wall.id, "stiffness": ready.stiffness(index, i),
            "forces": forces, "piers": piers.collect::<Vec<_>>()}),
        );
    }
    record["cases"] = json!(cases);
    record["walls"] = json!(walls);
    if let Some((_, worst)) = &governing.0 {
        record["governing"] = worst.clone();
    }
    Ok((record, governing))
}
