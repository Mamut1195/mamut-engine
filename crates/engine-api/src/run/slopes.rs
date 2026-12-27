//! Runs `slopes`: every method in every state, on each surface and on the critical circle.
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use crate::slopes::{Options, Slope};
use engine_geo::slope::{
    self, newmark_displacement, CriticalCircle, Method, Refined, Refinement, SlipSurface, Solution,
    Warning,
};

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
    let Some(Analysis::Slopes {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent slope dispatch.").into());
    };
    let mut found = Vec::with_capacity(options.slopes.len());
    for Object(slope) in &options.slopes {
        let place = within(format!("In slope {}", slope.id));
        let solutions = solve(options, slope, &place, cancel)?;
        if let Some(text) = doubts(&solutions) {
            push_warning(
                document,
                "API-W-GROUND-SOLUTION",
                format!("Slope {}: {text}", slope.id),
            );
        }
        let mut record = json!({"slope": slope.id, "lowest": lowest(slope, &solutions)});
        if slope.states.iter().any(|s| s.0.required_factor.is_some()) {
            record["states"] = json!(states(slope, &solutions));
        }
        record["solutions"] = json!(solutions);
        found.push(record);
    }
    let mut infinite = Vec::with_capacity(options.infinite_slopes.len());
    for Object(slope) in &options.infinite_slopes {
        cancel.check()?;
        let place = within(format!("In infinite slope {}", slope.id));
        let model = slope.build().map_err(&place)?;
        let critical = model.critical_acceleration().map_err(&place)?;
        let mut record = json!({"slope": slope.id, "factor": model.factor().map_err(&place)?,
            "critical_coefficient": critical});
        if critical > 0.0 {
            displace(options, critical, &mut record).map_err(&place)?;
        }
        infinite.push(record);
    }
    step(cancel, progress, "slopes", total - 1, total)?;
    if !found.is_empty() {
        document["slopes"] = json!(found);
    }
    if !infinite.is_empty() {
        document["infinite_slopes"] = json!(infinite);
    }
    Ok(())
}

/// How a surface came out, and what the search says of it.
struct Found {
    kind: &'static str,
    surface: SlipSurface,
    more: Value,
}

impl Found {
    fn critical(circle: CriticalCircle) -> Self {
        Self {
            kind: "critical",
            surface: circle.surface,
            more: json!({"evaluated": circle.evaluated + circle.rejected,
                "at_limit": circle.at_limit}),
        }
    }

    fn refined(refined: Refined) -> Self {
        Self {
            kind: "refined",
            surface: refined.surface,
            more: json!({"evaluated": refined.evaluated}),
        }
    }
}

fn solve(
    options: &Options,
    slope: &Slope,
    place: &dyn Fn(EngineError) -> EngineError,
    cancel: &CancelToken,
) -> Result<Vec<Value>, Failure> {
    let slices = slope.slices();
    let methods = slope.methods().map_err(place)?;
    let models = slope.build(options).map_err(place)?;
    let mut solutions = Vec::new();
    for (Object(state), model) in slope.states.iter().zip(&models) {
        let mut write = |method: &(&str, Method),
                         kind: &str,
                         id: Option<&str>,
                         found: Result<Found, EngineError>|
         -> Result<(), Failure> {
            cancel.check()?;
            let mut record = json!({"state": state.id, "method": method.0, "kind": kind});
            if let Some(id) = id {
                record["surface"] = json!(id);
            }
            match found {
                Ok(found) => {
                    let done = solution(options, slope, model, &method.1, &found, &mut record);
                    done.map_err(place)?;
                }
                Err(error) => record["reason"] = json!(error.message),
            }
            solutions.push(record);
            Ok(())
        };
        let refine = |start: &SlipSurface, method: &Method, vertices, minimum_depth| {
            let how = Refinement {
                vertices,
                minimum_depth,
                slices,
            };
            model.refine(start, &how, method).map(Found::refined)
        };
        let moves = |method: &Method| !matches!(method, Method::Fellenius | Method::Bishop);
        for Object(given) in &slope.surfaces {
            let surface = given.build().map_err(place)?;
            let id = Some(given.id.as_str());
            for method in &methods {
                let found = Found {
                    kind: "given",
                    surface: surface.clone(),
                    more: json!({}),
                };
                write(method, "given", id, Ok(found))?;
            }
            for method in methods.iter().filter(|m| given.refine && moves(&m.1)) {
                let vertices = Refinement::default().vertices;
                let found = refine(&surface, &method.1, vertices, 0.0);
                write(method, "refined", id, found)?;
            }
        }
        let Some(Object(search)) = &slope.search else {
            continue;
        };
        for method in &methods {
            let circle = model.critical_circle(&search.build(slices), &method.1);
            let start = circle.as_ref().map(|c| c.surface.clone()).ok();
            write(method, "critical", None, circle.map(Found::critical))?;
            let (Some(vertices), Some(start), true) =
                (search.refine_vertices, start, moves(&method.1))
            else {
                continue;
            };
            let found = refine(&start, &method.1, vertices, search.minimum_depth);
            write(method, "refined", None, found)?;
        }
    }
    Ok(solutions)
}

