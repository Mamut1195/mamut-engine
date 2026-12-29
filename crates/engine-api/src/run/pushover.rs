//! Boundary of `pushover`: options, curves, and their states.
use super::concrete_members::slabs::punching::Watch;
use super::*;
use crate::{analysis_input, input::Object};
use engine_analysis::modal::Modal;
use engine_analysis::performance::{BilinearFit, Demand, DemandRule, EquivalentOscillator};
use engine_analysis::pushover::{Pushover, PushoverOptions, PushoverState};
use engine_core::{Dof, EResult, NodeId};
use engine_loads::mass::rigid_translation;
use serde::Deserialize;

/// Lateral forces in proportion to the mass.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pattern {
    kind: String,
    direction: [f64; 3],
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    mode_count: Option<usize>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    mode: Option<usize>,
    /// How the responses to each mode are combined.
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    combination: Option<String>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    damping: Option<f64>,
    /// Share of the width of each floor across the direction.
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    eccentricity: Option<f64>,
}

/// What an earthquake asks of the structure.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Performance {
    direction: [f64; 3],
    spectrum: Object<analysis_input::Table>,
    rule: Object<Rule>,
    fit: Object<Fit>,
    iterate: bool,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    control_ratio: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    kind: String,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    corner_period: Option<f64>,
    #[serde(default)]
    periods: Vec<f64>,
    #[serde(default)]
    strengths: Vec<f64>,
    #[serde(default)]
    values: Vec<Vec<f64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fit {
    kind: String,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    secant: Option<f64>,
}

impl Performance {
    fn demand(&self) -> Result<Demand, Failure> {
        let invalid = crate::extensions::invalid;
        let (rule, fit) = (&self.rule.0, &self.fit.0);
        let plain = rule.periods.is_empty() && rule.strengths.is_empty() && rule.values.is_empty();
        let rule = match (rule.kind.as_str(), rule.corner_period) {
            ("n2", Some(corner_period)) if plain => DemandRule::N2 { corner_period },
            ("coefficients", None) => DemandRule::Coefficients {
                periods: rule.periods.clone(),
                strengths: rule.strengths.clone(),
                values: rule.values.clone(),
            },
            _ => {
                return Err(invalid(
                    "Pushover: the rule n2 needs only corner_period; coefficients, periods, strengths, and values.",
                )
                .into())
            }
        };
        let fit = match (fit.kind.as_str(), fit.secant) {
            ("plastic", None) => BilinearFit::Plastic,
            ("hardening", Some(secant)) => BilinearFit::Hardening { secant },
            _ => {
                return Err(invalid(
                    "Pushover: the fit hardening needs secant, and plastic does not take it.",
                )
                .into())
            }
        };
        Ok(Demand {
            spectrum: advanced::table(&self.spectrum.0)?,
            rule,
            fit,
            iterate: self.iterate,
            control_ratio: self.control_ratio,
        })
    }
}

/// Values by global index, and the mode that they come from.
type Shape = (Vec<f64>, Option<usize>);

