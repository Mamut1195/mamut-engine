//! Runs `retainingWalls`: finds the state of each wall in each case, and compares it with the
//! ground. [`concrete`] compares the sections.
mod breakdown;
pub(super) mod concrete;
mod counterforts;
mod joints;
mod propped;
mod reinforced;

use super::concrete_members::Worst;
use super::foundations::compare;
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::foundations::{Bearing, ResistanceFactors};
use crate::input::Object;
use crate::retaining_walls::{Case, Factors, Model, Options, Wall};
use engine_core::math;
use engine_geo::bearing::{self, Method};
use engine_geo::footing::{self, Contact, Friction, Load, Plan, Pressure, SlidingInput};
use engine_geo::retaining::{combine, Action, Cause};

/// Horizontal forces under this part of the vertical one are what rounding leaves.
const ROUNDING: f64 = 1e-9;
/// Length of the wall for the capacity of the ground, which needs a finite one, m.
const LONG: f64 = 1e9;

/// A wall in one case, per metre.
struct State<'a> {
    from: &'a str,
    factors: &'a Factors,
    /// On the base, each action with its factor.
    loads: Vec<Load>,
    /// Their sum.
    total: Load,
    /// Positive toward the toe.
    horizontal: f64,
    /// `None` if the ground cannot balance the loads.
    contact: Option<Pressure>,
}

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
    let Some(Analysis::RetainingWalls {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent wall dispatch.").into());
    };
    let mut found = Vec::with_capacity(options.walls.len());
    for Object(wall) in &options.walls {
        cancel.check()?;
        let place = within(format!("In wall {}", wall.id));
        let model = wall.model().map_err(&place)?;
        let mut record = json!({"wall": wall.id, "coefficients": model.coefficients});
        let mut unstable = Vec::new();
        if !wall.strength.is_empty() {
            let states = states(options, &model, &wall.strength).map_err(&place)?;
            unstable = stability(&mut record, options, wall, &model, &states).map_err(&place)?;
            for case in joints::execute(&mut record, wall, &model, &states).map_err(&place)? {
                if !unstable.contains(&case) {
                    unstable.push(case);
                }
            }
            counterforts::execute(&mut record, wall, &model, &states).map_err(&place)?;
        }
        if let Some(Object(own)) = &wall.reinforcement {
            let found = reinforced::execute(options, wall, own, &model).map_err(&place)?;
            record["reinforcement"] = found.0;
            for case in found.1 {
                if !unstable.contains(&case) {
                    unstable.push(case);
                }
            }
        }
        if wall.breakdown {
            record["breakdown"] = breakdown::execute(options, wall, &model).map_err(&place)?;
        }
        if let Some(Object(asked)) = &wall.concrete {
            let (parts, fallen) = concrete::execute(options, asked, &model, &place, cancel)?;
            record["concrete"] = json!(parts);
            for case in fallen {
                if !unstable.contains(&case) {
                    unstable.push(case);
                }
            }
        }
        if !unstable.is_empty() {
            record["unstable"] = json!(unstable);
        }
        found.push(record);
    }
    let propped = propped::execute(options, cancel)?;
    step(cancel, progress, "retainingWalls", total - 1, total)?;
    if !options.walls.is_empty() {
        document["retaining_walls"] = json!(found);
    }
    if !propped.is_empty() {
        document["propped_walls"] = json!(propped);
    }
    Ok(())
}

fn states<'a>(
    options: &'a Options,
    model: &Model,
    names: &[String],
) -> Result<Vec<State<'a>>, EngineError> {
    let wall = &model.wall;
    let plan = wall.plan()?;
    let actions = model.with_loading(|loading| wall.base_actions(loading))?;
    let state = |name: &String| {
        let Case {
            id,
            factors: Object(factors),
        } = options.case(name)?;
        let sum = combine(&actions, |action| factors.of(action))?;
        let mut loads = Vec::with_capacity(2 * actions.len() + 1);
        for action in &actions {
            let factor = factors.of(action.action);
            loads.extend(
                [action.vertical_load(), action.horizontal_load()].map(|load| Load {
                    n: factor * load.n,
                    my: factor * load.my,
                    ..load
                }),
            );
        }
        let mut total = sum.load;
        let key = factors.passive() * model.on_key(0.0, factors.shaken())?.moment;
        total.my -= key;
        loads.push(Load {
            n: 0.0,
            my: -key,
            ..total
        });
        let pushed = sum.horizontal.abs() > ROUNDING * total.n.max(0.0);
        let contact = match plan.contact(total).map_err(within(format!("case {id}")))? {
            Contact::Pressed(pressure) => Some(pressure),
            Contact::NoEquilibrium(_) => None,
        };
        Ok(State {
            from: id,
            factors,
            loads,
            total,
            horizontal: if pushed { sum.horizontal } else { 0.0 },
            contact,
        })
    };
    names.iter().map(state).collect()
}

