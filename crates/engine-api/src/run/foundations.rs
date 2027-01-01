//! Takes the reactions of the finished analysis to the base of each footing of `foundations`
//! and compares them with the ground. Its groups of piles are in [`super::piles`].
//!
//! [`states`] serves the concrete of the footings too.
use super::concrete_members::forces::{number, results};
use super::concrete_members::Worst;
use super::*;
use crate::concrete_sections::within;
use crate::foundations::{
    place, Footing, Options, ResistanceFactors, Settlement, Sliding as Base, Soil,
};
use crate::input::Object;
use engine_core::math;
use engine_geo::bearing::{self, Case};
use engine_geo::footing::{
    largest_in_box, largest_in_wide_box, sliding, Contact, EdgeMoments, Friction, Load, Plan,
    Point, Pressure, Sliding, SlidingInput, StrapFooting, StrapLine, Straps, Uplift,
};
use engine_geo::settlement::{self, Ground};
use std::collections::btree_map::{BTreeMap, Entry};

/// Horizontal forces under this part of the vertical one are what rounding leaves.
const ROUNDING: f64 = 1e-9;
/// Length of a strip for the capacity of the ground, which needs a finite one, m.
const LONG: f64 = 1e9;

/// What the columns give to their footing, and what the ground gives back.
#[derive(Clone)]
pub(super) struct State<'a> {
    pub from: &'a str,
    /// At the base, each about its own node. With straps, what they leave to the footing.
    pub columns: Vec<Load>,
    /// All of them about the first node.
    pub column: Load,
    pub horizontal: [f64; 2],
    /// Weight with its factor, N.
    pub weight: f64,
    /// Of the water under the whole base, N.
    pub buoyancy: f64,
    /// `None` if the ground cannot balance the loads.
    pub contact: Option<Pressure>,
    /// The straps of its group, if it has any and the ground holds all their footings.
    pub straps: Option<Straps>,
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
    /// the pressure is linear then. With several columns, it is itself linear, or a quotient.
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

/// A footing with the places of its columns.
struct Seat<'e> {
    footing: &'e Footing,
    plan: Plan,
    axes: [[f64; 3]; 3],
    /// Nodes of the columns from the first one, in the axes of the footing.
    spots: Vec<Point>,
}

/// Forces that a column gives: the vertical one, `Fx`, `Fy`, `Mx`, and `My`.
const FORCES: usize = 5;

impl<'e> Seat<'e> {
    fn new(e: &input::Execution, footing: &'e Footing) -> Result<Self, EngineError> {
        Ok(Self {
            footing,
            plan: footing.plan()?,
            axes: footing.axes()?,
            spots: footing.spots(e)?,
        })
    }

    /// Weight with its factor less the pressure of the water, N.
    fn own(&self, options: &Options, from: &str) -> f64 {
        self.footing.weight * options.weight_factor(from)
            - self.footing.water_pressure * self.plan.area()
    }

    /// Forces of its columns in the axes of the model. That on the ground comes first: the
    /// vertical force of the first column has what the footing itself adds.
    fn read(&self, case: &Value, from: &str, own: f64) -> Result<Vec<f64>, EngineError> {
        let mut forces = Vec::with_capacity(FORCES * self.spots.len());
        for (k, id) in self.footing.nodes().enumerate() {
            let mut nodes = case["nodes"].as_array().into_iter().flatten();
            let node = nodes.find(|n| n["id"] == id).ok_or_else(|| {
                let text = format!("{from} has no reaction of node {id}.");
                EngineError::new("ENG-E-0012", text)
            })?;
            let reaction = |i: usize| number(&node["reactions"][i]);
            // The footing takes the opposite of the reactions.
            let [fx, fy, mx, my] = [0, 1, 3, 4].map(|i| 0.0 - reaction(i));
            let own = if k == 0 { own } else { 0.0 };
            forces.extend([reaction(2) + own, fx, fy, mx, my]);
        }
        Ok(forces)
    }

