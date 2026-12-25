//! `randomVibration`: RMS and expected extremes under stationary forces or gusts of wind.
use super::super::advanced::{added_modes, invalid, mass_kind, prepare_mass, reject_combinations};
use super::*;
use crate::vibration::modal_damping;
use engine_analysis::dynamics::modes::ModeOptions;
use engine_analysis::dynamics::random::{Random, RandomOptions, RandomValue};
use engine_analysis::dynamics::wind::{exponential_coherence, GustSpectrum};

/// The case `rms` has the RMS of every value without sign, and `maximum` and `minimum`, the
/// extremes expected in the duration around the static loads. No case has values that act
/// together.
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
    let Analysis::RandomVibration { options: Object(o) } = &execution.analyses[0] else {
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
    let mut constant = super::super::static_state::terms(execution, &o.static_loads)?;
    let source = o.mass_source.as_ref().map(|s| &s.0);
    let options = RandomOptions {
        modes: ModeOptions {
            count: o.mode_count,
            mass_kind: mass_kind(&o.mass_kind)?,
        },
        damping: modal_damping(o.damping, o.mode_damping.as_ref(), o.rayleigh.as_ref())?,
        acceleration_weight: o.weight()?,
    };
    prepare_mass(execution, members, contributions, system, source, document)?;
    cancel.check()?;
    let mut check = || check_cancel(cancel);
    let found = match &o.gusts {
        None => {
            let (sources, density) = o.density(execution)?;
            Random::run_with_check(system, &sources, &density, &options, &mut check)
        }
        Some(Object(gusts)) => {
            // The cases of the gusts are the mean wind, and it acts once.
            constant.extend(gusts.points.iter().map(|p| (p.0.case.as_str(), 1.0)));
            let points = gusts.points()?;
            let coherence = exponential_coherence(&points, gusts.decay)?;
            let density = GustSpectrum::new(&points, &coherence)?;
            Random::run_with_check(system, &gusts.sources(), &density, &options, &mut check)
        }
    };
    let found = site.done(found)?;
    added_modes(document, o.mode_count, found.frequencies.len())?;
    step(cancel, progress, "randomVibration", 4, total)?;

    let (states, constant) = site.states(system, &found.cases(), constant)?;
    let response =
        site.recover(|model| found.recover(system, model, &states, constant.as_ref(), &mut check))?;
    let [maximum, minimum] = response.extremes(o.duration)?;
    document["cases"] = Value::Array(
        [response.rms()?, maximum, minimum]
            .iter()
            .map(case_json)
            .collect(),
    );
    let mut nodes = Vec::with_capacity(o.history_nodes.len());
    for id in &o.history_nodes {
        cancel.check()?;
        let mut node = json!({"id": id});
        node["accelerations"] = random(&found.accelerations(system, NodeId(*id))?, o.duration)?;
        nodes.push(node);
    }
    let mut results = with_arrays(
        json!({"natural_frequencies": found.frequencies, "damping_ratios": found.damping,
            "duration": o.duration}),
        [("nodes", nodes)],
    );
    results["base_force"] = random(&response.base, o.duration)?;
    document["random_vibration"] = results;
    step(cancel, progress, "recovery", 5, total)
}

/// RMS, mean frequency, and expected peak of some values.
fn random(values: &[RandomValue], duration: f64) -> EResult<Value> {
    let peaks = values.iter().map(|v| v.peak(duration));
    let peaks = peaks.collect::<EResult<Vec<_>>>()?;
    Ok(json!({
        "rms": values.iter().map(|v| v.rms).collect::<Vec<_>>(),
        "frequency": values.iter().map(|v| v.frequency).collect::<Vec<_>>(),
        "peak": peaks,
    }))
}
