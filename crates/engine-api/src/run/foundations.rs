//! Takes the reactions of the finished analysis to the base of each footing of `foundations`
//! and compares them with the ground.
//!
//! [`states`] serves the concrete of the footings too.
use super::concrete_members::forces::{number, results};
use super::concrete_members::Worst;
use super::*;
use crate::concrete_sections::within;
use crate::foundations::{Footing, Options, Settlement, Sliding as Base, Soil};
use crate::input::Object;
use engine_core::math;
use engine_geo::bearing::{self, Case};
use engine_geo::footing::{
    largest_in_box, sliding, Contact, Friction, Load, Plan, Point, Pressure, Sliding, SlidingInput,
};
use engine_geo::settlement::{self, Ground};
use std::collections::btree_map::{BTreeMap, Entry};

/// Horizontal forces under this part of the vertical one are what rounding leaves.
const ROUNDING: f64 = 1e-9;

/// What a column gives to its footing, and what the ground gives back.
#[derive(Clone, Copy)]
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

    /// Horizontal force on the ground without what rounding leaves, N.
    fn push(&self) -> [f64; 2] {
        let [x, y] = self.horizontal;
        if math::hypot(x, y) > ROUNDING * self.normal().max(0.0) {
            self.horizontal
        } else {
            [0.0; 2]
        }
    }
}

fn load(n: f64, mx: f64, my: f64, about: Point) -> Load {
    Load { n, mx, my, about }
}

/// Grows with the demand; infinite in a state that fails with no finite value.
type Demand<'c> = dyn Fn(&State<'_>) -> Result<f64, EngineError> + 'c;

/// Something to compare whose largest value may be between the extremes of a spectrum.
pub(super) struct Check<'c> {
    value: Box<Demand<'c>>,
    /// Its largest value is at the extremes while the whole base touches the ground, because
    /// the pressure is linear then.
    linear: bool,
}

impl<'c> Check<'c> {
    pub fn new(linear: bool, value: impl Fn(&State<'_>) -> Result<f64, EngineError> + 'c) -> Self {
        Self {
            value: Box::new(value),
            linear,
        }
    }
}

/// Every state of a footing in some cases. The extremes of a spectrum do not act together, so
/// each combination of those of the five forces is one. Some checks are worse between them:
/// each of `checks` adds the state where the search finds it largest, if it is not one of those.
pub(super) fn states<'a>(
    document: &Value,
    options: &Options,
    footing: &Footing,
    plan: &Plan,
    names: &'a [String],
    checks: &[Check<'_>],
) -> Result<Vec<State<'a>>, Failure> {
    let mut states = Vec::new();
    for from in names {
        let weight = footing.weight * options.weight_factor(from);
        let own = weight - footing.water_pressure * plan.area();
        let mut ends = Vec::with_capacity(2);
        for (case, _) in results(document, from)? {
            let mut nodes = case["nodes"].as_array().into_iter().flatten();
            let node = nodes.find(|n| n["id"] == footing.node).ok_or_else(|| {
                let text = format!("{from} has no reaction of node {}.", footing.node);
                EngineError::new("ENG-E-0012", text)
            })?;
            let reaction = |i: usize| number(&node["reactions"][i]);
            // The footing takes the opposite of the reactions. The search wants the vertical
            // force on the ground first.
            let [fx, fy, mx, my] = [0, 1, 3, 4].map(|i| 0.0 - reaction(i));
            ends.push([reaction(2) + own, fx, fy, mx, my]);
        }
        let at = |forces| state(footing, plan, from, weight, forces);
        let [one, other] = ends.as_slice() else {
            for forces in ends {
                states.push(at(forces)?);
            }
            continue;
        };
        let first = states.len();
        for v in 0..32 {
            states.push(at(std::array::from_fn(|k| ends[v >> k & 1][k]))?);
        }
        let whole = |s: &State<'_>| s.contact.is_some_and(|p| p.contact_fraction >= 1.0);
        let linear = states[first..].iter().all(whole);
        let min = std::array::from_fn(|k| one[k].min(other[k]));
        let max = std::array::from_fn(|k| one[k].max(other[k]));
        // Every search starts from the same points, and the contact takes most of the time.
        let mut known = BTreeMap::new();
        for check in checks.iter().filter(|c| !(linear && c.linear)) {
            let found = largest_in_box(min, max, |forces| {
                let state = match known.entry(forces.map(f64::to_bits)) {
                    Entry::Occupied(entry) => *entry.into_mut(),
                    Entry::Vacant(entry) => *entry.insert(at(forces)?),
                };
                (check.value)(&state)
            })?;
            if found.value > found.at_vertices {
                states.push(at(found.at)?);
            }
        }
    }
    Ok(states)
}