    /// Each column at the base about its node, in the axes of the footing, and all their
    /// horizontal force.
    fn columns(&self, own: f64, forces: &[f64]) -> (Vec<Load>, [f64; 2]) {
        let turn = |v: [f64; 2]| [0, 1].map(|i| self.axes[i][0] * v[0] + self.axes[i][1] * v[1]);
        let t = self.footing.thickness;
        let mut horizontal = [0.0; 2];
        let mut columns = Vec::with_capacity(self.spots.len());
        for (k, f) in forces.chunks_exact(FORCES).enumerate() {
            let n = if k == 0 { f[0] - own } else { f[0] };
            let push = turn([f[1], f[2]]);
            let [mx, my] = turn([f[3], f[4]]);
            horizontal = [horizontal[0] + push[0], horizontal[1] + push[1]];
            columns.push(load(n, mx - t * push[1], my + t * push[0], [0.0; 2]));
        }
        (columns, horizontal)
    }

    /// What its straps see, in the axes of the model. `half` is the size of its column.
    fn strapped(
        &self,
        e: &input::Execution,
        own: f64,
        f: &[f64],
        half: [f64; 2],
    ) -> Result<StrapFooting, EngineError> {
        let [x, y, _] = place(e, self.footing.node)?;
        let t = self.footing.thickness;
        let column = load(f[0] - own, f[3] - t * f[2], f[4] + t * f[1], [x, y]);
        let weight = own / self.plan.area();
        self.footing.strapped(e, column, half, weight)
    }
}

/// A footing ready to take the reactions, with those that straps join to it.
pub(super) struct Site<'e> {
    e: &'e input::Execution,
    options: &'e Options,
    /// The footings that straps join, or the footing alone.
    seats: Vec<Seat<'e>>,
    /// Which of them is this one.
    index: usize,
    /// The straps between them, with their weight without factor.
    lines: Vec<StrapLine>,
    /// Half the sides of the column of each one, which only the concrete of a strap needs.
    halves: Vec<[f64; 2]>,
}

impl<'e> Site<'e> {
    pub fn new(
        e: &'e input::Execution,
        options: &'e Options,
        footing: &'e Footing,
    ) -> Result<Self, EngineError> {
        let (mut all, lines) = options.joined(&options.group(&footing.id))?;
        if all.is_empty() {
            all.push(footing);
        }
        let index = all.iter().position(|f| f.id == footing.id);
        let halves = vec![[0.0; 2]; all.len()];
        let seats = all.into_iter().map(|footing| Seat::new(e, footing));
        Ok(Self {
            e,
            options,
            seats: seats.collect::<Result<_, _>>()?,
            index: index.unwrap_or(0),
            lines,
            halves,
        })
    }

    /// The first footing of a strap, with half the sides of the columns of both, and the place
    /// of the strap in [`State::straps`].
    pub fn of_strap(
        e: &'e input::Execution,
        options: &'e Options,
        strap: &crate::foundations::Strap,
        halves: [[f64; 2]; 2],
    ) -> Result<(Self, usize), EngineError> {
        let first = &strap.footings[0];
        let mut site = Self::new(e, options, options.footing(first)?)?;
        let group = options.group(first);
        let place = group.iter().position(|s| s.id == strap.id);
        let place =
            place.ok_or_else(|| EngineError::new("ENG-E-0012", "Validation missed a strap."))?;
        for (footing, half) in site.lines[place].footings.into_iter().zip(halves) {
            site.halves[footing] = half;
        }
        Ok((site, place))
    }