/// Compares the wall with the ground, and returns the cases that it cannot balance.
fn stability<'a>(
    record: &mut Value,
    options: &Options,
    wall: &Wall,
    model: &Model,
    states: &[State<'a>],
) -> Result<Vec<&'a str>, EngineError> {
    let ResistanceFactors {
        overturning,
        sliding,
        uplift,
        bearing,
    } = options.factors();
    let soil = wall.soil(options)?;
    let plan = model.wall.plan()?;
    let width = model.wall.width();
    let (mut pressed, mut lifted, mut tipped, mut slid, mut raised) =
        <(Worst, Worst, Worst, Worst, Worst)>::default();
    let ground = soil.and_then(|s| s.bearing.as_ref()).map(|b| &b.0);
    let methods = ground.map_or(Ok(vec![]), |b| b.methods(LONG))?;
    let mut capacities: Vec<Worst> = methods.iter().map(|_| Worst::default()).collect();
    let (mut cases, mut unstable) = (Vec::with_capacity(states.len()), Vec::new());
    for state in states {
        let from = state.from;
        let mut stands = state.contact.is_some();
        let resisted = passive(model, state)?;
        let mut case = json!({"case": from, "vertical": state.total.n,
            "horizontal": state.horizontal, "passive": resisted});
        if let Some(p) = &state.contact {
            case["from_toe"] = json!(p.resultant[0]);
            case["pressures"] = json!([p.at([0.0; 2]), p.at([width, 0.0])]);
            case["fraction"] = json!(p.contact_fraction);
            pressed.add(p.max, || {
                let mut at = json!({"from": from, "pressure": p.max, "from_toe": p.max_point[0]});
                if let Some(most) = soil.and_then(|s| s.pressure) {
                    at["utilization"] = json!(p.max / most);
                }
                at
            });
            lifted.add(
                -p.contact_fraction,
                || json!({"from": from, "fraction": p.contact_fraction}),
            );
        }
        cases.push(case);
        // The ends of the metre of wall are not edges.
        let edges = plan.overturning(&state.loads)?;
        for edge in edges.iter().filter(|edge| edge.from[0] == edge.to[0]) {
            let resisted = overturning * edge.resisting;
            stands &= compare(&mut tipped, from, edge.overturning, resisted);
        }
        let up = state.loads.iter().fold(0.0, |sum, l| sum - l.n.min(0.0));
        let down = state.loads.iter().fold(0.0, |sum, l| sum + l.n.max(0.0));
        stands &= compare(&mut raised, from, up, uplift * down);
        if let Some(Object(base)) = soil.and_then(|s| s.sliding.as_ref()) {
            let area = state.contact.map_or(0.0, |p| p.contact_area);
            let result = footing::sliding(&SlidingInput {
                horizontal: [state.horizontal, 0.0],
                normal: state.total.n.max(0.0),
                friction: Friction::Coefficient(base.friction),
                adhesion: base.adhesion,
                adhesion_area: area,
                passive: Some(resisted),
            })?;
            let resisted = sliding * result.resistance;
            stands &= compare(&mut slid, from, result.demand, resisted);
        }
        if let (Some(ground), Some(_)) = (ground, &state.contact) {
            for ((name, method), worst) in methods.iter().zip(&mut capacities) {
                let place = within(format!("case {from}, {name}"));
                let found = capacity(wall, ground, &plan, state, method.as_ref());
                let Some((pressure, area)) = found.map_err(place)? else {
                    stands = false;
                    continue;
                };
                let (demand, resisted) = (state.total.n, bearing * pressure * area);
                worst.add(demand / resisted, || {
                    json!({"method": name, "from": from, "pressure": pressure,
                        "area": area, "demand": demand, "resisted": resisted,
                        "utilization": demand / resisted})
                });
            }
        }
        if !stands {
            unstable.push(from);
        }
    }
    record["cases"] = json!(cases);
    pressed.write(record, "pressure");
    lifted.write(record, "contact");
    tipped.write(record, "overturning");
    slid.write(record, "sliding");
    raised.write(record, "uplift");
    let capacities = capacities.into_iter().filter_map(|w| Some(w.0?.1));
    let capacities: Vec<_> = capacities.collect();
    if !capacities.is_empty() {
        record["bearing"] = json!(capacities);
    }
    Ok(unstable)
}

/// Forces of a section of the stem in a case, per metre: compression, shear and moment, with the
/// signs of [`engine_geo::retaining::StemAction`].
fn in_stem(model: &Model, state: &State<'_>, height: f64) -> Result<[f64; 3], EngineError> {
    let wall = &model.wall;
    let depth = (wall.stem.height - height).max(0.0);
    let mut sum = [0.0; 3];
    for a in model.with_loading(|loading| wall.stem_actions(loading, depth))? {
        let factor = state.factors.of(a.action);
        for (sum, own) in sum.iter_mut().zip([a.axial, a.shear, a.moment]) {
            *sum += factor * own;
        }
    }
    Ok(sum)
}

/// Force of the ground in front against the sliding, if the wall moves toward it.
fn passive(model: &Model, state: &State<'_>) -> Result<f64, EngineError> {
    if state.horizontal > 0.0 {
        model.against_sliding(state.factors.shaken())
    } else {
        Ok(0.0)
    }
}

/// Ultimate pressure on the effective width, and that width, m²/m; `None` if the wall slides
/// first.
fn capacity(
    wall: &Wall,
    data: &Bearing,
    plan: &Plan,
    state: &State<'_>,
    method: &dyn Method,
) -> Result<Option<(f64, f64)>, EngineError> {
    let absent = || EngineError::new("ENG-E-0012", "Validation missed the bearing of a soil.");
    let area = plan.effective_rectangle(state.total)?.ok_or_else(absent)?;
    let ground = data.soil(wall.overburden.ok_or_else(absent)?)?;
    let (normal, horizontal) = (state.total.n, state.horizontal.abs());
    let slides = normal * math::tan(ground.friction_angle) + area.b * ground.base_adhesion;
    if data.slid(method, horizontal, slides) {
        return Ok(None);
    }
    let case = bearing::Case {
        footing: bearing::Footing {
            width: area.b,
            length: LONG,
            full_width: plan.area(),
            depth: wall.depth.ok_or_else(absent)?,
            base_tilt: 0.0,
            ground_slope: 0.0,
        },
        soil: ground,
        load: bearing::Load {
            vertical: normal * LONG,
            along_width: horizontal * LONG,
            along_length: 0.0,
        },
    };
    Ok(Some((data.ultimate(method, &case, state.from)?, area.b)))
}