/// Forces of each pattern, with a resultant of 1 N along its direction, and its mode: one, or
/// one per mode with mass if they are combined.
fn patterns(
    pattern: &Pattern,
    system: &mut LinearSystem<Backend>,
    kind: engine_contracts::MassKind,
    stories: &engine_analysis::stories::Stories,
    cancel: &CancelToken,
) -> Result<Vec<Shape>, Failure> {
    let invalid = crate::extensions::invalid;
    let mut along = rigid_translation(system.dof_map(), pattern.direction)?;
    for (value, held) in along
        .iter_mut()
        .zip(system.constraints().prescribed_values())
    {
        if held.is_some() {
            *value = 0.0;
        }
    }
    let shapes: Vec<Shape> = match (
        pattern.kind.as_str(),
        pattern.mode_count,
        pattern.mode,
    ) {
        ("uniform", None, None) if pattern.combination.is_none() => vec![(along.clone(), None)],
        ("modal", Some(count), wanted)
            if wanted.is_none_or(|m| pattern.combination.is_none() && (1..=count).contains(&m)) =>
        {
            advanced::bounded_steps(count)?;
            let found = Modal::run_with_check(
                system,
                count,
                kind,
                &[pattern.direction],
                |_| Ok(()),
                || advanced::check_cancel(cancel),
            )?;
            let mass = |i: usize| found.modes[i].participation[0].effective_mass;
            let all = 0..found.modes.len();
            let most = all.clone().max_by(|a, b| mass(*a).total_cmp(&mass(*b)));
            let chosen: Vec<usize> = match (&pattern.combination, wanted, most) {
                (Some(_), _, Some(most)) => all.filter(|i| mass(*i) > 1e-6 * mass(most)).collect(),
                (_, Some(mode), _) => vec![mode - 1],
                (_, None, most) => most.into_iter().collect(),
            };
            let mut shapes = Vec::with_capacity(chosen.len());
            for i in chosen {
                let mode = found.modes.get(i);
                let mode = mode.ok_or_else(|| invalid("Pushover: missing mode."))?;
                let sign = if mode.participation[0].factor < 0.0 { -1.0 } else { 1.0 };
                let shape = mode.global_shape.iter().map(|v| sign * v).collect();
                shapes.push((shape, Some(i + 1)));
            }
            shapes
        }
        _ => {
            return Err(invalid(
                "Pushover: a uniform pattern takes only a direction; a modal one needs mode_count, and mode goes from 1 to it, or combination with all of them.",
            )
            .into())
        }
    };
    let mut patterns = Vec::with_capacity(shapes.len());
    for (shape, mode) in shapes {
        let mass = system.global_mass(kind);
        let mut out = vec![0.0; shape.len()];
        for (row, sum) in out.iter_mut().enumerate() {
            for at in mass.row_offsets()[row]..mass.row_offsets()[row + 1] {
                *sum += mass.values()[at] * shape[mass.column_indices()[at]];
            }
        }
        let total: f64 = out.iter().zip(&along).map(|(f, r)| f * r).sum();
        let size: f64 = out.iter().map(|f| f.abs()).sum();
        if total <= 1e-9 * size {
            return Err(invalid(
                "Pushover: the pattern has no force along its direction. Give mass to the nodes, or choose another mode.",
            )
            .with("limit", "pattern_force")
            .into());
        }
        out.iter_mut().for_each(|f| *f /= total);
        if let Some(share) = pattern.eccentricity.filter(|share| *share != 0.0) {
            let turns = stories.eccentric(system, &out, pattern.direction, share)?;
            out.iter_mut().zip(turns).for_each(|(f, turn)| *f += turn);
        }
        patterns.push((out, mode));
    }
    if patterns.is_empty() {
        return Err(invalid("Pushover: the structure has no modes with mass.").into());
    }
    Ok(patterns)
}

pub(crate) fn budget(_: &input::Execution) -> usize {
    6
}

/// Points of the curve, an upper bound.
pub(crate) fn points(o: &analysis_input::Pushover) -> f64 {
    let mut from = 0.0;
    let mut length = 0.0;
    for &target in &o.targets {
        length += (target - from).abs() / o.step + 1.0;
        from = target;
    }
    length
}

