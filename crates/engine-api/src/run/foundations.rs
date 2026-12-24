//! Takes the reactions of the finished analysis to the base of each footing of `foundations`
//! and compares them with the ground.
//!
//! [`states`] serves the concrete of the footings too.
use super::concrete_members::forces::{number, results};
use super::concrete_members::Worst;
use super::*;
use crate::concrete_sections::within;
use crate::foundations::{Footing, Options, Settlement, Soil};
use crate::input::Object;
use engine_core::math;
use engine_geo::bearing::{self, Case};
use engine_geo::footing::{sliding, Contact, Friction, Load, Plan, Point, Pressure, SlidingInput};
use engine_geo::settlement::{self, Ground};

/// Horizontal forces under this part of the vertical one are what rounding leaves.
const ROUNDING: f64 = 1e-9;

/// What a column gives to its footing, and what the ground gives back.
pub(super) struct State<'a> {
    pub from: &'a str,
    /// At the base and about the node.
    pub column: Load,
    pub horizontal: [f64; 2],
    /// Weight with its factor, N.
    pub weight: f64,
    /// Of the water under the whole base, N.
    pub buoyancy: f64,
    /// `None` if the ground cannot balance the loads.
    pub contact: Option<Pressure>,
}

impl State<'_> {
    /// Vertical force between the footing and the ground, N.
    fn normal(&self) -> f64 {
        self.column.n + self.weight - self.buoyancy
    }
}

fn load(n: f64, mx: f64, my: f64, about: Point) -> Load {
    Load { n, mx, my, about }
}

/// Every state of a footing in some cases. The extremes of a spectrum do not act together, so
/// each combination of those of the five forces is one. It is on the safe side while the whole
/// base touches the ground, because the pressure is linear then.
pub(super) fn states<'a>(
    document: &Value,
    options: &Options,
    footing: &Footing,
    plan: &Plan,
    names: &'a [String],
) -> Result<Vec<State<'a>>, Failure> {
    let axes = footing.axes()?;
    let buoyancy = footing.water_pressure * plan.area();
    let mut states = Vec::new();
    for from in names {
        let weight = footing.weight * options.weight_factor(from);
        let mut ends = Vec::with_capacity(2);
        for (case, _) in results(document, from)? {
            let mut nodes = case["nodes"].as_array().into_iter().flatten();
            let node = nodes.find(|n| n["id"] == footing.node).ok_or_else(|| {
                let text = format!("{from} has no reaction of node {}.", footing.node);
                EngineError::new("ENG-E-0012", text)
            })?;
            ends.push([0, 1, 2, 3, 4].map(|i| number(&node["reactions"][i])));
        }
        let count = if ends.len() == 1 { 1 } else { 32 };
        for v in 0..count {
            // The footing takes the opposite of the reactions.
            let given: [f64; 5] = std::array::from_fn(|k| 0.0 - ends[v >> k & 1][k]);
            let turn = |v: [f64; 2]| [0, 1].map(|i| axes[i][0] * v[0] + axes[i][1] * v[1]);
            let horizontal = turn([given[0], given[1]]);
            let [mx, my] = turn([given[3], given[4]]);
            let t = footing.thickness;
            let column = load(
                0.0 - given[2],
                mx - t * horizontal[1],
                my + t * horizontal[0],
                [0.0; 2],
            );
            let [x, y] = footing.offset;
            let own = weight - buoyancy;
            let whole = load(
                column.n + own,
                column.mx - y * own,
                column.my + x * own,
                [0.0; 2],
            );
            let contact = match plan.contact(whole)? {
                Contact::Pressed(pressure) => Some(pressure),
                Contact::NoEquilibrium(_) => None,
            };
            states.push(State {
                from,
                column,
                horizontal,
                weight,
                buoyancy,
                contact,
            });
        }
    }
    Ok(states)
}

/// Compares a demand with what resists it, unless there is none. False if nothing does.
fn compare(worst: &mut Worst, from: &str, demand: f64, resisted: f64) -> bool {
    if demand > 0.0 && resisted > 0.0 {
        let share = demand / resisted;
        worst.add(
            share,
            || json!({"from": from, "demand": demand, "resisted": resisted, "utilization": share}),
        );
    }
    demand <= 0.0 || resisted > 0.0
}