    pub fn footing(&self) -> &'e Footing {
        self.seats[self.index].footing
    }

    pub fn plan(&self) -> &Plan {
        &self.seats[self.index].plan
    }

    pub fn spots(&self) -> &[Point] {
        &self.seats[self.index].spots
    }

    /// Whether the forces of several columns load it.
    pub fn is_wide(&self) -> bool {
        self.seats.len() > 1 || self.spots().len() > 1
    }

    /// Every state of the footing in some cases. The extremes of a spectrum do not act
    /// together. With one column, each combination of those of its five forces is a state; some
    /// checks are worse between them, and each of `checks` adds the state where the search finds
    /// it largest, if it is not one of those. With several columns the combinations are too many:
    /// the states are those where some check is largest.
    pub fn states<'a>(
        &self,
        document: &Value,
        names: &'a [String],
        checks: &[Check<'_>],
    ) -> Result<Vec<State<'a>>, Failure> {
        let mut states = Vec::new();
        for from in names {
            let own = self.seats.iter().map(|seat| seat.own(self.options, from));
            let own: Vec<f64> = own.collect();
            let mut ends = Vec::with_capacity(2);
            for (case, _) in results(document, from)? {
                let mut forces = Vec::new();
                for (seat, own) in self.seats.iter().zip(&own) {
                    let place = within(format!("In footing {}", seat.footing.id));
                    forces.extend(seat.read(case, from, *own).map_err(place)?);
                }
                ends.push(forces);
            }
            let at = |forces: &[f64]| self.state(from, &own, forces);
            let [one, other] = ends.as_slice() else {
                for forces in ends {
                    states.push(at(&forces)?);
                }
                continue;
            };
            let pairs = || one.iter().zip(other);
            let min: Vec<f64> = pairs().map(|(a, b)| a.min(*b)).collect();
            let max: Vec<f64> = pairs().map(|(a, b)| a.max(*b)).collect();
            // Every search starts from the same points, and the contact takes most of the time.
            let mut known = BTreeMap::new();
            let mut look = |check: &Check<'_>, forces: &[f64]| {
                let key: Vec<u64> = forces.iter().map(|f| f.to_bits()).collect();
                let state = match known.entry(key) {
                    Entry::Occupied(entry) => &*entry.into_mut(),
                    Entry::Vacant(entry) => &*entry.insert(at(forces)?),
                };
                (check.value)(state)
            };
            let whole = |s: &State<'_>| s.contact.is_some_and(|p| p.contact_fraction >= 1.0);
            let (Ok(low), Ok(high)) = (
                <[f64; FORCES]>::try_from(min.as_slice()),
                <[f64; FORCES]>::try_from(max.as_slice()),
            ) else {
                let corners = self.pressures(-1.0);
                let mut linear = true;
                let mut places = Vec::new();
                for corner in &corners {
                    let look = |f: &[f64]| look(corner, f);
                    let (least, place) = largest_in_wide_box(&min, &max, true, &[], look)?;
                    let state = at(&place)?;
                    linear &= least < 0.0 && whole(&state);
                    states.push(state);
                    places.push(place);
                }
                for check in checks {
                    let vertices = linear && check.linear;
                    let look = |f: &[f64]| look(check, f);
                    let (_, place) = largest_in_wide_box(&min, &max, vertices, &places, look)?;
                    states.push(at(&place)?);
                    places.push(place);
                }
                continue;
            };
            let first = states.len();
            for v in 0..1usize << FORCES {
                let vertex: Vec<f64> = (0..FORCES).map(|k| ends[v >> k & 1][k]).collect();
                states.push(at(&vertex)?);
            }
            let linear = states[first..].iter().all(whole);
            for check in checks.iter().filter(|c| !(linear && c.linear)) {
                let found = largest_in_box(low, high, |forces| look(check, &forces))?;
                if found.value > found.at_vertices {
                    states.push(at(&found.at)?);
                }
            }
        }
        Ok(states)
    }

    /// The pressure at each corner of the plan, with a sign.
    fn pressures(&self, sign: f64) -> Vec<Check<'_>> {
        let corners = self.plan().vertices().iter();
        let check = |&[x, y]: &Point| {
            Check::new(true, move |state| {
                Ok(state.contact.map_or(f64::INFINITY, |p| {
                    sign * (p.plane.a + p.plane.b * x + p.plane.c * y)
                }))
            })
        };
        corners.map(check).collect()
    }

    /// `forces` are those of [`Seat::read`] for each footing.
    fn state<'a>(
        &self,
        from: &'a str,
        own: &[f64],
        forces: &[f64],
    ) -> Result<State<'a>, EngineError> {
        let seat = &self.seats[self.index];
        let first: usize = self.seats[..self.index]
            .iter()
            .map(|s| FORCES * s.spots.len())
            .sum();
        let forces_own = &forces[first..first + FORCES * seat.spots.len()];
        let own_weight = own[self.index];
        let (mut columns, horizontal) = seat.columns(own_weight, forces_own);
        if seat.footing.strip {
            let (column, [width, length]) = (&mut columns[0], seat.footing.size);
            // What the push along the wall adds down to the base goes to the ends of the wall.
            let lever = seat.footing.thickness * horizontal[1];
            let given = std::mem::take(&mut column.mx) + lever;
            let carried = column.n.abs() * width.max(length) + column.my.abs() + lever.abs();
            if given.abs() > ROUNDING * carried {
                return Err(EngineError::new(
                    "ENG-E-0010",
                    format!(
                        "In footing {}: a `strip` cannot take the moment along its wall that {from} leaves at its base, {:.4e} N·m. Give the whole footing, without `strip`.",
                        seat.footing.id, given
                    ),
                ));
            }
        }
        let mut normal: f64 = forces_own.iter().step_by(FORCES).sum();
        let mut straps = None;
        if !self.lines.is_empty() {
            let mut all = Vec::with_capacity(self.seats.len());
            // Each of them has one column.
            let seats = self.seats.iter().zip(&self.halves);
            for (((seat, half), own), f) in seats.zip(own).zip(forces.chunks_exact(FORCES)) {
                all.push(seat.strapped(self.e, *own, f, *half)?);
            }
            let factor = self.options.weight_factor(from);
            let lines = self.lines.iter().map(|line| StrapLine {
                weight: factor * line.weight,
                ..*line
            });
            straps = Straps::new(&all, &lines.collect::<Vec<_>>())?.ok();
            if let Some(straps) = &straps {
                let up = straps.reactions()[self.index];
                columns = vec![self.left(&all, columns[0], up)];
                normal = up + own_weight;
            }
        }
        let hangs = straps.is_none() && !self.lines.is_empty();
        let column = match (columns.as_slice(), seat.spots.as_slice()) {
            ([column], _) => *column,
            (all, spots) => {
                all.iter()
                    .zip(spots)
                    .fold(load(0.0, 0.0, 0.0, [0.0; 2]), |sum, (c, [x, y])| {
                        load(
                            sum.n + c.n,
                            sum.mx + c.mx - c.n * y,
                            sum.my + c.my + c.n * x,
                            [0.0; 2],
                        )
                    })
            }
        };
        let [x, y] = seat.footing.offset;
        let whole = load(
            normal,
            column.mx - y * own_weight,
            column.my + x * own_weight,
            [0.0; 2],
        );
        let contact = match seat.plan.contact(whole)? {
            Contact::Pressed(pressure) if !hangs => Some(pressure),
            _ => None,
        };
        Ok(State {
            from,
            columns,
            column,
            horizontal,
            weight: seat.footing.weight * self.options.weight_factor(from),
            buoyancy: seat.footing.water_pressure * seat.plan.area(),
            contact,
            straps,
        })
    }

    /// What its straps leave to the footing, about its node: `up` at its center, and with only
    /// one strap, the moment of its column across it.
    fn left(&self, all: &[StrapFooting], column: Load, up: f64) -> Load {
        let seat = &self.seats[self.index];
        let [x, y] = seat.footing.offset;
        let lines = self.lines.iter();
        let mut own = lines.filter(|line| line.footings.contains(&self.index));
        let (Some(line), None) = (own.next(), own.next()) else {
            return load(up, -up * y, up * x, [0.0; 2]);
        };
        let [from, to] = line.footings.map(|i| all[i].plan.centroid());
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let length = math::hypot(dx, dy);
        // Across the strap, in the axes of the footing.
        let across = [0, 1].map(|i| (seat.axes[i][1] * dx - seat.axes[i][0] * dy) / length);
        let arm = -(x * across[0] + y * across[1]);
        let turn = column.n * arm + column.my * across[0] - column.mx * across[1];
        load(
            up,
            -turn * across[1] - up * y,
            turn * across[0] + up * x,
            [0.0; 2],
        )
    }
}

