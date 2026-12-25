//! Seepage and heat of `solids`.
use super::*;
use crate::solids::heat::{Heat, Run};
use crate::solids::seepage::{Flow, Seepage};
use engine_elements_solid::heat::{HeatProblem, HeatState};
use engine_elements_solid::{seepage as water, FlowPoint};

/// What the stages take, in the order of the input.
#[derive(Default)]
pub(super) struct Solved {
    /// Pore pressure of each flow at the nodes.
    pub pore_pressures: Vec<Vec<f64>>,
    /// Temperatures of each run at the end of each interval.
    pub temperatures: Vec<Vec<Vec<f64>>>,
}

pub(super) fn seepage(
    seepage: &Seepage,
    body: &Body,
    cancel: &CancelToken,
    solved: &mut Solved,
) -> Result<Value, Failure> {
    let grounds = seepage.grounds(body)?;
    let mut flows = Vec::with_capacity(seepage.flows.len());
    for Object(flow) in &seepage.flows {
        cancel.check()?;
        let place = within(format!("In flow {}", flow.id));
        let boundary = flow.boundary(body).map_err(&place)?;
        let solve = if flow.free_surface {
            water::unconfined
        } else {
            water::confined
        };
        let found = solve(&body.mesh, &grounds, &boundary).map_err(&place)?;
        let pressures = found.pore_pressure(&body.mesh, seepage.water_unit_weight);
        let mut result = json!({"flow": flow.id, "heads": found.heads,
            "pore_pressures": pressures, "discharges": discharges(flow, body, &found)?});
        if flow.free_surface {
            let surface = found.free_surface(&body.mesh);
            let surface = surface.iter().map(|x| plane(*x, body.dim()));
            result["free_surface"] = json!(surface.collect::<Vec<_>>());
        }
        result["largest_gradient"] = steepest(&found.points, body.dim());
        if seepage.points {
            result["points"] = points(&found.points, "velocity", body.dim());
        }
        flows.push(result);
        solved.pore_pressures.push(pressures);
    }
    Ok(json!(flows))
}

/// Water that enters through each place with a head, or leaves through each exit.
fn discharges(flow: &Flow, body: &Body, found: &water::Flow) -> Result<Vec<Value>, EngineError> {
    let places = flow.heads.iter().map(|h| &h.0.place).chain(&flow.exits);
    let each = places.map(|place| {
        let inflow = found.discharge(body.nodes(place)?)?;
        Ok(json!({"place": place, "inflow": inflow}))
    });
    each.collect()
}

fn size(v: [f64; 3]) -> f64 {
    engine_core::math::hypot(engine_core::math::hypot(v[0], v[1]), v[2])
}

/// Largest gradient of the integration points, and where it is.
fn steepest(points: &[Vec<FlowPoint>], dim: usize) -> Value {
    let all = points.iter().enumerate();
    let all = all.flat_map(|(cell, list)| list.iter().map(move |p| (cell, p)));
    let largest = all.fold(None, |most: Option<(f64, usize, &FlowPoint)>, (cell, p)| {
        let own = size(p.gradient);
        match most {
            Some((largest, ..)) if largest >= own => most,
            _ => Some((own, cell, p)),
        }
    });
    largest.map_or(Value::Null, |(gradient, cell, p)| {
        json!({"gradient": gradient, "cell": cell, "position": plane(p.position, dim)})
    })
}

fn points(points: &[Vec<FlowPoint>], flow: &str, dim: usize) -> Value {
    let all = points.iter().enumerate();
    let all = all.flat_map(|(cell, list)| list.iter().map(move |p| (cell, p)));
    let each = all.map(|(cell, p)| {
        let mut point = json!({"cell": cell, "position": plane(p.position, dim),
            "gradient": plane(p.gradient, dim)});
        point[flow] = plane(p.flow, dim);
        point
    });
    json!(each.collect::<Vec<_>>())
}

pub(super) fn heat(
    heat: &Heat,
    body: &Body,
    cancel: &CancelToken,
    solved: &mut Solved,
) -> Result<Value, Failure> {
    let mut problem = HeatProblem::new(body.mesh.clone(), heat.materials(body)?)?;
    let mut runs = Vec::with_capacity(heat.runs.len());
    for Object(run) in &heat.runs {
        cancel.check()?;
        let mut result = json!({"run": run.id});
        let states = if run.intervals.is_empty() {
            let conditions = run.conditions(body)?.at(0.0);
            let steady = problem.steady(&conditions);
            let steady = steady.map_err(within(format!("In run {}", run.id)))?;
            vec![(json!({}), steady)]
        } else {
            let (states, largest) = in_time(run, body, &mut problem, cancel)?;
            result["largest"] = largest;
            states
        };
        let mut each = Vec::with_capacity(states.len());
        let mut kept = Vec::with_capacity(states.len());
        for (mut state, temperatures) in states {
            state["temperatures"] = json!(temperatures);
            if heat.points {
                let flows = problem.flows(&temperatures)?;
                state["points"] = points(&flows, "flux", body.dim());
            }
            each.push(state);
            kept.push(temperatures);
        }
        result["states"] = json!(each);
        runs.push(result);
        solved.temperatures.push(kept);
    }
    Ok(json!(runs))
}

type States = Vec<(Value, Vec<f64>)>;

/// State at the end of each interval, and the largest temperature of any step.
fn in_time(
    run: &Run,
    body: &Body,
    problem: &mut HeatProblem,
    cancel: &CancelToken,
) -> Result<(States, Value), Failure> {
    let place = within(format!("In run {}", run.id));
    let conditions = run.conditions(body)?;
    let count = body.mesh.nodes().len();
    let mut state = problem.initial_state(vec![run.initial.unwrap_or(0.0); count])?;
    let hottest = |state: &HeatState| {
        let nodes = state.temperatures.iter().copied().enumerate();
        let start = (0, f64::NEG_INFINITY);
        let (node, temperature) = nodes.fold(start, |a, b| if b.1 > a.1 { b } else { a });
        (temperature, node, state.time)
    };
    let mut largest = hottest(&state);
    let mut states = Vec::with_capacity(run.intervals.len());
    for Object(interval) in &run.intervals {
        for _ in 0..interval.count {
            cancel.check()?;
            let next = problem.advance(&state, interval.step, &|time| conditions.at(time));
            state = next.map_err(&place)?;
            let now = hottest(&state);
            if now.0 > largest.0 {
                largest = now;
            }
        }
        let head = json!({"interval": interval.id, "time": state.time});
        states.push((head, state.temperatures.clone()));
    }
    let (temperature, node, time) = largest;
    let largest = json!({"temperature": temperature, "node": node, "time": time});
    Ok((states, largest))
}
