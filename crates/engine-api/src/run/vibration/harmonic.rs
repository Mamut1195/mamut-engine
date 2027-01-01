//! `harmonic`: steady vibration at one frequency or many.
use super::super::advanced::{added_modes, invalid, mass_kind, prepare_mass, reject_combinations};
use super::*;
use crate::vibration::harmonic::undamped;
use crate::vibration::{modal_damping, mode_count};
use engine_analysis::dynamics::damping::ModalDamping;
use engine_analysis::dynamics::harmonic::{
    HarmonicDirect, HarmonicDirectOptions, HarmonicModal, HarmonicModalOptions,
};
use engine_analysis::dynamics::modes::ModeOptions;
use std::f64::consts::PI;

/// The cases `maximum` and `minimum` have the static loads with the greatest amplitude of
/// each value over the frequencies; `peakN` and `oppositeN`, the two ends of the cycle with
/// the greatest force on the ground along a global axis. `harmonic` has the rest.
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
    let Analysis::Harmonic { options: Object(o) } = &execution.analyses[0] else {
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
    let kind = mass_kind(&o.mass_kind)?;
    let constant = super::super::static_state::terms(execution, &o.static_loads)?;
    let source = o.mass_source.as_ref().map(|s| &s.0);
    prepare_mass(execution, members, contributions, system, source, document)?;
    cancel.check()?;

    let loads = o.loads(execution)?;
    let mut check = || check_cancel(cancel);
    let sweep = match &o.direct {
        None => {
            let damping = if undamped(o) {
                ModalDamping::Uniform(0.0)
            } else {
                modal_damping(o.damping, o.mode_damping.as_ref(), o.rayleigh.as_ref())?
            };
            let options = HarmonicModalOptions {
                modes: ModeOptions {
                    count: mode_count(o.mode_count)?,
                    mass_kind: kind,
                },
                damping,
                loss_factor: o.loss_factor,
            };
            let found =
                HarmonicModal::run_with_check(system, &loads, &o.frequencies, &options, &mut check);
            let found = site.done(found)?;
            added_modes(document, options.modes.count, found.natural.len())?;
            found
        }
        Some(Object(direct)) => {
            let (damping, hysteretic) =
                site.damping(o.rayleigh.as_ref(), &direct.dampers, &direct.part_damping)?;
            let options = HarmonicDirectOptions {
                mass_kind: kind,
                damping,
                loss_factor: o.loss_factor,
                hysteretic,
            };
            let found = HarmonicDirect::run_with_check(
                system,
                &loads,
                &o.frequencies,
                &options,
                &mut check,
            );
            site.done(found)?
        }
    };
    step(cancel, progress, "harmonic", 4, total)?;

    let (states, constant) = site.states(system, &sweep.cases(), constant)?;
    let response =
        site.recover(|model| sweep.recover(system, model, &states, constant.as_ref(), &mut check))?;
    let extremes = site.done(response.extremes(&mut check))?;
    let mut cases: Vec<_> = extremes.iter().map(case_json).collect();
    let base = response.base_force()?;
    let greatest = |axis: usize| {
        let along = base.iter().map(|f| f[axis].amplitude());
        along.fold(0.0, f64::max)
    };
    let mut peaks = vec![];
    for (i, direction) in loaded_axes([0, 1, 2].map(greatest)).enumerate() {
        let (frequency, angle, _) = response.peak(direction)?;
        let [peak, opposite] = ["peak", "opposite"].map(|name| format!("{name}{}", i + 1));
        cases.push(case_json(&response.instant(&peak, frequency, angle)?));
        cases.push(case_json(&response.instant(
            &opposite,
            frequency,
            angle + PI,
        )?));
        peaks.push(json!({"case": peak, "opposite": opposite,
            "frequency": o.frequencies[frequency], "direction": direction}));
    }
    document["cases"] = Value::Array(cases);

    let mut nodes = Vec::with_capacity(o.history_nodes.len());
    for id in &o.history_nodes {
        cancel.check()?;
        let node = NodeId(*id);
        let mut found = json!({"id": id});
        found["displacements"] = waves(&response.displacements(node)?);
        found["accelerations"] = waves(&sweep.accelerations(system, node)?);
        found["reactions"] = waves(&response.reactions(node)?);
        nodes.push(found);
    }
    let mut actions = Vec::with_capacity(o.history_members.len());
    for id in &o.history_members {
        cancel.check()?;
        let mut found = json!({"id": id});
        found["end_forces_local"] = waves(&response.end_forces(MemberId(*id))?);
        actions.push(found);
    }
    let dampers = o.direct.iter().flat_map(|d| &d.0.dampers);
    let dampers = dampers.zip(&sweep.damper_forces).map(|(d, forces)| {
        let mut found = d.0.identity();
        found["amplitude"] = forces.iter().map(|f| f.amplitude()).collect();
        found["phase"] = forces.iter().map(|f| f.phase()).collect();
        found
    });
    let mut harmonic = with_arrays(
        json!({"frequencies": o.frequencies, "natural_frequencies": sweep.natural}),
        [
            ("peaks", peaks),
            ("nodes", nodes),
            ("members", actions),
            ("dampers", dampers.collect()),
        ],
    );
    harmonic["base_force"] = waves(&base);
    document["harmonic"] = harmonic;
    step(cancel, progress, "recovery", 5, total)
}
