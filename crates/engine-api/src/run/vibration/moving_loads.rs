//! `movingLoads`: trains of forces along a line of members, static and dynamic.
use super::super::advanced::{
    added_modes, invalid, mass_kind, prepare_mass, reject_combinations, rows,
};
use super::*;
use crate::vibration::modal_damping;
use crate::vibration::moving_loads::{cases as names, Place};
use engine_analysis::dynamics::modes::ModeOptions;
use engine_analysis::dynamics::moving::{CrossingOptions, LoadPath, PathVibration};

/// For each crossing, the cases `ID:maximum` and `ID:minimum` have the extremes of each
/// value, and `ID:CONTROL:maximum` and `ID:CONTROL:minimum`, all the values when that control
/// has its extremes. `moving_loads` has the rest.
pub(crate) fn execute(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution,
        members,
        shells,
        cuts,
        contributions,
        system,
        cancel,
        progress,
        document,
        total,
        ..
    } = context;
    reject_combinations(execution)?;
    let Analysis::MovingLoads { options: Object(o) } = &execution.analyses[0] else {
        return Err(invalid("Inconsistent analysis adapter"));
    };
    let site = Site {
        execution,
        members,
        shells,
        cuts,
        contributions,
        cancel,
    };
    let constant = super::super::static_state::terms(execution, &o.static_loads)?;
    let source = o.mass_source.as_ref().map(|s| &s.0);
    prepare_mass(execution, members, contributions, system, source, document)?;
    cancel.check()?;
    let vibration = match &o.dynamic {
        None => None,
        Some(Object(d)) => Some(PathVibration {
            modes: ModeOptions {
                count: d.mode_count,
                mass_kind: mass_kind(&d.mass_kind)?,
            },
            damping: modal_damping(d.damping, d.mode_damping.as_ref(), d.rayleigh.as_ref())?,
        }),
    };
    let line: Vec<_> = o.line.iter().map(|id| MemberId(*id)).collect();
    let mut path =
        site.recover(|model| LoadPath::new(system, model.members, &line, o.direction, o.spacing))?;
    for Object(control) in &o.controls {
        if let Place::Section(member, x, _) = control.place()? {
            path.read_at(MemberId(member), x);
        }
    }
    for member in site.members {
        for &place in member.stations.iter().flatten() {
            path.read_at(member.id, place);
        }
    }
    let state = site.state_at(system, constant, &path.stations())?;
    let mut check = || check_cancel(cancel);
    let path = site.recover(|model| {
        path.influence(
            system,
            model,
            state.as_ref(),
            vibration.as_ref(),
            &mut check,
        )
    })?;
    let periods = path.periods();
    if let Some(Object(d)) = &o.dynamic {
        added_modes(document, d.mode_count, periods.len())?;
    }
    step(cancel, progress, "movingLoads", 4, total)?;

    let mut places = Vec::with_capacity(o.controls.len());
    let mut influence = Vec::with_capacity(o.controls.len());
    for Object(control) in &o.controls {
        let place = control.place()?;
        let (line, k) = match place {
            Place::Section(member, x, k) => (path.section_lines(MemberId(member), x)?, k),
            Place::Node(node, k) => (path.displacement_lines(NodeId(node))?, k),
        };
        let values: Vec<_> = line.iter().map(|v| v[k]).collect();
        influence.push(
            json!({"control": control.id, "component": place.component(),
            "values": values}),
        );
        places.push((&control.id, place));
    }
    let mut cases = vec![];
    let mut crossings = Vec::with_capacity(o.crossings.len());
    for Object(crossing) in &o.crossings {
        cancel.check()?;
        let axles = o.axles(&crossing.train)?;
        let mut found = json!({"id": crossing.id});
        // The place of the first force at a step.
        let fronts: Vec<f64>;
        let train;
        let moved;
        let mut history = None;
        let response;
        if let (Some(speed), Some(Object(d))) = (crossing.speed, &o.dynamic) {
            let options = CrossingOptions {
                speed,
                time_step: d.time_step,
                tail: d.tail,
            };
            moved = site.done(path.cross(&axles, &options, &mut check))?;
            response = path.response(&moved)?;
            history = Some(&moved);
            let along = (0..response.steps()).map(|i| i as f64 * d.time_step * speed);
            fronts = along.collect();
            found["speed"] = json!(speed);
            found["time_step"] = json!(d.time_step);
        } else {
            train = path.train(&axles)?;
            response = train.responses();
            fronts = train.fronts.clone();
        }
        let extremes = site.done(response.extremes(&mut check))?;
        for (name, mut case) in names(&crossing.id, None).into_iter().zip(extremes) {
            case.case = CaseRef(name);
            cases.push(case_json(&case));
        }
        let mut controls = Vec::with_capacity(places.len());
        for (id, place) in &places {
            let (values, k) = match *place {
                Place::Section(member, x, k) => (response.section_forces(MemberId(member), x)?, k),
                Place::Node(node, k) => (response.displacements(NodeId(node))?, k),
            };
            let mut entry = json!({"control": id});
            let sides = [("maximum", 1.0), ("minimum", -1.0)];
            for ((name, sign), case) in sides.into_iter().zip(names(&crossing.id, Some(id))) {
                let mut step = 0;
                for (i, value) in values.iter().enumerate() {
                    if sign * value[k] > sign * values[step][k] {
                        step = i;
                    }
                }
                cases.push(case_json(&response.at(&case, step)?));
                entry[name] =
                    json!({"case": case, "value": values[step][k], "front": fronts[step]});
            }
            controls.push(entry);
        }
        let mut nodes = Vec::with_capacity(o.history_nodes.len());
        for id in &o.history_nodes {
            cancel.check()?;
            let node = NodeId(*id);
            let displacements = rows(response.displacements(node)?);
            let mut entry = with_arrays(json!({"id": id}), [("displacements", displacements)]);
            if let Some(history) = history {
                entry["velocities"] = Value::Array(rows(history.velocities(system, node)?));
                entry["accelerations"] = Value::Array(rows(history.accelerations(system, node)?));
            } else {
                entry["accelerations"] = json!([]);
            }
            nodes.push(entry);
        }
        found["fronts"] = json!(fronts);
        crossings.push(with_arrays(
            found,
            [("controls", controls), ("nodes", nodes)],
        ));
    }
    document["cases"] = Value::Array(cases);
    document["moving_loads"] = with_arrays(
        json!({"positions": path.positions(), "periods": periods}),
        [("influence", influence), ("crossings", crossings)],
    );
    step(cancel, progress, "recovery", 5, total)
}