pub(crate) fn validate(e: &input::Execution, o: &analysis_input::Pushover) -> EResult<()> {
    let invalid = crate::extensions::invalid;
    let positive = |v: f64| v.is_finite() && v > 0.0;
    if o.targets.is_empty() || !positive(o.step) || !positive(o.tolerance) {
        return Err(invalid(
            "Pushover: targets, a positive step, and a positive tolerance are required.",
        ));
    }
    let most = crate::MAX_JSON_ARRAY_ITEMS;
    if o.max_iterations == 0 || o.max_iterations as usize > most || points(o) > most as f64 {
        return Err(invalid(&format!(
            "Pushover: max_iterations and the points of the curve must be from 1 to {most}."
        )));
    }
    let exists = |name: &str| e.model.cases.iter().any(|case| case.name == name);
    let sources = [
        o.lateral.is_some(),
        !o.lateral_cases.is_empty(),
        o.lateral_pattern.is_some(),
    ];
    if sources.iter().filter(|given| **given).count() != 1 {
        return Err(invalid(
            "Pushover: give the lateral pattern once, in lateral, lateral_cases, or lateral_pattern.",
        ));
    }
    if (o.lateral_pattern.is_some() || o.performance.is_some()) != o.mass_kind.is_some()
        || (o.mass_kind.is_none() && o.mass_source.is_some())
    {
        return Err(invalid(
            "Pushover: lateral_pattern and performance need mass_kind, and only they take the mass.",
        ));
    }
    if let Some(Object(p)) = &o.lateral_pattern {
        let damped = p.combination.as_deref() == Some("cqc");
        if damped != p.damping.is_some() {
            return Err(invalid(
                "Pushover: damping goes with the combination cqc, and only with it.",
            ));
        }
        if p.combination.is_some()
            && (o.targets.len() != 1 || !o.states.is_empty() || o.performance.is_none())
        {
            return Err(invalid(
                "Pushover: combination needs performance, only one target, and no states.",
            ));
        }
    }
    if let Some(Object(p)) = &o.lateral_pattern {
        let level = p.direction[2] == 0.0 && !e.stories.stories.is_empty();
        let share = p.eccentricity.unwrap_or(0.0);
        if !(-1.0..=1.0).contains(&share) || (share != 0.0 && !level) {
            return Err(invalid(
                "Pushover: eccentricity goes from -1 to 1, and needs stories and a horizontal direction.",
            ));
        }
    }
    let weights = o.control.0.weights()?;
    if o.performance.is_some() && weights.iter().any(|(dof, _)| dof.index() > 2) {
        return Err(invalid(
            "Pushover: performance needs a translation as control.",
        ));
    }
    let cases = o.gravity.iter().chain(&o.lateral_cases);
    let mut names = cases.map(|term| &term.0.case).chain(&o.lateral);
    if names.any(|name| !exists(name)) {
        return Err(EngineError::new("ENG-E-0003", "Pushover: missing case."));
    }
    let control = &o.control.0;
    let node = NodeId(control.node);
    let found = e.model.nodes.iter().find(|n| n.id == node);
    let held = |dof: Dof| {
        let mut supports = e.model.supports.iter().filter(|s| s.node == node);
        let mut moved = e.prescribed.iter();
        supports.any(|s| s.restrained.contains(&dof))
            || moved.any(|p| p.node == node && p.dof == dof)
    };
    let has = |dof: &Dof| found.is_some_and(|n| n.dofs.contains(dof));
    let flat = control.angle.is_some() && !found.is_some_and(|n| n.dim == engine_core::Dim::D3);
    if flat || !weights.iter().all(|(dof, _)| has(dof)) || weights.iter().all(|(dof, _)| held(*dof))
    {
        return Err(invalid(
            "Pushover: control must be a displacement of the model without support, and an angle needs a node in D3.",
        ));
    }
    if !e.model.combinations.is_empty() || e.temperature.iter().any(|case| !case.is_empty()) {
        return Err(EngineError::new(
            "ENG-E-0013",
            "Pushover: combinations and temperature are not supported.",
        ));
    }
    check_second_order(e, "Pushover")
}