/// `forces` are the vertical one on the ground, and `Fx, Fy, Mx, My` of the column in the axes
/// of the model.
fn state<'a>(
    footing: &Footing,
    plan: &Plan,
    from: &'a str,
    weight: f64,
    forces: [f64; 5],
) -> Result<State<'a>, EngineError> {
    let axes = footing.axes()?;
    let buoyancy = footing.water_pressure * plan.area();
    let own = weight - buoyancy;
    let [normal, fx, fy, mx, my] = forces;
    let turn = |v: [f64; 2]| [0, 1].map(|i| axes[i][0] * v[0] + axes[i][1] * v[1]);
    let horizontal = turn([fx, fy]);
    let [mx, my] = turn([mx, my]);
    let t = footing.thickness;
    let column = load(
        normal - own,
        mx - t * horizontal[1],
        my + t * horizontal[0],
        [0.0; 2],
    );
    let [x, y] = footing.offset;
    let whole = load(normal, column.mx - y * own, column.my + x * own, [0.0; 2]);
    let contact = match plan.contact(whole)? {
        Contact::Pressed(pressure) => Some(pressure),
        Contact::NoEquilibrium(_) => None,
    };
    Ok(State {
        from,
        column,
        horizontal,
        weight,
        buoyancy,
        contact,
    })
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
            stability(&mut record, options, footing, &plan, document)?;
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
    document: &Value,
) -> Result<(), Failure> {
    let factors = options.factors();
    let soil = footing.soil(options)?;
    let (mut pressed, mut lifted, mut tipped, mut slid, mut raised) =
        <(Worst, Worst, Worst, Worst, Worst)>::default();
    let methods = match soil.and_then(|s| s.bearing.as_ref()) {
        Some(Object(bearing)) => bearing.methods(footing.size[0].max(footing.size[1]))?,
        None => vec![],
    };
    let base = soil.and_then(|s| s.sliding.as_ref()).map(|s| &s.0);
    // The extremes of a spectrum are enough for the rest, which ENG-GEO-015 proves.
    let mut checks = Vec::new();
    if let Some(base) = base.filter(|b| b.adhesion > 0.0) {
        checks.push(Check::new(true, move |state| {
            let result = slide(footing, base, state)?;
            Ok(share(result.demand, result.resistance))
        }));
    }
    if let Some(soil) = soil {
        for (name, method) in &methods {
            checks.push(Check::new(false, move |state| {
                if state.contact.is_none() {
                    return Ok(f64::INFINITY);
                }
                let found = capacity(footing, soil, plan, state, method.as_ref()).map_err(
                    within(format!("In footing {}, {}, {name}", footing.id, state.from)),
                )?;
                Ok(found.map_or(f64::INFINITY, |(pressure, area)| {
                    share(state.normal(), pressure * area)
                }))
            }));
        }
    }
    let states = states(document, options, footing, plan, &footing.strength, &checks)?;
    let mut capacities: Vec<Worst> = methods.iter().map(|_| Worst::default()).collect();
    let mut unstable: Vec<&str> = Vec::new();
    for state in &states {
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
        if let Some(base) = base {
            let result = slide(footing, base, state)?;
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
                match capacity(footing, soil, plan, state, method.as_ref()).map_err(place)? {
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

/// A demand over what resists it, infinite if nothing does.
fn share(demand: f64, resisted: f64) -> f64 {
    if demand <= 0.0 {
        0.0
    } else if resisted > 0.0 {
        demand / resisted
    } else {
        f64::INFINITY
    }
}

fn slide(footing: &Footing, base: &Base, state: &State<'_>) -> Result<Sliding, EngineError> {
    sliding(&SlidingInput {
        horizontal: state.push(),
        normal: state.normal().max(0.0),
        friction: Friction::Coefficient(base.friction),
        adhesion: base.adhesion,
        adhesion_area: state.contact.map_or(0.0, |p| p.contact_area),
        passive: Some(footing.passive),
    })
}

/// Ultimate pressure on the effective area, and that area; `None` if the footing slides first.
fn capacity(
    footing: &Footing,
    soil: &Soil,
    plan: &Plan,
    state: &State<'_>,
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
    let horizontal = state.push();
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
            let states = states(document, options, footing, &plan, one, &[])?;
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