/// Adds `footings` to a document with the results.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<(), Failure> {
    let mut found = Vec::with_capacity(options.footings.len());
    for Object(footing) in &options.footings {
        cancel.check()?;
        let mut record = json!({"footing": footing.id});
        if !footing.strength.is_empty() {
            let plan = footing.plan()?;
            let states = states(document, options, footing, &plan, &footing.strength)?;
            stability(&mut record, options, footing, &plan, &states)?;
        }
        found.push(record);
    }
    if let Some(Object(settlement)) = &options.settlement {
        settle(e, options, settlement, cancel, document, &mut found)?;
    }
    document["footings"] = json!(found);
    Ok(())
}

fn stability(
    record: &mut Value,
    options: &Options,
    footing: &Footing,
    plan: &Plan,
    states: &[State<'_>],
) -> Result<(), Failure> {
    let factors = options.factors();
    let soil = footing.soil(options)?;
    let (mut pressed, mut lifted, mut tipped, mut slid, mut raised) =
        <(Worst, Worst, Worst, Worst, Worst)>::default();
    let methods = match soil.and_then(|s| s.bearing.as_ref()) {
        Some(Object(bearing)) => bearing.methods(footing.size[0].max(footing.size[1]))?,
        None => vec![],
    };
    let mut capacities: Vec<Worst> = methods.iter().map(|_| Worst::default()).collect();
    let mut unstable: Vec<&str> = Vec::new();
    for state in states {
        let from = state.from;
        let center = footing.offset;
        let mut stands = state.contact.is_some();
        if let Some(p) = &state.contact {
            pressed.add(p.max, || {
                let mut at = json!({"from": from, "pressure": p.max, "point": p.max_point});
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
        // What a code factors apart goes apart.
        let actions = [
            load(state.weight, 0.0, 0.0, center),
            load(-state.buoyancy, 0.0, 0.0, center),
            load(state.column.n, 0.0, 0.0, [0.0; 2]),
            load(0.0, state.column.mx, state.column.my, [0.0; 2]),
        ];
        for edge in plan.overturning(&actions)? {
            let resisted = factors.overturning * edge.resisting;
            stands &= compare(&mut tipped, from, edge.overturning, resisted);
        }
        let holds = state.weight + state.column.n.max(0.0);
        let pull = (-state.column.n).max(0.0);
        let uplift = plan.uplift(holds, footing.water_pressure, pull)?;
        stands &= compare(
            &mut raised,
            from,
            uplift.demand,
            factors.uplift * uplift.resistance,
        );
        let normal = state.normal().max(0.0);
        let [hx, hy] = state.horizontal;
        let horizontal = if math::hypot(hx, hy) > ROUNDING * normal {
            state.horizontal
        } else {
            [0.0; 2]
        };
        if let Some(Object(s)) = soil.and_then(|s| s.sliding.as_ref()) {
            let result = sliding(&SlidingInput {
                horizontal,
                normal,
                friction: Friction::Coefficient(s.friction),
                adhesion: s.adhesion,
                adhesion_area: state.contact.map_or(0.0, |p| p.contact_area),
                passive: Some(footing.passive),
            })?;
            stands &= compare(
                &mut slid,
                from,
                result.demand,
                factors.sliding * result.resistance,
            );
        }
        if let (Some(soil), Some(_)) = (soil, &state.contact) {
            for ((name, method), worst) in methods.iter().zip(&mut capacities) {
                let place = within(format!("In footing {}, {from}, {name}", footing.id));
                match capacity(footing, soil, plan, state, horizontal, method.as_ref())
                    .map_err(place)?
                {
                    Some((pressure, area)) => {
                        let resisted = factors.bearing * pressure * area;
                        worst.add(normal / resisted, || {
                            json!({"method": name, "from": from, "pressure": pressure,
                                "area": area, "demand": normal, "resisted": resisted,
                                "utilization": normal / resisted})
                        });
                    }
                    None => stands = false,
                }
            }
        }
        if !stands && !unstable.contains(&from) {
            unstable.push(from);
        }
    }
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
    if !unstable.is_empty() {
        record["unstable"] = json!(unstable);
    }
    Ok(())
}

/// Ultimate pressure on the effective area, and that area; `None` if the footing slides first.
fn capacity(
    footing: &Footing,
    soil: &Soil,
    plan: &Plan,
    state: &State<'_>,
    horizontal: [f64; 2],
    method: &dyn bearing::Method,
) -> Result<Option<(f64, f64)>, EngineError> {
    let absent = || EngineError::new("ENG-E-0012", "Validation missed the bearing of a soil.");
    let Object(data) = soil.bearing.as_ref().ok_or_else(absent)?;
    let own = state.weight - state.buoyancy;
    let [x, y] = footing.offset;
    let c = state.column;
    let whole = load(c.n + own, c.mx - y * own, c.my + x * own, [0.0; 2]);
    let area = plan.effective_rectangle(whole)?.ok_or_else(absent)?;
    let normal = state.normal();
    let ground = data.soil(footing.overburden.ok_or_else(absent)?)?;
    let slides = normal * math::tan(ground.friction_angle) + area.area * ground.base_adhesion;
    let inclined = math::hypot(horizontal[0], horizontal[1]);
    if inclined > slides && matches!(method.name(), "HansenGeneral" | "Vesic") {
        return Ok(None);
    }
    let turned = area.b > area.l;
    let order = |[a, b]: [f64; 2]| if turned { [b, a] } else { [a, b] };
    let [width, length] = order([area.b, area.l]);
    let [full_width, _] = order(footing.size);
    let [along_width, along_length] = order(horizontal);
    let case = Case {
        footing: bearing::Footing {
            width,
            length,
            full_width,
            depth: footing.depth.ok_or_else(absent)?,
            base_tilt: 0.0,
            ground_slope: 0.0,
        },
        soil: ground,
        load: bearing::Load {
            vertical: normal,
            along_width,
            along_length,
        },
    };
    let reductions = data.reductions(state.from, &case)?;
    let found = method.capacity(&case)?.reduced(&reductions)?;
    Ok(Some((found.ultimate, area.area)))
}

/// Settlement at the center of each footing under all of them, and the largest slope toward
/// another one in the same case.
fn settle(
    e: &input::Execution,
    options: &Options,
    settlement: &Settlement,
    cancel: &CancelToken,
    document: &Value,
    found: &mut [Value],
) -> Result<(), Failure> {
    let absent = || EngineError::new("ENG-E-0012", "Validation missed the ground of a footing.");
    let count = options.footings.len();
    let mut largest: Vec<Worst> = (0..count).map(|_| Worst::default()).collect();
    let mut steepest: Vec<Worst> = (0..count).map(|_| Worst::default()).collect();
    for from in &settlement.service {
        let mut loaded = Vec::with_capacity(count);
        for Object(footing) in &options.footings {
            let plan = footing.plan()?;
            let one = std::slice::from_ref(from);
            let states = states(document, options, footing, &plan, one)?;
            let [state] = states.as_slice() else {
                let text = format!(
                    "foundations: settlement needs forces that act together, and those of {from} do not."
                );
                return Err(EngineError::new("ENG-E-0010", text).into());
            };
            let [x, y] = footing.center(e)?;
            let [width_x, width_y] = footing.sides()?.ok_or_else(absent)?;
            // What the ground already carried does not settle it.
            let before = footing.overburden.ok_or_else(absent)?;
            loaded.push(settlement::Footing {
                x,
                y,
                width_x,
                width_y,
                pressure: (state.normal() / plan.area() - before).max(0.0),
            });
        }
        let first = options.footings[0].0.overburden;
        let settled = if options.footings.iter().all(|f| f.0.overburden == first) {
            // One ground for all of them shares most of the work.
            cancel.check()?;
            let profile = settlement.profile(first.ok_or_else(absent)?);
            let ground = Ground::new(settlement.layers()?, &profile, 0.0)?;
            let place = within(format!("In {from}"));
            ground.under_footings(&loaded).map_err(place)?
        } else {
            let mut settled = Vec::with_capacity(count);
            for (Object(footing), own) in options.footings.iter().zip(&loaded) {
                cancel.check()?;
                let profile = settlement.profile(footing.overburden.ok_or_else(absent)?);
                let ground = Ground::new(settlement.layers()?, &profile, 0.0)?;
                let place = within(format!("In footing {}, {from}", footing.id));
                settled.push(ground.settlement_at(&loaded, own.x, own.y).map_err(place)?);
            }
            settled
        };
        for (i, own) in settled.iter().enumerate() {
            largest[i].add(own.total, || {
                json!({"from": from, "pressure": loaded[i].pressure, "immediate": own.immediate,
                    "consolidation": own.consolidation, "total": own.total})
            });
            for (j, other) in settled.iter().enumerate().filter(|(j, _)| *j != i) {
                let slope = own.differential(other)?;
                steepest[i].add(slope.angular_distortion, || {
                    json!({"from": from, "other": options.footings[j].0.id,
                        "settlement": slope.settlement, "distance": slope.distance,
                        "slope": slope.angular_distortion})
                });
            }
        }
    }
    for ((record, total), slope) in found.iter_mut().zip(largest).zip(steepest) {
        total.write(record, "settlement");
        slope.write(record, "distortion");
    }
    Ok(())
}