/// Whether all that carries axial force does it in the deformed shape, if the method asks.
pub(crate) fn check_second_order(e: &input::Execution, method: &str) -> EResult<()> {
    if !e.analyses.first().is_some_and(Analysis::second_order) {
        return Ok(());
    }
    // An elastic bar would leave its own axial load out of the overturning.
    let space = |m: &engine_model::Member| {
        let node = e.model.nodes.iter().find(|n| n.id == m.nodes[0]);
        node.is_some_and(|n| n.dim == engine_core::Dim::D3)
    };
    let mut members = e.model.members.iter().zip(&e.elements);
    let bends = |kind: &str, m| match kind {
        "" => space(m),
        kind => crate::fibers::is(kind) || kind == "frame3d.euler_elastic",
    };
    if members.any(|(m, b)| !bends(&b.kind, m)) {
        return Err(EngineError::new(
            "ENG-E-0013",
            format!("{method}: second_order needs every member to be frame2d.fiber, frame3d.fiber, or frame3d.euler_elastic; in the plane, use fibers with a law of kind elastic for the elastic ones."),
        ));
    }
    Ok(())
}

/// What every push of a pushover shares.
struct Job<'a> {
    execution: &'a input::Execution,
    members: &'a [Member],
    shells: &'a [crate::shells::Built],
    cuts: &'a Cuts,
    contributions: &'a [ElementContribution],
    cancel: &'a CancelToken,
    options: &'a analysis_input::Pushover,
    /// Linear structure at rest with its mass, if the options need it.
    massive: Option<(LinearSystem<Backend>, engine_contracts::MassKind)>,
}

/// Point of the curve to read.
struct State<'a> {
    load_factor: f64,
    free_displacements: &'a [f64],
    element_states: &'a [Vec<f64>],
}

impl<'a> From<&'a PushoverState> for State<'a> {
    fn from(state: &'a PushoverState) -> Self {
        Self {
            load_factor: state.load_factor,
            free_displacements: &state.free_displacements,
            element_states: &state.element_states,
        }
    }
}

/// Curve of a pattern, its states with their names, and the greatest factor of performance.
struct Pushed {
    curve: Value,
    cases: Vec<Value>,
    stopped: Option<String>,
    /// Performance point: its state, if the curve reaches it.
    point: Option<Value>,
    /// Punching along the curve.
    watched: Option<Watch>,
}

