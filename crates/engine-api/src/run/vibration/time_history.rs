//! `timeHistory` with forces, an initial motion, other damping, or direct integration.
use super::super::advanced::{
    added_modes, invalid, mass_kind, prepare_mass, reject_combinations, rows,
};
use super::*;
use crate::analysis_input::TimeHistory;
use crate::vibration::{modal_damping, mode_count};
use engine_analysis::dynamics::direct_history::{
    DirectHistory, DirectHistoryOptions, DirectHistoryResults,
};
use engine_analysis::dynamics::excitation::{Excitation, ExcitationHistory, TimeFunction};
use engine_analysis::dynamics::history::DynamicHistory;
use engine_analysis::dynamics::modal_history::{
    ModalHistory, ModalHistoryOptions, ModalHistoryResults,
};
use engine_analysis::dynamics::modes::ModeOptions;

enum Solved {
    Modal(ModalHistoryResults),
    Direct(DirectHistoryResults),
}

impl std::ops::Deref for Solved {
    type Target = DynamicHistory;

    fn deref(&self) -> &DynamicHistory {
        match self {
            Self::Modal(results) => results,
            Self::Direct(results) => results,
        }
    }
}

/// Source of a vibration, its function, factor, and delay.
pub(super) struct Term(Excitation, TimeFunction, f64, f64);

impl Term {
    pub fn history(&self) -> ExcitationHistory<'_> {
        ExcitationHistory {
            source: self.0.clone(),
            function: &self.1,
            scale: self.2,
            delay: self.3,
        }
    }
}

/// The motions of the ground and then the forces.
pub(super) fn excitations(o: &TimeHistory) -> EResult<Vec<Term>> {
    let motions = o.motions.iter().map(|Object(m)| {
        let function = TimeFunction::uniform(o.time_step, &m.accelerations)?;
        Ok(Term(Excitation::Ground(m.direction), function, 1.0, 0.0))
    });
    let forces = o.forces.iter().map(|Object(f)| {
        let source = Excitation::Case(CaseRef(f.case.clone()));
        Ok(Term(source, o.function(&f.function)?, f.factor, f.delay))
    });
    motions.chain(forces).collect()
}

/// The cases of the analysis of ground motions, with one more `peakN` per global axis with
/// forces on the ground.
pub(crate) fn execute(context: MethodContext<'_>) -> Result<(), Failure> {
    let execution = context.execution;
    reject_combinations(execution)?;
    let Analysis::TimeHistory { options: Object(o) } = &execution.analyses[0] else {
        return Err(invalid("Inconsistent analysis adapter"));
    };
    if let Some(Object(nonlinear)) = &o.nonlinear {
        return super::nonlinear_history::execute(context, o, nonlinear);
    }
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

    let terms = excitations(o)?;
    let excitations: Vec<_> = terms.iter().map(Term::history).collect();
    let initial = o.initial.as_ref().map(|i| i.0.build()).unwrap_or_default();
    let mut check = || check_cancel(cancel);
    let solved = match &o.direct {
        None => {
            let options = ModalHistoryOptions {
                modes: ModeOptions {
                    count: mode_count(o.mode_count)?,
                    mass_kind: kind,
                },
                damping: modal_damping(o.damping, o.mode_damping.as_ref(), o.rayleigh.as_ref())?,
                time_step: o.time_step,
                steps: o.step_count(),
            };
            let found =
                ModalHistory::run_with_check(system, &excitations, &initial, &options, &mut check);
            let found = site.done(found)?;
            added_modes(document, options.modes.count, found.periods.len())?;
            Solved::Modal(found)
        }
        Some(Object(direct)) => {
            let options = DirectHistoryOptions {
                mass_kind: kind,
                damping: site
                    .damping(o.rayleigh.as_ref(), &direct.dampers, &direct.part_damping)?
                    .0,
                rule: direct.rule()?,
                time_step: o.time_step,
                steps: o.step_count(),
                substeps: direct.substeps.unwrap_or(1),
                observed: o.history_nodes.iter().map(|id| NodeId(*id)).collect(),
            };
            let found =
                DirectHistory::run_with_check(system, &excitations, &initial, &options, &mut check);
            Solved::Direct(site.done(found)?)
        }
    };
    step(cancel, progress, "timeHistory", 4, total)?;

    let (states, constant) = site.states(system, &solved.cases(), constant)?;
    let recovery = site
        .recover(|model| solved.recover(system, model, &states, constant.as_ref(), &mut check))?;
    let extremes = site.done(recovery.extremes(&mut check))?;
    let mut cases: Vec<_> = extremes.iter().map(case_json).collect();
    let mut directions: Vec<_> = o.motions.iter().map(|m| m.0.direction).collect();
    if directions.is_empty() || !o.forces.is_empty() || o.initial.is_some() {
        let mut most = [0.0; 3];
        for (axis, most) in most.iter_mut().enumerate() {
            let direction = std::array::from_fn(|i| if i == axis { 1.0 } else { 0.0 });
            *most = recovery.peak_step(direction)?.1;
        }
        directions.extend(loaded_axes(most));
    }
    let mut peaks = Vec::with_capacity(directions.len());
    for (i, direction) in directions.into_iter().enumerate() {
        let name = format!("peak{}", i + 1);
        let (step, _) = recovery.peak_step(direction)?;
        cases.push(case_json(&recovery.at(&name, step)?));
        peaks
            .push(json!({"case": name, "time": step as f64 * o.time_step, "direction": direction}));
    }
    document["cases"] = Value::Array(cases);

    let mut nodes = Vec::with_capacity(o.history_nodes.len());
    for id in &o.history_nodes {
        cancel.check()?;
        let node = NodeId(*id);
        nodes.push(with_arrays(
            json!({"id": id}),
            [
                ("displacements", rows(recovery.displacements(node)?)),
                ("velocities", rows(solved.velocities(system, node)?)),
                ("accelerations", rows(solved.accelerations(system, node)?)),
            ],
        ));
    }
    let mut actions = Vec::with_capacity(o.history_members.len());
    for id in &o.history_members {
        cancel.check()?;
        let forces = recovery.end_forces(MemberId(*id))?;
        let forces = forces.into_iter().map(Value::from).collect();
        actions.push(with_arrays(
            json!({"id": id}),
            [("end_forces_local", forces)],
        ));
    }
    let mut history = with_arrays(
        json!({"time_step": o.time_step, "periods": [], "mass_fractions": []}),
        [
            ("base_shear", rows(recovery.base_shear()?)),
            ("peaks", peaks),
            ("nodes", nodes),
            ("members", actions),
        ],
    );
    match &solved {
        Solved::Modal(found) => {
            history["periods"] = json!(found.periods);
            history["mass_fractions"] = json!(found.mass_fractions[..o.motions.len()]);
            history["damping_ratios"] = json!(found.damping);
            if o.initial.is_some() {
                history["initial_energy"] = json!(found.initial_energy);
            }
        }
        Solved::Direct(found) => {
            let energy = found.energy.iter();
            let energy = energy.map(|e| [e.kinetic, e.strain, e.damped, e.input]);
            history["energy"] = Value::Array(rows(energy.collect()));
            let dampers = o.direct.iter().flat_map(|d| &d.0.dampers);
            let dampers = dampers.zip(&found.damper_forces);
            history["dampers"] = dampers
                .map(|(d, forces)| {
                    let mut found = d.0.identity();
                    found["forces"] = json!(forces);
                    found
                })
                .collect();
        }
    }
    document["time_history"] = history;
    step(cancel, progress, "recovery", 5, total)
}