/// Whether the ground balances all the states of a case.
pub(super) fn holds(states: &[State<'_>]) -> bool {
    states.iter().all(|s| s.contact.is_some())
}

/// Compares a demand with what resists it, unless there is none. False if nothing does.
pub(super) fn compare(worst: &mut Worst, from: &str, demand: f64, resisted: f64) -> bool {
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
            stability(
                &mut record,
                options,
                &Site::new(e, options, footing)?,
                document,
            )?;
        }
        if let Some(springs) = options.springs(e, footing)? {
            record["springs"] = json!({"at": springs.at, "springs": springs.list.map(|(dof, k)| {
                let mut spring = json!({"dof": format!("{dof:?}"), "k": k});
                if let Some(rotation) = springs.rotation {
                    spring["rotation"] = json!(rotation);
                }
                spring
            })});
        }
        pullout(&mut record, e, options, footing, document)?;
        found.push(record);
    }
    if let Some(Object(settlement)) = &options.settlement {
        settle(e, options, settlement, cancel, document, &mut found)?;
    }
    if !options.footings.is_empty() {
        document["footings"] = json!(found);
    }
    if let Some(Object(piles)) = &options.piles {
        super::piles::under_supports(options, piles, cancel, document)?;
    }
    Ok(())
}

/// The pull of the columns against the ground over the footing. The largest one of a spectrum is
/// at an extreme.
fn pullout(
    record: &mut Value,
    e: &input::Execution,
    options: &Options,
    footing: &Footing,
    document: &Value,
) -> Result<(), Failure> {
    let mut all = options.pullouts.iter().map(|p| &p.0);
    let Some(asked) = all.find(|p| p.footing == footing.id) else {
        return Ok(());
    };
    let site = Site::new(e, options, footing)?;
    let up = Check::new(true, |state| Ok(0.0 - state.column.n));
    let states = site.states(document, &asked.strength, &[up])?;
    let mut found = Vec::new();
    for (method, resisted) in asked.resisted(footing)? {
        let mut worst = Worst::default();
        for state in &states {
            compare(&mut worst, state.from, 0.0 - state.column.n, resisted);
        }
        if let Some((_, mut own)) = worst.0 {
            own["method"] = json!(method);
            found.push(own);
        }
    }
    record["pullout"] = json!(found);
    Ok(())
}