impl Job<'_> {
    fn push(
        &mut self,
        extra: &[f64],
        mode: Option<usize>,
        states: bool,
    ) -> Result<Pushed, Failure> {
        let (e, o, cancel) = (self.execution, self.options, self.cancel);
        let start =
            |job: &Self| nonlinear::system(e, job.members, job.shells, job.contributions, cancel);
        let mut system = start(self)?;
        let node = NodeId(o.control.0.node);
        let weights = o.control.0.weights()?;
        let map = system.linear_system().dof_map();
        let control = weights
            .iter()
            .map(|(dof, w)| Ok((map.global_index(node, *dof)?, *w)));
        let control = control.collect::<EResult<Vec<_>>>()?;
        let terms = |list: &[Object<analysis_input::CaseFactor>]| -> Vec<(CaseRef, f64)> {
            list.iter()
                .map(|term| (CaseRef(term.0.case.clone()), term.0.factor))
                .collect()
        };
        let mut lateral = terms(&o.lateral_cases);
        lateral.extend(o.lateral.iter().map(|case| (CaseRef(case.clone()), 1.0)));
        let mut pattern = extra.to_vec();
        pattern.resize(map.len(), 0.0);
        for (case, factor) in &lateral {
            let force = system.linear_system().global_force(case, *factor)?;
            for (sum, value) in pattern.iter_mut().zip(force) {
                *sum += value;
            }
        }
        let mut along = 0.0;
        let mut unit = [0.0; 3];
        for (index, force) in pattern.iter().enumerate() {
            let own = map.label(engine_core::DofIndex(index as u32))?.1;
            if let Some((_, weight)) = weights.iter().find(|(dof, _)| *dof == own) {
                along += weight * force;
            }
            if let Some(sum) = unit.get_mut(own.index()) {
                *sum += force;
            }
        }
        let options = PushoverOptions {
            gravity: terms(&o.gravity),
            lateral,
            forces: extra.to_vec(),
            control: control.clone(),
            targets: o.targets.clone(),
            step: o.step,
            states: if states { o.states.clone() } else { vec![] },
            tolerance: o.tolerance,
            max_iterations: o.max_iterations,
        };
        // Punching is looked for all along the curve; in a modal combination, up to each
        // performance point.
        let mut watch = Watch::new(e)?;
        let watch = &mut watch;
        let mut run = |job: &Self, system: &mut _, options: &PushoverOptions, watched: bool| {
            let mut broken = None;
            let result = Pushover::run_with_record(
                system,
                options,
                &mut |system, step| {
                    let Some(watch) = watch.as_mut().filter(|_| watched) else {
                        return Ok(());
                    };
                    let mut look = || -> Result<(), Failure> {
                        let state = State {
                            load_factor: step.load_factor,
                            free_displacements: system.linear_system().accepted_displacement(),
                            element_states: system.accepted_element_states(),
                        };
                        let case = job.case("", &state, options, system)?;
                        let mut at = json!({"load_factor": step.load_factor});
                        if let Some(mode) = mode.filter(|_| !states) {
                            at["mode"] = json!(mode);
                        }
                        watch.look(&case, "displacement", step.displacement, at)
                    };
                    look().map_err(|failure| {
                        broken = Some(failure);
                        EngineError::new("ENG-E-0012", "Unreadable point of the curve.")
                    })
                },
                &mut || {
                    cancel.check().map_err(|_| {
                        EngineError::new("ENG-E-0012", "Cancellation requested by the facade")
                    })
                },
            );
            cancel.check()?;
            match broken {
                Some(failure) => Err(failure),
                None => Ok::<_, Failure>(result?),
            }
        };
        let result = run(self, &mut system, &options, states)?;
        let mut cases = Vec::with_capacity(3 + o.states.len());
        cases.push(self.case("gravity", &(&result.gravity).into(), &options, &system)?);
        if states {
            cases.push(self.case("peak", &(&result.peak).into(), &options, &system)?);
            cases.push(self.case("final", &(&result.last).into(), &options, &system)?);
            for (i, state) in result.states.iter().enumerate() {
                if let Some(state) = state {
                    let name = format!("state{}", i + 1);
                    cases.push(self.case(&name, &state.into(), &options, &system)?);
                }
            }
        }
        let steps = result.steps.iter().map(|s| {
            json!({"displacement": s.displacement, "load_factor": s.load_factor,
                "lateral_force": s.load_factor * along, "iterations": s.iterations})
        });
        let mut stopped = result.stopped.map(|error| error.message);
        let mut curve = with_arrays(
            json!({"control": match (o.control.0.angle, weights.first()) {
                (Some(angle), _) => json!({"node": node.0, "angle": angle}),
                (_, dof) => json!({"node": node.0, "dof": dof.map(|(d, _)| format!("{d:?}"))}),
            }}),
            [("steps", steps.collect())],
        );
        if o.lateral.is_none() || o.performance.is_some() {
            curve["unit_force"] = json!(unit);
        }
        if let Some(mode) = mode {
            curve["mode"] = json!(mode);
        }
        let mut point = None;
        if let (Some(Object(asked)), Some((linear, kind))) = (&o.performance, &mut self.massive) {
            let (oscillator, found, sense) = performance(
                asked,
                linear,
                *kind,
                (&pattern, &control, &weights),
                &result.steps,
            )?;
            curve["performance"] = json!({"mass": oscillator.mass,
                "participation": oscillator.participation,
                "yield_displacement": found.bilinear.displacement,
                "yield_force": found.bilinear.force,
                "hardening": found.bilinear.hardening, "period": found.period,
                "acceleration": found.acceleration, "strength_ratio": found.strength_ratio,
                "displacement": found.displacement, "ductility": found.ductility,
                "control_displacement": found.control_displacement, "force": found.force,
                "within_curve": found.within_curve});
            if found.within_curve {
                // Pushed again only up to the point, whose state was not known before.
                let from = result.steps.first().map_or(0.0, |s| s.displacement);
                let mut again = options.clone();
                again.targets = vec![from + sense * found.control_displacement];
                again.states = vec![];
                let mut system = start(self)?;
                let end = run(self, &mut system, &again, !states)?;
                stopped = stopped.or(end
                    .stopped
                    .as_ref()
                    .map(|error| format!("Performance point: {}", error.message)));
                if end.stopped.is_none() {
                    let name = match mode {
                        Some(mode) if !states => format!("mode{mode}"),
                        _ => "performance".into(),
                    };
                    point = Some(self.case(&name, &(&end.last).into(), &again, &system)?);
                }
            }
        }
        curve["stopped"] = json!(stopped);
        let watched = watch.take();
        Ok(Pushed {
            curve,
            cases,
            stopped,
            point,
            watched,
        })
    }

    fn case(
        &self,
        name: &str,
        state: &State<'_>,
        options: &PushoverOptions,
        system: &engine_analysis::newton::NewtonSystem<Backend>,
    ) -> Result<Value, Failure> {
        self.cancel.check()?;
        let e = self.execution;
        let mut loads = Vec::new();
        for (case, factor) in &options.gravity {
            loads.push((nonlinear::case_index(e, &case.0)?, *factor));
        }
        for (case, factor) in &options.lateral {
            let factor = factor * state.load_factor;
            loads.push((nonlinear::case_index(e, &case.0)?, factor));
        }
        let forces = options.forces.iter().map(|f| f * state.load_factor);
        nonlinear::snapshot(
            system,
            (self.members, self.shells, self.cuts),
            e,
            &nonlinear::Accepted {
                case: name,
                factor: state.load_factor,
                loads: &loads,
                forces: &forces.collect::<Vec<_>>(),
                free_displacements: state.free_displacements,
                element_states: state.element_states,
            },
        )
    }
}

