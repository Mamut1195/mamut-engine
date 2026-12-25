//! `footfall`: accelerations of floors, footbridges, and stairs by people.
use super::super::advanced::{added_modes, invalid, mass_kind, prepare_mass, reject_combinations};
use super::*;
use crate::vibration::modal_damping;
use engine_analysis::dynamics::footfall::{Footfall, FootfallOptions, StepHarmonic, Walk};
use engine_analysis::dynamics::modes::ModeOptions;

/// No case: `footfall` has the vibration of the requested nodes at each pace, and the worst.
pub(crate) fn execute(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution,
        members,
        contributions,
        system,
        cancel,
        progress,
        document,
        total,
        ..
    } = context;
    reject_combinations(execution)?;
    let Analysis::Footfall { options: Object(o) } = &execution.analyses[0] else {
        return Err(invalid("Inconsistent analysis adapter"));
    };
    let source = o.mass_source.as_ref().map(|s| &s.0);
    prepare_mass(execution, members, contributions, system, source, document)?;
    cancel.check()?;
    let harmonics = o.harmonics.iter().map(|Object(h)| StepHarmonic {
        multiple: h.multiple,
        coefficient: h.coefficient,
        phase: h.phase,
    });
    let options = FootfallOptions {
        modes: ModeOptions {
            count: o.mode_count,
            mass_kind: mass_kind(&o.mass_kind)?,
        },
        damping: modal_damping(o.damping, o.mode_damping.as_ref(), o.rayleigh.as_ref())?,
        weight: CaseRef(o.weight.0.case.clone()),
        scale: o.weight.0.factor,
        harmonics: harmonics.collect(),
        walk: o.walk.as_ref().map(|Object(w)| Walk {
            duration: w.duration,
            window: w.window,
        }),
    };
    let mut check = || check_cancel(cancel);
    let floor = Footfall::new(system, &options, &mut check);
    cancel.check()?;
    let floor = floor?;
    let frequencies = floor.frequencies();
    added_modes(document, o.mode_count, frequencies.len())?;
    step(cancel, progress, "footfall", 4, total)?;

    let blow = o.impulse.as_ref().map(|i| i.0.table()).transpose()?;
    let mut nodes = Vec::with_capacity(o.history_nodes.len());
    let mut worst = (0.0, Value::Null);
    for id in &o.history_nodes {
        let node = NodeId(*id);
        let found = floor.accelerations(system, node, &o.paces, &mut check);
        cancel.check()?;
        let mut paces = Vec::with_capacity(o.paces.len());
        for response in found? {
            // The walk from rest is the one that happens, if it is asked for.
            let rms = response.from_rest.map_or(response.rms, |[_, rms]| rms);
            for (dof, rms) in ["Ux", "Uy", "Uz"].into_iter().zip(rms) {
                if rms > worst.0 {
                    let place = json!({"node": id, "dof": dof, "pace": response.pace, "rms": rms});
                    worst = (rms, place);
                }
            }
            let mut pace = json!({"pace": response.pace, "rms": response.rms,
                "peak": response.peak});
            pace["harmonics"] = waves(&response.harmonics);
            if let Some([peak, rms]) = response.from_rest {
                pace["from_rest"] = json!({"peak": peak, "rms": rms});
            }
            paces.push(pace);
        }
        let mut entry = with_arrays(json!({"id": id}), [("paces", paces)]);
        if let (Some(table), Some(Object(impulse))) = (&blow, &o.impulse) {
            let found = floor.impulse(system, node, table, impulse.duration)?;
            entry["impulse"] = json!({"peak": found.peak, "rms": found.rms});
        }
        nodes.push(entry);
    }
    document["footfall"] = with_arrays(
        json!({"natural_frequencies": frequencies, "worst": worst.1}),
        [("nodes", nodes)],
    );
    step(cancel, progress, "recovery", 5, total)
}