fn stability(
    record: &mut Value,
    options: &Options,
    site: &Site<'_>,
    document: &Value,
) -> Result<(), Failure> {
    let (footing, plan) = (site.footing(), site.plan());
    let soil = footing.soil(options)?;
    let methods = match soil.and_then(|s| s.bearing.as_ref()) {
        Some(Object(bearing)) => {
            let length = footing.size[0].max(footing.size[1]);
            bearing.methods(if footing.strip { LONG } else { length })?
        }
        None => vec![],
    };
    let base = soil.and_then(|s| s.sliding.as_ref()).map(|s| &s.0);
    // With one column, the extremes of a spectrum are enough for the rest, which ENG-GEO-015
    // proves.
    let mut checks = Vec::new();
    if site.is_wide() {
        checks = site.pressures(1.0);
        checks.push(Check::new(false, |state| {
            Ok(state.contact.map_or(f64::INFINITY, |p| -p.contact_fraction))
        }));
        for edge in 0..plan.vertices().len() {
            checks.push(Check::new(true, move |state| {
                let edge = &plan.overturning(&actions(state, site))?[edge];
                Ok(share(edge.overturning, edge.resisting))
            }));
        }
        checks.push(Check::new(true, move |state| {
            let uplift = uplift(state, footing, plan)?;
            Ok(share(uplift.demand, uplift.resistance))
        }));
    }
    if let (Some(base), true) = (base, site.is_wide()) {
        // Where the push is largest toward each quarter leads to where it is worst.
        for [x, y] in [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]] {
            checks.push(Check::new(true, move |state| {
                let [along, across] = state.horizontal;
                Ok(x * along + y * across - base.friction * state.normal())
            }));
        }
    }
    if let Some(base) = base.filter(|b| b.adhesion > 0.0 || site.is_wide()) {
        checks.push(Check::new(!site.is_wide(), move |state| {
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
    let states = site.states(document, &footing.strength, &checks)?;
    let ground = Compared {
        site,
        factors: options.factors(),
        soil,
        base,
        methods: &methods,
    };
    let unstable = ground.compare(record, &states)?;
    if !unstable.is_empty() {
        record["unstable"] = json!(unstable);
    }
    if footing.results_by_case {
        let mut cases = Vec::with_capacity(footing.strength.len());
        for own in states.chunk_by(|a, b| a.from == b.from) {
            let mut case = json!({"from": own[0].from});
            case["stable"] = json!(ground.compare(&mut case, own)?.is_empty());
            ground.shape(&mut case, own)?;
            cases.push(case);
        }
        record["cases"] = json!(cases);
    }
    Ok(())
}

/// What the states of a footing are compared with.
struct Compared<'c, 'e> {
    site: &'c Site<'e>,
    factors: ResistanceFactors,
    soil: Option<&'c Soil>,
    base: Option<&'c Base>,
    methods: &'c [(&'c str, Box<dyn bearing::Method>)],
}

impl Compared<'_, '_> {
    /// Writes the worst of some states, and returns the cases that the ground cannot hold.
    fn compare<'a>(
        &self,
        record: &mut Value,
        states: &[State<'a>],
    ) -> Result<Vec<&'a str>, Failure> {
        let (site, factors, soil) = (self.site, self.factors, self.soil);
        let (footing, plan) = (site.footing(), site.plan());
        let (mut pressed, mut lifted, mut tipped, mut slid, mut raised) =
            <(Worst, Worst, Worst, Worst, Worst)>::default();
        let mut capacities: Vec<Worst> = self.methods.iter().map(|_| Worst::default()).collect();
        let mut unstable: Vec<&str> = Vec::new();
        for own in states.chunk_by(|a, b| a.from == b.from) {
            let from = own[0].from;
            let mut stands = holds(own);
            // What the ground does in the other states of a case that falls is not its worst.
            for p in own.iter().filter_map(|s| s.contact.filter(|_| stands)) {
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
            if let Some(soil) = soil.filter(|_| stands) {
                for ((name, method), worst) in self.methods.iter().zip(&mut capacities) {
                    let found = own.iter().map(|state| {
                        capacity(footing, soil, plan, state, method.as_ref())
                            .map_err(within(format!("In footing {}, {from}, {name}", footing.id)))
                    });
                    let found = found.collect::<Result<Option<Vec<_>>, _>>()?;
                    stands &= found.is_some();
                    for (state, (pressure, area)) in own.iter().zip(found.into_iter().flatten()) {
                        let normal = state.normal();
                        let resisted = factors.bearing * pressure * area;
                        worst.add(normal / resisted, || {
                            json!({"method": name, "from": from, "pressure": pressure,
                                "area": area, "demand": normal, "resisted": resisted,
                                "utilization": normal / resisted})
                        });
                    }
                }
            }
            // These show how it falls.
            for state in own {
                for edge in tips(site, state)? {
                    let resisted = factors.overturning * edge.resisting;
                    stands &= compare(&mut tipped, from, edge.overturning, resisted);
                }
                let uplift = uplift(state, footing, plan)?;
                let resisted = factors.uplift * uplift.resistance;
                stands &= compare(&mut raised, from, uplift.demand, resisted);
                if let Some(base) = self.base {
                    let result = slide(footing, base, state)?;
                    let resisted = factors.sliding * result.resistance;
                    stands &= compare(&mut slid, from, result.demand, resisted);
                }
            }
            if !stands {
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
        Ok(unstable)
    }

    /// Writes the load on the base and the contact where the pressure of a case is largest, and
    /// what tips the footing about each edge.
    fn shape(&self, case: &mut Value, states: &[State<'_>]) -> Result<(), Failure> {
        let plan = self.site.plan();
        let mut most: Option<(f64, &State<'_>)> = None;
        for state in states {
            let pressure = state.contact.map_or(f64::INFINITY, |p| p.max);
            if most.is_none_or(|(value, _)| pressure > value) {
                most = Some((pressure, state));
            }
        }
        if let Some((_, state)) = most {
            case["vertical"] = json!(state.normal());
            case["horizontal"] = json!(state.horizontal);
            if let Some(p) = &state.contact {
                let corners = plan.vertices().iter();
                let corners = corners.map(|v| json!({"point": v, "pressure": p.at(*v)}));
                case["resultant"] = json!(p.resultant);
                case["plane"] = json!([p.plane.a, p.plane.b, p.plane.c]);
                case["corners"] = json!(corners.collect::<Vec<_>>());
                case["contact_polygon"] = json!(plan.pressed(p.plane));
            }
        }
        let mut edges: Vec<Worst> = plan.hull().iter().map(|_| Worst::default()).collect();
        for state in states {
            for (edge, worst) in tips(self.site, state)?.into_iter().zip(&mut edges) {
                let resisted = self.factors.overturning * edge.resisting;
                let used = share(edge.overturning, resisted);
                worst.add(used, || {
                    let [x, y] = [0, 1].map(|k| (edge.to[k] - edge.from[k]).abs());
                    let axis = if x > y { "along" } else { "across" };
                    let mut found = json!({"axis": axis, "edge": [edge.from, edge.to],
                        "demand": edge.overturning, "resisted": resisted});
                    if used.is_finite() {
                        found["utilization"] = json!(used);
                    }
                    found
                });
            }
        }
        let edges = edges.into_iter().filter_map(|w| Some(w.0?.1));
        case["edges"] = json!(edges.collect::<Vec<_>>());
        Ok(())
    }
}

/// What acts on the footing. What a code factors apart goes apart.
fn actions(state: &State<'_>, site: &Site<'_>) -> Vec<Load> {
    let center = site.footing().offset;
    let mut actions = vec![
        load(state.weight, 0.0, 0.0, center),
        load(-state.buoyancy, 0.0, 0.0, center),
    ];
    for (column, spot) in state.columns.iter().zip(site.spots()) {
        actions.push(load(column.n, 0.0, 0.0, *spot));
        actions.push(load(0.0, column.mx, column.my, [0.0; 2]));
    }
    actions
}

/// Moments about each edge. The ends of a strip are not edges.
fn tips(site: &Site<'_>, state: &State<'_>) -> Result<Vec<EdgeMoments>, EngineError> {
    let mut edges = site.plan().overturning(&actions(state, site))?;
    if site.footing().strip {
        edges.retain(|e| (e.to[0] - e.from[0]).abs() < (e.to[1] - e.from[1]).abs());
    }
    Ok(edges)
}

fn uplift(state: &State<'_>, footing: &Footing, plan: &Plan) -> Result<Uplift, EngineError> {
    let holds = state.weight + state.column.n.max(0.0);
    let pull = (-state.column.n).max(0.0);
    plan.uplift(holds, footing.water_pressure, pull)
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
    if data.slid(method, inclined, slides) {
        return Ok(None);
    }
    let turned = area.b > area.l;
    let turned = turned && !footing.strip;
    let order = |[a, b]: [f64; 2]| if turned { [b, a] } else { [a, b] };
    let [width, mut length] = order([area.b, area.l]);
    // The whole length of a strip has the load of as many slices.
    let mut slices = 1.0;
    if footing.strip {
        (slices, length) = (LONG / length, LONG);
    }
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
            vertical: normal * slices,
            along_width: along_width * slices,
            along_length: along_length * slices,
        },
    };
    Ok(Some((data.ultimate(method, &case, state.from)?, area.area)))
}

/// Record of a case of a footing, a new one if it has none yet.
fn case_of<'v>(record: &'v mut Value, from: &str) -> &'v mut Value {
    if !record["cases"].is_array() {
        record["cases"] = json!([]);
    }
    let count = record["cases"].as_array().map_or(0, Vec::len);
    let place = (0..count).find(|i| record["cases"][*i]["from"] == from);
    if place.is_none() {
        if let Some(cases) = record["cases"].as_array_mut() {
            cases.push(json!({"from": from}));
        }
    }
    &mut record["cases"][place.unwrap_or(count)]
}

/// Says that the ground does not hold a footing in a case, if its strength did not.
fn falls(record: &mut Value, from: &str, by_case: bool) {
    if by_case {
        case_of(record, from)["stable"] = json!(false);
    }
    match record["unstable"].as_array_mut() {
        Some(all) if all.iter().any(|one| one == from) => {}
        Some(all) => all.push(json!(from)),
        None => record["unstable"] = json!([from]),
    }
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
        let mut stands = Vec::with_capacity(count);
        for Object(footing) in &options.footings {
            let site = Site::new(e, options, footing)?;
            let one = std::slice::from_ref(from);
            let states = site.states(document, one, &[])?;
            let [state] = states.as_slice() else {
                let text = format!(
                    "foundations: settlement needs forces that act together, and those of {from} do not."
                );
                return Err(EngineError::new("ENG-E-0010", text).into());
            };
            stands.push(state.contact.is_some());
            let [x, y] = footing.center(e)?;
            let [width_x, width_y] = footing.sides()?.ok_or_else(absent)?;
            // What the ground already carried does not settle it.
            let before = footing.overburden.ok_or_else(absent)?;
            loaded.push(settlement::Footing {
                x,
                y,
                width_x,
                width_y,
                pressure: (state.normal() / site.plan().area() - before).max(0.0),
            });
        }
        let mut flexible = Vec::new();
        let first = options.footings[0].0.overburden;
        let settled = if options.footings.iter().all(|f| f.0.overburden == first) {
            // One ground for all of them shares most of the work.
            cancel.check()?;
            let profile = settlement.profile(first.ok_or_else(absent)?);
            let ground = Ground::new(settlement.layers()?, &profile, 0.0)?;
            let place = within(format!("In {from}"));
            if settlement.flexibility {
                flexible = ground.flexibility(&loaded).map_err(&place)?;
            }
            ground.under_footings(&loaded).map_err(place)?
        } else {
            let mut settled = Vec::with_capacity(count);
            for (Object(footing), own) in options.footings.iter().zip(&loaded) {
                cancel.check()?;
                let profile = settlement.profile(footing.overburden.ok_or_else(absent)?);
                let ground = Ground::new(settlement.layers()?, &profile, 0.0)?;
                let place = within(format!("In footing {}, {from}", footing.id));
                if settlement.flexibility {
                    let all = ground.flexibility(&loaded).map_err(&place)?;
                    flexible.extend(all.into_iter().nth(settled.len()));
                }
                settled.push(ground.settlement_at(&loaded, own.x, own.y).map_err(place)?);
            }
            settled
        };
        for (own, record) in flexible.into_iter().zip(found.iter_mut()) {
            let row = json!({"from": from, "settlements": own});
            match record["flexibility"].as_array_mut() {
                Some(rows) => rows.push(row),
                None => record["flexibility"] = json!([row]),
            }
        }
        for (i, own) in settled.iter().enumerate() {
            if !stands[i] {
                // Its load still settles the others, but it falls.
                falls(&mut found[i], from, options.footings[i].0.results_by_case);
                continue;
            }
            let settles = || {
                json!({"from": from, "pressure": loaded[i].pressure, "immediate": own.immediate,
                    "consolidation": own.consolidation, "total": own.total})
            };
            largest[i].add(own.total, settles);
            let mut steep = Worst::default();
            for (j, other) in settled.iter().enumerate() {
                if j == i || !stands[j] {
                    continue;
                }
                let slope = own.differential(other)?;
                steep.add(slope.angular_distortion, || {
                    json!({"from": from, "other": options.footings[j].0.id,
                        "settlement": slope.settlement, "distance": slope.distance,
                        "slope": slope.angular_distortion})
                });
            }
            if options.footings[i].0.results_by_case {
                let case = case_of(&mut found[i], from);
                case["settlement"] = settles();
                if let Some((_, slope)) = &steep.0 {
                    case["distortion"] = slope.clone();
                }
            }
            if let Some((value, slope)) = steep.0 {
                steepest[i].add(value, || slope);
            }
        }
    }
    for ((record, total), slope) in found.iter_mut().zip(largest).zip(steepest) {
        total.write(record, "settlement");
        slope.write(record, "distortion");
    }
    Ok(())
}