pub(crate) fn execute(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution: e,
        members,
        shells,
        cuts,
        contributions,
        cancel,
        progress,
        document,
        total,
        ..
    } = context;
    let Some(Analysis::Pushover { options: Object(o) }) = e.analyses.first() else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent pushover dispatch.").into());
    };
    let massive = match &o.mass_kind {
        Some(kind) => {
            let source = o.mass_source.as_ref().map(|s| &s.0);
            let system = nonlinear::at_rest(e, members, shells, contributions, source, document)?;
            Some((system, advanced::mass_kind(kind)?))
        }
        None => None,
    };
    let mut job = Job {
        execution: e,
        members,
        shells,
        cuts,
        contributions,
        cancel,
        options: o,
        massive,
    };
    let patterns = match (&o.lateral_pattern, &mut job.massive) {
        (Some(pattern), Some((system, kind))) => {
            patterns(&pattern.0, system, *kind, &cuts.stories, cancel)?
        }
        _ => vec![(vec![], None)],
    };
    let combination = o
        .lateral_pattern
        .as_ref()
        .and_then(|p| p.0.combination.as_ref());
    let Some(rule) = combination else {
        let (extra, mode) = &patterns[0];
        let found = job.push(extra, *mode, true)?;
        Watch::finish(found.watched, document);
        step(cancel, progress, "pushover", 4, total)?;
        document["cases"] = found.cases.into_iter().chain(found.point).collect();
        if let Some(cause) = &found.stopped {
            let steps = found.curve["steps"].as_array();
            let reached = steps
                .and_then(|s| s.last()?["displacement"].as_f64())
                .unwrap_or(0.0);
            push_warning(document, "API-W-PUSHOVER-STOPPED", format!(
                "The curve ends at {reached:.4e}, before the last target: no equilibrium was found with smaller steps or farther ahead. If `final` shows concrete crushed well past its last strain, the structure has collapsed; otherwise, change step. {cause}"
            ));
        }
        document["pushover"] = found.curve;
        return step(cancel, progress, "recovery", 5, total);
    };
    let mut curves = Vec::with_capacity(patterns.len());
    let mut cases: Vec<Value> = vec![];
    let mut watched: Option<Watch> = None;
    for (extra, mode) in &patterns {
        let mut found = job.push(extra, *mode, false)?;
        let mode = mode.unwrap_or(0);
        let Some(state) = found.point else {
            return Err(crate::extensions::invalid(&format!(
                "Pushover: the curve of mode {mode} does not reach its performance point, at {} m of the control from the end of gravity; push farther.",
                found.curve["performance"]["control_displacement"]
            ))
            .into());
        };
        if cases.is_empty() {
            cases.append(&mut found.cases);
        }
        cases.push(state);
        watched = match (watched, found.watched) {
            (Some(all), Some(own)) => Some(all.with(own)),
            (all, own) => all.or(own),
        };
        curves.push(found.curve);
    }
    step(cancel, progress, "pushover", 4, total)?;
    let damping = o
        .lateral_pattern
        .as_ref()
        .and_then(|p| p.0.damping)
        .unwrap_or(0.0);
    Watch::finish(watched, document);
    document["envelopes"] = json!([modal_pushover::envelope(
        &cases, &curves, rule, damping, cuts
    )?]);
    document["cases"] = Value::Array(cases);
    // The one that takes the most mass is the curve of the analysis.
    let mass = |c: &Value| {
        let p = &c["performance"];
        p["mass"].as_f64().unwrap_or(0.0) * p["participation"].as_f64().unwrap_or(0.0)
    };
    let main = (0..curves.len()).max_by(|a, b| mass(&curves[*a]).total_cmp(&mass(&curves[*b])));
    document["pushover"] = curves[main.unwrap_or(0)].clone();
    document["pushover"]["modes"] = Value::Array(curves);
    step(cancel, progress, "recovery", 5, total)
}