/// Solves a surface, and adds to its record the factor or why there is none.
fn solution(
    options: &Options,
    slope: &Slope,
    model: &slope::Slope,
    method: &Method,
    found: &Found,
    record: &mut Value,
) -> Result<(), EngineError> {
    let mut body = model.body(&found.surface, slope.slices())?;
    let points = body.surface();
    record["ends"] = json!([points[0], points[points.len() - 1]]);
    record["depth"] = json!(body.depth());
    if found.kind == "critical" {
        if let Some((center, radius)) = found.surface.as_circle() {
            record["center"] = json!(center);
            record["radius"] = json!(radius);
        }
    } else if found.kind == "refined" {
        record["points"] = json!(found.surface.as_polyline());
    }
    if let (Some(record), Some(more)) = (record.as_object_mut(), found.more.as_object()) {
        record.extend(more.clone());
    }
    let mut kept = Vec::new();
    let solved = if model.consolidated.is_some() {
        let stages = model.stages(&found.surface, slope.slices(), method);
        stages.map(|s| {
            record["stages"] = json!({"before": s.before, "undrained": s.undrained});
            (body, kept) = (s.body, s.kept);
            s.last
        })
    } else {
        body.solve(method)
    };
    let solved = match solved {
        Ok(solved) => solved,
        Err(error) => {
            record["reason"] = json!(error.message);
            return Ok(());
        }
    };
    record["factor"] = json!(solved.factor);
    if let Some(ratio) = solved.lambda {
        record["side_ratio"] = json!(ratio);
    }
    if matches!(method, Method::Janbu) {
        record["correction"] = json!(body.janbu_correction());
    }
    if !solved.warnings.is_empty() {
        record["doubts"] = json!(solved.warnings.iter().map(doubt).collect::<Vec<_>>());
    }
    if slope.forces {
        record["slices"] = json!(forces(&solved, &kept));
    }
    if slope.anchor_forces {
        let pull = |p: &slope::Pull| {
            let limit = match p.limit {
                slope::Limit::Tendon => "tendon",
                slope::Limit::Pullout => "pullout",
                slope::Limit::Head => "head",
            };
            json!({"anchor": slope.anchor(p.anchor), "force": p.force, "limit": limit,
                "beyond": p.beyond})
        };
        record["anchors"] = json!(body.pulls().iter().map(pull).collect::<Vec<_>>());
    }
    if slope.critical_acceleration {
        match model.critical_acceleration(&found.surface, slope.slices(), method) {
            Ok(critical) => {
                record["critical_coefficient"] = json!(critical);
                displace(options, critical, record)?;
            }
            Err(error) => record["reason"] = json!(error.message),
        }
    }
    Ok(())
}

/// Displacement under each record, in the worse of its two senses.
fn displace(options: &Options, critical: f64, record: &mut Value) -> Result<(), EngineError> {
    if options.records.is_empty() {
        return Ok(());
    }
    let limit = critical * options.gravity();
    let mut found = Vec::with_capacity(options.records.len());
    for Object(motion) in &options.records {
        let opposite: Vec<f64> = motion.accelerations.iter().map(|a| -a).collect();
        let own = newmark_displacement(&motion.accelerations, motion.step, limit)?;
        let other = newmark_displacement(&opposite, motion.step, limit)?;
        let reversed = other.total > own.total;
        let worst = if reversed { other } else { own };
        found.push(json!({"record": motion.id, "displacement": worst.total,
            "peak_velocity": worst.peak_velocity, "reversed": reversed}));
    }
    record["displacements"] = json!(found);
    Ok(())
}