/// What makes up a controlled displacement, with its weights.
type Weights<T> = [(T, f64)];

/// Oscillator of the curve, its performance point, and the sense of the push.
fn performance(
    asked: &Performance,
    system: &mut LinearSystem<Backend>,
    kind: engine_contracts::MassKind,
    (pattern, control, weights): (&[f64], &Weights<engine_core::DofIndex>, &Weights<Dof>),
    steps: &[engine_analysis::pushover::PushoverStep],
) -> Result<
    (
        EquivalentOscillator,
        engine_analysis::performance::Performance,
        f64,
    ),
    Failure,
> {
    let demand = asked.demand()?;
    let toward = weights
        .iter()
        .map(|(dof, w)| w * asked.direction[dof.index()]);
    if toward.sum::<f64>() == 0.0 {
        return Err(crate::extensions::invalid(
            "Pushover: the control must move along the direction of performance.",
        )
        .into());
    }
    let oscillator = EquivalentOscillator::new(system, kind, pattern, asked.direction, control)?;
    let start = steps.first().map_or(0.0, |s| s.displacement);
    let next = steps.get(1).map_or(0.0, |s| s.displacement - start);
    let sense = if next < 0.0 { -1.0 } else { 1.0 };
    let mut curve: Vec<[f64; 2]> = Vec::with_capacity(steps.len());
    for s in steps {
        let point = [
            sense * (s.displacement - start),
            s.load_factor.abs() * oscillator.unit_force,
        ];
        // Only while it is pushed the first way.
        if curve.last().is_some_and(|last| point[0] <= last[0]) {
            break;
        }
        curve.push(point);
    }
    let point = demand.point(&oscillator, &curve)?;
    Ok((oscillator, point, sense))
}