fn doubt(warning: &Warning) -> Value {
    match warning {
        Warning::BaseTension { range } => json!({"kind": "base_tension", "range": range}),
        Warning::SmallMAlpha { range, lowest } => {
            json!({"kind": "small_m_alpha", "range": range, "lowest": lowest})
        }
        Warning::SideTension { range } => json!({"kind": "side_tension", "range": range}),
        Warning::ThrustOutside { range } => json!({"kind": "thrust_outside", "range": range}),
    }
}

/// `kept` says which slices have their undrained strength; it is empty if the ground drains.
fn forces(solved: &Solution, kept: &[bool]) -> Vec<Value> {
    let slice = |(i, base): (usize, &slope::BaseForce)| {
        let mut slice = json!({"ends": base.ends, "inclination": base.inclination,
            "length": base.length, "normal": base.normal, "pore": base.pore,
            "shear": base.shear});
        if kept.get(i) == Some(&true) {
            slice["undrained"] = json!(true);
        }
        if let Some(side) = solved.sides.get(i) {
            slice["side_normal"] = json!(side.normal);
            slice["side_shear"] = json!(side.shear);
            if let Some(level) = side.thrust {
                slice["thrust"] = json!(level);
            }
        }
        slice
    };
    solved.bases.iter().enumerate().map(slice).collect()
}

/// Lowest factor of a method among some solutions.
fn least<'a>(solutions: impl Iterator<Item = &'a Value>, method: &str) -> Option<Value> {
    let mut least: Option<(f64, &Value)> = None;
    for found in solutions.filter(|s| s["method"] == method) {
        if let Some(factor) = found["factor"].as_f64() {
            if least.is_none_or(|(f, _)| factor < f) {
                least = Some((factor, found));
            }
        }
    }
    let (factor, at) = least?;
    let mut record = json!({"method": method, "state": at["state"], "kind": at["kind"],
        "factor": factor});
    if let Some(id) = at.get("surface") {
        record["surface"] = id.clone();
    }
    Some(record)
}

/// Lowest factor of each method that has one, in their order.
fn lowest(slope: &Slope, solutions: &[Value]) -> Vec<Value> {
    let of = |method: &str| least(solutions.iter(), method);
    slope.method_names().filter_map(of).collect()
}

/// Lowest factor of each method in the states that require one.
fn states(slope: &Slope, solutions: &[Value]) -> Vec<Value> {
    let mut found = Vec::new();
    for Object(state) in &slope.states {
        let Some(required) = state.required_factor else {
            continue;
        };
        for method in slope.method_names() {
            let own = solutions.iter().filter(|s| s["state"] == state.id);
            if let Some(mut record) = least(own, method) {
                let factor = record["factor"].as_f64().unwrap_or(0.0);
                record["required_factor"] = json!(required);
                record["utilization"] = json!(required / factor);
                found.push(record);
            }
        }
    }
    found
}

fn doubts(solutions: &[Value]) -> Option<String> {
    let doubtful = solutions.iter().filter(|s| s.get("doubts").is_some());
    let doubtful = doubtful.count();
    let (still, failed): (Vec<_>, Vec<_>) = solutions
        .iter()
        .filter(|s| s.get("reason").is_some())
        .partition(|s| s.get("factor").is_some());
    let mut parts = Vec::new();
    if doubtful > 0 {
        parts.push(format!(
            "{doubtful} of {} solutions have forces that the ground cannot give; see their doubts",
            solutions.len()
        ));
    }
    for (own, what) in [(failed, "factor"), (still, "critical coefficient")] {
        if !own.is_empty() {
            parts.push(format!(
                "{} of {} lack a {what}; see their reason",
                own.len(),
                solutions.len()
            ));
        }
    }
    (!parts.is_empty()).then(|| format!("{}.", parts.join(", and ")))
}
