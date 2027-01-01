//! Footings of `concrete_design`: bending and shear at the faces of the column, and punching,
//! with the pressure of the ground that balances each case.
use super::slabs::{
    pull, resists_shear, shear_strength, strip, strip_utilization, width, DIRECTIONS, FACES,
};
use super::*;
use crate::concrete_footings::{limits, row, Footing, Spot};
use crate::concrete_punching::Checked;
use crate::concrete_sections::Input;
use crate::foundations::Footing as Base;
use crate::run::foundations::{holds, Check, Site, State};
use engine_design::punching::{Loads, Stresses};
use engine_design::slab::StripStrength;
use engine_geo::footing::{Column, Combined, Line, Peak, Plan, Plane, Pressure, Side};

/// Where a value is largest.
#[derive(Clone, Copy)]
struct Place<'a> {
    from: &'a str,
    /// Column of a combined footing, in the direction across the row.
    node: Option<u32>,
    /// From the first node, along the row of a combined footing, m.
    at: Option<f64>,
}

impl Place<'_> {
    fn write(&self, record: &mut Value) {
        record["from"] = json!(self.from);
        if let Some(node) = self.node {
            record["node"] = json!(node);
        }
        if let Some(at) = self.at {
            record["at"] = json!(at);
        }
    }
}

/// Largest value and its place.
type Most<'a> = Option<(f64, Place<'a>)>;

/// What one direction of bars takes, per unit width.
#[derive(Clone, Default)]
struct Demand<'a> {
    /// Largest moment that stretches each face.
    moments: [Most<'a>; 2],
    shear: Most<'a>,
    /// Where the shear is compared, if it pulls the bars.
    pulled: Vec<Pulled<'a>>,
}

/// Moment and shear of one case where the shear is compared, at one side of the column.
///
/// At the face of the column the struts fan out from it, and the moment there is all that the
/// bars take. From there outward the moment falls, and each strut also pulls the bars.
#[derive(Clone, Copy)]
struct Pulled<'a> {
    /// The one that the moment stretches at the face of the column.
    face: usize,
    /// Positive if it stretches that face.
    moment: f64,
    shear: f64,
    /// Width of the footing over that of the bars.
    crowded: f64,
    place: Place<'a>,
}

/// The state that asks most of the bars of a face.
struct Governing<'a> {
    place: Place<'a>,
    moment: f64,
    tension: f64,
    share: f64,
}

impl<'a> Demand<'a> {
    /// `None` if nothing stretches the face. `resisted` is what the bars resist without
    /// tension, and it is positive.
    fn governing(
        &self,
        parts: &Built,
        strip: &StripStrength,
        face: usize,
        resisted: f64,
    ) -> Result<Option<Governing<'a>>, EngineError> {
        let Some((moment, place)) = self.moments[face] else {
            return Ok(None);
        };
        let mut most = Governing {
            place,
            moment,
            tension: 0.0,
            share: moment / resisted,
        };
        for at in self.pulled.iter().filter(|p| p.face == face) {
            let tension = pull(parts, at.shear)? * at.crowded;
            // The struts go up to the column and press the other face.
            let mut moments = [f64::MIN; 2];
            moments[face] = at.moment;
            let share = strip_utilization(moments, tension, strip)?.unwrap_or(f64::INFINITY);
            if share > most.share {
                most = Governing {
                    place: at.place,
                    moment: at.moment,
                    tension,
                    share,
                };
            }
        }
        Ok(Some(most))
    }

    fn is_pulled(&self) -> bool {
        !self.pulled.is_empty()
    }
}

fn take<'a>(most: &mut Most<'a>, value: f64, place: Place<'a>) {
    if value > most.map_or(0.0, |(v, _)| v) {
        *most = Some((value, place));
    }
}

/// One record per footing.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
    document: &Value,
    unchecked: &mut Vec<Unchecked>,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::with_capacity(options.footings.len());
    for Object(footing) in &options.footings {
        let place = within(format!("In footing {}", footing.footing));
        let (Some(foundations), base) = (&e.foundations, footing.base(e)?) else {
            continue; // Validation asked for them.
        };
        let slab = Slab::new(e, footing, Site::new(e, foundations, base)?).map_err(&place)?;
        let read = |names, checks: &[_]| slab.site.states(document, names, checks);
        let mut checks = slab.cut_checks()?;
        let service = read(&footing.service, &checks)?;
        checks.extend(slab.pierce_seeds());
        let single = !slab.site.is_wide();
        checks.extend(slab.perimeters.iter().map(|around| {
            let slab = &slab;
            Check::new(single, move |state| {
                let Some(contact) = &state.contact else {
                    return Ok(f64::INFINITY);
                };
                let (_, stresses) = slab.pierce(around, state, contact)?;
                let [most, least] = [stresses.largest, stresses.least].map(|s| s.stress.abs());
                Ok(most.max(least))
            })
        }));
        let strength = read(&footing.strength, &checks)?;
        let (strength, service, unstable) = standing(strength, service);
        let mut record = json!({"footing": footing.footing});
        let demands = slab.demands(&strength).map_err(&place)?;
        let in_service = slab.demands(&service).map_err(&place)?;
        let bars = Bars {
            options,
            cancel,
            demands: &demands,
            in_service: &in_service,
        };
        // Nothing says what bars a footing needs when the ground holds none of its cases.
        let built = if strength.is_empty() && !footing.strength.is_empty() {
            [None, None]
        } else {
            bars.built(footing)?
        };
        for (direction, side) in DIRECTIONS.iter().zip(&built) {
            if let Some(options) = side.as_ref().and_then(|s| s.chosen.record.as_ref()) {
                record["chosen"][*direction] = options.clone();
            }
        }
        bars.compare(footing, &built, &mut record, unchecked)?;
        let punched = slab.punching(&strength).map_err(&place)?;
        if !punched.is_empty() {
            record["punching"] = json!(punched);
        }
        if footing.results_by_case {
            let mut cases = Vec::new();
            for from in footing.cases() {
                let (strong, serving) = (only(&strength, &from), only(&service, &from));
                let bars = Bars {
                    options,
                    cancel,
                    demands: &slab.demands(&strong).map_err(&place)?,
                    in_service: &slab.demands(&serving).map_err(&place)?,
                };
                let mut case = json!({"from": from});
                // What is not checked is already said for all of them.
                bars.compare(footing, &built, &mut case, &mut Vec::new())?;
                let punched = slab.punching(&strong).map_err(&place)?;
                if !punched.is_empty() {
                    case["punching"] = json!(punched);
                }
                case["stable"] = json!(!unstable.contains(&&*from));
                cases.push(case);
            }
            record["cases"] = json!(cases);
        }
        slab.sections(document, &mut record)?;
        if !unstable.is_empty() {
            record["unstable"] = json!(unstable);
        }
        found.push(record);
    }
    Ok(found)
}

/// The states for the strength and in service without those of the cases that the ground does
/// not balance, and these cases.
fn standing<'a>(
    mut strength: Vec<State<'a>>,
    mut service: Vec<State<'a>>,
) -> (Vec<State<'a>>, Vec<State<'a>>, Vec<&'a str>) {
    let mut unstable: Vec<&str> = Vec::new();
    for own in [&strength, &service] {
        for own in own.chunk_by(|a, b| a.from == b.from) {
            if !holds(own) && !unstable.contains(&own[0].from) {
                unstable.push(own[0].from);
            }
        }
    }
    for all in [&mut strength, &mut service] {
        all.retain(|s| !unstable.contains(&s.from));
    }
    (strength, service, unstable)
}

/// The states of one case or combination.
fn only<'a>(all: &[State<'a>], from: &str) -> Vec<State<'a>> {
    all.iter().filter(|s| s.from == from).cloned().collect()
}

/// Upward pressure of the water less the weight, spread over the base, Pa.
fn spread(state: &State<'_>, plan: &Plan) -> f64 {
    (state.buoyancy - state.weight) / plan.area()
}

/// The two sides of the column in each direction.
const SIDES: [(usize, f64); 2] = [(0, -1.0), (1, 1.0)];

/// Side of the footing in each direction.
const SIDE: [Side; 2] = [Side::B, Side::L];

/// A perimeter around the column `spot`, with the part of the plan inside it.
struct Around {
    spot: usize,
    checked: Checked,
    inside: Plan,
}

/// The concrete of a footing with its columns.
struct Slab<'e> {
    footing: &'e Footing,
    site: Site<'e>,
    base: &'e Base,
    spots: Vec<Spot<'e>>,
    /// Direction of the row of a combined footing.
    row: Option<usize>,
    perimeters: Vec<Around>,
}

impl<'e> Slab<'e> {
    fn new(
        e: &'e input::Execution,
        footing: &'e Footing,
        site: Site<'e>,
    ) -> Result<Self, EngineError> {
        let base = site.footing();
        let spots = footing.spots(e, base)?;
        let mut perimeters = Vec::new();
        for spot in 0..spots.len() {
            let found = footing.perimeters(base, &spots, spot)?.into_iter();
            perimeters.extend(found.map(|(checked, inside)| Around {
                spot,
                checked,
                inside,
            }));
        }
        Ok(Self {
            footing,
            base,
            row: row(&spots)?,
            spots,
            perimeters,
            site,
        })
    }

    /// Upward force on the footing beyond a line, and its moment about it, per unit width of
    /// the footing. The line is `at` from the node of column `k`, on one side of direction `i`.
    fn beyond(
        &self,
        state: &State<'_>,
        contact: &Pressure,
        (i, k): (usize, usize),
        (side, sense): (usize, f64),
        at: f64,
    ) -> Result<[f64; 2], EngineError> {
        let (base, plan) = (self.base, self.site.plan());
        let from = self.spots[k].at;
        let arm = limits(base, i, from)[side] * sense - at;
        if arm <= 0.0 {
            return Ok([0.0; 2]);
        }
        let width = base.size[1 - i];
        let (mut point, mut direction) = ([0.0; 2], [0.0; 2]);
        point[i] = from[i] + sense * at;
        // The part beyond is to the left of the line.
        direction[1 - i] = if i == 0 { -sense } else { sense };
        let ground = plan.cut(contact.plane, Line { point, direction })?;
        let more = spread(state, plan) * arm;
        Ok([
            ground.force / width + more,
            ground.moment / width + more * arm / 2.0,
        ])
    }

    /// What is beyond a line across the row that belongs to column `k`, for the whole width:
    /// force and moment.
    ///
    /// The ground under a long footing does not know which column it holds, so this shares it.
    /// Each column has the line of pressure that balances it alone, linear and with either
    /// sign. Their sum is that of the footing while its whole base touches the ground. What the
    /// uplift changes has no force nor moment of its own, and goes with the size of the loads.
    fn owned(
        &self,
        state: &State<'_>,
        contact: &Pressure,
        (i, k): (usize, usize),
        (side, sense): (usize, f64),
        at: f64,
    ) -> Result<[f64; 2], EngineError> {
        let width = self.base.size[1 - i];
        let whole = self.beyond(state, contact, (i, k), (side, sense), at)?;
        let half = self.base.size[i] / 2.0;
        // The line, from the center of the footing toward this side.
        let line = sense * (self.spots[k].at[i] + sense * at - self.base.offset[i]);
        let arm = half - line;
        if arm <= 0.0 {
            return Ok([0.0; 2]);
        }
        let balance = |j: usize| {
            let column = &state.columns[j];
            let turn = [column.my, -column.mx][i];
            let turn = turn + column.n * (self.spots[j].at[i] - self.base.offset[i]);
            let mean = column.n / (2.0 * half);
            let slope = sense * 1.5 * turn / (half * half * half);
            [
                mean * arm + slope * (half * half - line * line) / 2.0,
                arm * arm * (mean / 2.0 + slope * (2.0 * half + line) / 6.0),
            ]
        };
        let sizes = state.columns.iter().map(|c| c.n.abs());
        let size: f64 = sizes.sum();
        let share = if size > 0.0 {
            state.columns[k].n.abs() / size
        } else {
            1.0 / self.spots.len() as f64
        };
        let own = balance(k);
        let mut sum = [0.0; 2];
        for j in 0..self.spots.len() {
            let one = balance(j);
            sum = [sum[0] + one[0], sum[1] + one[1]];
        }
        Ok([0, 1].map(|m| own[m] + share * (whole[m] * width - sum[m])))
    }

    /// The footing as a beam along the row, or `None` without contact.
    fn beam(&self, state: &State<'_>) -> Result<Option<Combined>, EngineError> {
        if state.contact.is_none() {
            return Ok(None);
        }
        let columns = state.columns.iter().zip(&self.spots);
        let columns = columns.map(|(load, spot)| Column {
            load: engine_geo::footing::Load {
                about: spot.at,
                ..*load
            },
            half: spot.half,
        });
        let columns: Vec<_> = columns.collect();
        let plan = self.site.plan();
        Ok(Combined::new(plan, &columns, -spread(state, plan))?.ok())
    }

    /// Positions along the row, from the start of the footing: at the faces of the columns and
    /// halfway between them, and where the shear is compared.
    fn stations(&self, row: usize) -> [Vec<f64>; 2] {
        let [start, end] = limits(self.base, row, [0.0; 2]);
        let mut faces = Vec::new();
        let mut away = Vec::new();
        for (i, spot) in self.spots.iter().enumerate() {
            for sense in [-1.0, 1.0] {
                let face = spot.at[row] + sense * spot.half[row];
                faces.push(face);
                away.push(face + sense * self.footing.shear_distances[row]);
            }
            let others = self.spots[i + 1..].iter();
            faces.extend(others.map(|o| (o.at[row] + spot.at[row]) / 2.0));
        }
        let outside = |p: &f64| {
            let clear = |s: &Spot<'_>| (p - s.at[row]).abs() >= s.half[row] - 1e-9 * (end - start);
            start < *p && *p < end && self.spots.iter().all(clear)
        };
        [faces, away].map(|all| {
            let all = all.into_iter().filter(outside);
            all.map(|p| p - start).collect()
        })
    }

    /// What may be worse between the extremes of a spectrum: at each side of the column, the
    /// moment that stretches each face, the shear with either sign and, if it pulls the bars,
    /// both together.
    fn cut_checks(&self) -> Result<Vec<Check<'_>>, EngineError> {
        let mut checks = Vec::new();
        if let Some(row) = self.row {
            let [faces, away] = self.stations(row);
            let forces =
                move |state: &State<'_>, at: f64| -> Result<Option<[f64; 2]>, EngineError> {
                    let Some(beam) = self.beam(state)? else {
                        return Ok(None);
                    };
                    let found = beam.section(SIDE[row], at)?.after;
                    Ok(Some([found.shear, found.moment]))
                };
            for at in faces.into_iter().chain(away) {
                self.both(&mut checks, move |state| forces(state, at));
            }
        }
        for i in (0..2).filter(|i| Some(*i) != self.row) {
            for (k, spot) in self.spots.iter().enumerate() {
                let face = spot.half[i];
                let away = face + self.footing.shear_distances[i];
                for side in SIDES {
                    let beyond = move |state: &State<'_>, at| match &state.contact {
                        Some(contact) => self.part(state, contact, (i, k), side, at).map(Some),
                        None => Ok(None),
                    };
                    for sign in [1.0, -1.0] {
                        checks.push(Check::new(true, move |state| {
                            Ok(beyond(state, face)?
                                .map_or(f64::INFINITY, |[_, moment]| sign * moment))
                        }));
                        checks.push(Check::new(true, move |state| {
                            Ok(beyond(state, away)?
                                .map_or(f64::INFINITY, |[shear, _]| sign * shear))
                        }));
                        if self.footing.shear_tension {
                            // Only the bars know how much the shear adds: about its force times
                            // half the lever arm and the cotangent of the struts, which is near
                            // this one.
                            let lever = self.lever();
                            checks.push(Check::new(true, move |state| {
                                let (Some([_, at_face]), Some([shear, moment])) =
                                    (beyond(state, face)?, beyond(state, away)?)
                                else {
                                    return Ok(f64::INFINITY);
                                };
                                let stretched = sign * at_face > 0.0;
                                Ok(if stretched {
                                    sign * moment + lever * shear.abs()
                                } else {
                                    0.0
                                })
                            }));
                        }
                    }
                }
            }
        }
        Ok(checks)
    }

    fn lever(&self) -> f64 {
        0.75 * self.base.thickness
    }

    /// Shear and moment of a section with either sign, and together if the shear pulls the bars.
    fn both<'c>(
        &'c self,
        checks: &mut Vec<Check<'c>>,
        forces: impl Fn(&State<'_>) -> Result<Option<[f64; 2]>, EngineError> + Copy + 'c,
    ) {
        let lever = if self.footing.shear_tension {
            self.lever()
        } else {
            0.0
        };
        let mut of = vec![[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]];
        if lever > 0.0 {
            of.extend([[lever, 1.0], [-lever, 1.0], [lever, -1.0], [-lever, -1.0]]);
        }
        for [v, m] in of {
            checks.push(Check::new(true, move |state| {
                Ok(forces(state)?.map_or(f64::INFINITY, |[shear, moment]| v * shear + m * moment))
            }));
        }
    }

    /// [`Self::beyond`] for one column, and [`Self::owned`] for one of a row, per unit width of
    /// the footing.
    fn part(
        &self,
        state: &State<'_>,
        contact: &Pressure,
        (i, k): (usize, usize),
        side: (usize, f64),
        at: f64,
    ) -> Result<[f64; 2], EngineError> {
        if self.row.is_none() {
            return self.beyond(state, contact, (i, k), side, at);
        }
        let width = self.base.size[1 - i];
        Ok(self
            .owned(state, contact, (i, k), side, at)?
            .map(|v| v / width))
    }

    /// Moments and shears of each direction beyond the faces of the columns.
    fn demands<'a>(&self, states: &[State<'a>]) -> Result<[Demand<'a>; 2], EngineError> {
        let mut found = <[Demand<'_>; 2]>::default();
        for state in states {
            let Some(contact) = &state.contact else {
                continue;
            };
            if let Some(row) = self.row {
                self.along(state, row, &mut found[row])?;
            }
            for i in (0..2).filter(|i| Some(*i) != self.row) {
                for k in 0..self.spots.len() {
                    self.across(state, contact, (i, k), &mut found[i])?;
                }
            }
        }
        // Rounding asks for bars that nothing needs.
        let all = found.iter().flat_map(|d| d.moments).flatten();
        let least = ROUNDING * all.fold(0.0, |m: f64, (v, _)| m.max(v));
        for moment in found.iter_mut().flat_map(|d| &mut d.moments) {
            *moment = moment.filter(|(v, _)| *v > least);
        }
        Ok(found)
    }

    /// Adds the sections at both sides of a column.
    fn across<'a>(
        &self,
        state: &State<'a>,
        contact: &Pressure,
        (i, k): (usize, usize),
        demand: &mut Demand<'a>,
    ) -> Result<(), EngineError> {
        let spot = &self.spots[k];
        let crowded = self.base.size[1 - i] / self.footing.width(self.base, &self.spots, i, k);
        let place = Place {
            from: state.from,
            node: self.row.map(|_| spot.node),
            at: None,
        };
        for side in SIDES {
            let beyond = |at| self.part(state, contact, (i, k), side, at);
            let [_, moment] = beyond(spot.half[i])?;
            let [mut shear, farther] = beyond(spot.half[i] + self.footing.shear_distances[i])?;
            let mut crowd = crowded;
            if self.row.is_some() {
                // The load of the column crosses its own band, as its moment.
                (shear, crowd) = (shear * crowded, 1.0);
            }
            let face = usize::from(moment < 0.0);
            take(&mut demand.moments[face], moment.abs() * crowded, place);
            take(&mut demand.shear, shear.abs(), place);
            if self.footing.shear_tension && shear != 0.0 {
                demand.pulled.push(Pulled {
                    face,
                    moment: if face == 0 { farther } else { -farther } * crowded,
                    shear: shear.abs(),
                    crowded: crowd,
                    place,
                });
            }
        }
        Ok(())
    }

    /// Adds the largest moments and shears along the row.
    fn along<'a>(
        &self,
        state: &State<'a>,
        row: usize,
        demand: &mut Demand<'a>,
    ) -> Result<(), EngineError> {
        let Some(beam) = self.beam(state)? else {
            return Ok(());
        };
        let width = self.base.size[1 - row];
        let bars = self.footing.width(self.base, &self.spots, row, 0);
        let start = limits(self.base, row, [0.0; 2])[0];
        let place = |at: f64| Place {
            from: state.from,
            node: None,
            at: Some(at + start),
        };
        let bending = beam.bending(SIDE[row])?;
        for (face, peak) in [bending.bottom, bending.top].into_iter().enumerate() {
            if let Some(Peak { at, value }) = peak {
                take(&mut demand.moments[face], value.abs() / bars, place(at));
            }
        }
        let most = beam.shear(SIDE[row], self.footing.shear_distances[row])?;
        if let Some(Peak { at, value }) = most {
            take(&mut demand.shear, value.abs() / width, place(at));
        }
        if self.footing.shear_tension {
            let [_, away] = self.stations(row);
            for at in away.into_iter().chain(most.map(|p| p.at)) {
                let found = beam.section(SIDE[row], at)?.after;
                demand.pulled.push(Pulled {
                    face: usize::from(found.moment < 0.0),
                    moment: found.moment.abs() / bars,
                    shear: found.shear.abs() / width,
                    crowded: width / bars,
                    place: place(at),
                });
            }
        }
        Ok(())
    }

    /// `[shear, moment]` per unit width before and after a section `at` from the first node.
    /// Positive shear pushes up what is before it, and positive moment stretches the bottom.
    ///
    /// Column `k` has its own part of what crosses a row, in the width of its bars, and there
    /// the sections under it are that of its face.
    fn forces_at(
        &self,
        state: &State<'_>,
        (contact, beam): (&Pressure, &Combined),
        (i, k): (usize, Option<usize>),
        at: f64,
    ) -> Result<[[f64; 2]; 2], EngineError> {
        let width = self.base.size[1 - i];
        let Some(k) = k else {
            let [start, end] = limits(self.base, i, [0.0; 2]);
            let found = beam.section(SIDE[i], (at - start).clamp(0.0, end - start))?;
            return Ok([found.before, found.after].map(|f| [f.shear / width, f.moment / width]));
        };
        let spot = &self.spots[k];
        let from = at - spot.at[i];
        let side = SIDES[usize::from(from >= 0.0)];
        let away = from.abs().max(spot.half[i]);
        let [force, moment] = self.owned(state, contact, (i, k), side, away)?;
        let bars = self.footing.width(self.base, &self.spots, i, k);
        Ok([[-side.1 * force / bars, moment / bars]; 2])
    }

    /// Adds the forces at the `cuts` and the `stations` asked for, in every case that the
    /// ground balances.
    fn sections(&self, document: &Value, record: &mut Value) -> Result<(), Failure> {
        let cuts = self.footing.cuts()?;
        let count = self.footing.stations.unwrap_or(0);
        if cuts.is_empty() && count == 0 {
            return Ok(());
        }
        // Each line of sections has a direction and, across a row, a column.
        let lines = |i: usize| -> Vec<Option<usize>> {
            if self.row.is_none_or(|row| row == i) {
                vec![None]
            } else {
                (0..self.spots.len()).map(Some).collect()
            }
        };
        let even = |i: usize| {
            let [start, end] = limits(self.base, i, [0.0; 2]);
            let last = count.saturating_sub(1).max(1) as f64;
            (0..count).map(move |n| start + (end - start) * (n as f64 / last))
        };
        let mut places: Vec<(usize, Option<usize>, f64)> = Vec::new();
        for (i, at) in &cuts {
            places.extend(lines(*i).into_iter().map(|k| (*i, k, *at)));
        }
        let first = places.len();
        for i in 0..2 {
            for k in lines(i) {
                places.extend(even(i).map(|at| (i, k, at)));
            }
        }
        let mut checks = Vec::with_capacity(4 * places.len());
        for &(i, k, at) in &places {
            for (part, sign) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)] {
                checks.push(Check::new(true, move |state| {
                    let (Some(contact), Some(beam)) = (&state.contact, self.beam(state)?) else {
                        return Ok(f64::INFINITY);
                    };
                    let [a, b] = self.forces_at(state, (contact, &beam), (i, k), at)?;
                    Ok((sign * a[part]).max(sign * b[part]))
                }));
            }
        }
        let names = self.footing.cases();
        let states = self.site.states(document, &names, &checks)?;
        // By case, `[shear, moment]` of each place, from the least to the largest.
        let mut found: Vec<(&str, Vec<[[f64; 2]; 2]>)> = Vec::new();
        for own in states.chunk_by(|a, b| a.from == b.from) {
            let mut ranges = vec![[[f64::INFINITY, f64::NEG_INFINITY]; 2]; places.len()];
            let mut stands = true;
            for state in own {
                let (Some(contact), Some(beam)) = (&state.contact, self.beam(state)?) else {
                    stands = false;
                    break;
                };
                for (range, &(i, k, at)) in ranges.iter_mut().zip(&places) {
                    for side in self.forces_at(state, (contact, &beam), (i, k), at)? {
                        for (range, value) in range.iter_mut().zip(side) {
                            *range = [range[0].min(value), range[1].max(value)];
                        }
                    }
                }
            }
            if stands {
                found.push((own[0].from, ranges));
            }
        }
        let line = |i: usize, k: Option<usize>| {
            let mut line = json!({"direction": DIRECTIONS[i]});
            if let Some(k) = k {
                line["node"] = json!(self.spots[k].node);
            }
            line
        };
        if first > 0 {
            let all = places[..first].iter().enumerate().map(|(p, &(i, k, at))| {
                let cases = found.iter().map(|(from, ranges)| {
                    let [shear, moment] = ranges[p];
                    json!({"from": from, "moment": moment, "shear": shear})
                });
                let mut cut = line(i, k);
                cut["at"] = json!(at);
                cut["cases"] = json!(cases.collect::<Vec<_>>());
                cut
            });
            record["cuts"] = json!(all.collect::<Vec<_>>());
        }
        if count > 0 {
            let mut diagrams = Vec::new();
            for (n, own) in places[first..].chunks(count).enumerate() {
                let (i, k, _) = own[0];
                for (from, ranges) in &found {
                    let ranges = &ranges[first + n * count..];
                    let stations = own.iter().zip(ranges).map(|((_, _, at), range)| {
                        json!({"at": at, "moment": range[1], "shear": range[0]})
                    });
                    let mut diagram = line(i, k);
                    diagram["from"] = json!(from);
                    diagram["stations"] = json!(stations.collect::<Vec<_>>());
                    diagrams.push(diagram);
                }
            }
            record["force_diagrams"] = json!(diagrams);
        }
        Ok(())
    }

    /// One record for each perimeter. What the column gives, less the pressure inside it, goes
    /// through the perimeter: this is the equilibrium of the part of the footing inside.
    fn punching(&self, states: &[State<'_>]) -> Result<Vec<Value>, EngineError> {
        let mut found = Vec::new();
        for around in &self.perimeters {
            let checked = &around.checked;
            let mut worst = Worst::default();
            for state in states {
                let Some(contact) = &state.contact else {
                    continue;
                };
                let (load, stresses) = self.pierce(around, state, contact)?;
                for spot in [stresses.largest, stresses.least] {
                    let stress = spot.stress.abs();
                    worst.add(stress / checked.resisted, || {
                        json!({"distance": checked.distance, "length": checked.perimeter.length(),
                            "from": state.from, "shear": load.shear,
                            "moments": [load.moment_x, load.moment_y], "stress": stress,
                            "point": spot.point, "resisted": checked.resisted,
                            "utilization": stress / checked.resisted})
                    });
                }
            }
            if let (Some((_, record)), Some(_)) = (&mut worst.0, self.row) {
                record["node"] = json!(self.spots[around.spot].node);
            }
            found.extend(worst.0.map(|(_, record)| record));
        }
        Ok(found)
    }

    /// The shear with both moments each way, which lead to the largest stress of a combined
    /// footing. Their arms are only a scale.
    fn pierce_seeds(&self) -> Vec<Check<'_>> {
        let mut checks = Vec::new();
        for around in self.perimeters.iter().filter(|_| self.site.is_wide()) {
            let [x, y] = self.spots[around.spot].half;
            for [a, b] in [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]] {
                checks.push(Check::new(true, move |state| {
                    let Some(contact) = &state.contact else {
                        return Ok(f64::INFINITY);
                    };
                    let (load, _) = self.pierce(around, state, contact)?;
                    Ok(a * load.moment_x / y + b * load.moment_y / x - load.shear)
                }));
            }
        }
        checks
    }

    /// What goes through a perimeter in one state, and its stresses.
    fn pierce(
        &self,
        around: &Around,
        state: &State<'_>,
        contact: &Pressure,
    ) -> Result<(Loads, Stresses), EngineError> {
        let (checked, inside) = (&around.checked, &around.inside);
        let [x, y] = self.spots[around.spot].at;
        // The pressure, from the node of the column.
        let Plane { a, b, c } = contact.plane;
        let plane = Plane {
            a: a + b * x + c * y,
            b,
            c,
        };
        let low = [0, 1].map(|i| limits(self.base, i, [x, y])[0]);
        let [ground, x, y] = held(inside, plane, low)?;
        let more = spread(state, self.site.plan()) * inside.area();
        let center = inside.centroid();
        let column = &state.columns[around.spot];
        // The column pushes down, and the ground, up.
        let load = Loads {
            shear: ground + more - column.n,
            moment_x: column.mx + y + more * center[1],
            moment_y: column.my - x - more * center[0],
        };
        let stresses = checked
            .perimeter
            .stresses(load, checked.depth, checked.moment_shares)?;
        Ok((load, stresses))
    }
}

struct Bars<'a> {
    options: &'a Options,
    cancel: &'a CancelToken,
    demands: &'a [Demand<'a>; 2],
    in_service: &'a [Demand<'a>; 2],
}

/// Bars of one direction: their section, the options that it took, and its strength.
struct Mat<'a> {
    section: &'a Input,
    chosen: Chosen,
    strip: StripStrength,
}

impl<'a> Bars<'a> {
    /// The sections of both directions, with the least bars that resist these demands.
    fn built(&self, footing: &Footing) -> Result<[Option<Mat<'a>>; 2], Failure> {
        let Some(sections) = footing.sections(self.options)? else {
            return Ok([None, None]);
        };
        let side = |i: usize| -> Result<_, Failure> {
            let chosen = self.choose(sections[i], i)?;
            Ok(Some(Mat {
                section: sections[i],
                strip: strip(&chosen.parts, self.demands[i].is_pulled())?,
                chosen,
            }))
        };
        Ok([side(0)?, side(1)?])
    }

    fn compare(
        &self,
        footing: &Footing,
        built: &[Option<Mat<'_>>; 2],
        record: &mut Value,
        unchecked: &mut Vec<Unchecked>,
    ) -> Result<(), Failure> {
        let (mut bending, mut shears) = (Vec::new(), Vec::new());
        let (mut concrete, mut steel, mut cracks) = <(Worst, Worst, Worst)>::default();
        for (i, direction) in DIRECTIONS.iter().enumerate() {
            let demand = &self.demands[i];
            let built = &built[i];
            for (face, name) in FACES.iter().enumerate() {
                let Some((moment, place)) = demand.moments[face] else {
                    continue;
                };
                let mut entry = json!({"direction": direction, "face": name, "moment": moment});
                place.write(&mut entry);
                if let Some(Mat {
                    section,
                    chosen,
                    strip,
                }) = built
                {
                    let resisted = strip.at(0.0).unwrap_or([0.0; 2])[face];
                    if resisted <= 0.0 {
                        let text = format!(
                            "footing {}: section {} resists nothing with its {name} face stretched.",
                            footing.footing, section.id
                        );
                        return Err(EngineError::new("ENG-E-0010", text).into());
                    }
                    entry["resisted"] = json!(resisted);
                    let most = demand.governing(&chosen.parts, strip, face, resisted)?;
                    if let Some(most) = most {
                        most.place.write(&mut entry);
                        entry["moment"] = json!(most.moment);
                        if most.tension > 0.0 {
                            entry["tension"] = json!(most.tension);
                            let left = strip.at(most.tension).map_or(0.0, |r| r[face]);
                            entry["resisted"] = json!(left.max(0.0));
                        }
                        entry["utilization"] = json!(most.share);
                    }
                }
                bending.push(entry);
            }
            if let Some((force, place)) = demand.shear {
                let mut entry = json!({"direction": direction, "force": force});
                place.write(&mut entry);
                if let Some(Mat {
                    section, chosen, ..
                }) = built
                {
                    if let Some(resisted) = shear_strength(&chosen.parts)? {
                        entry["resisted"] = json!(resisted);
                        entry["utilization"] = json!(force / resisted);
                    } else {
                        unchecked.push(Unchecked {
                            place: format!("footing {}, section {}", footing.footing, section.id),
                            size: force,
                            forces: format!("V {force:.4e} N/m"),
                        });
                    }
                }
                shears.push(entry);
            }
            let Some(Mat {
                section: input,
                chosen,
                ..
            }) = built
            else {
                continue;
            };
            let (Some(section), Some(Object(limits))) = (&chosen.parts.service, &input.service)
            else {
                continue;
            };
            for (force, face, moment, place) in self.service(&chosen.parts, i) {
                let state = section.service_state(force)?;
                let entry = |key: &str, value: f64| {
                    let mut entry =
                        json!({"direction": direction, "face": FACES[face], "moment": moment});
                    place.write(&mut entry);
                    entry[key] = json!(value);
                    entry
                };
                let stresses = state.concrete_stress.iter();
                let most = stresses.fold(0.0, |m: f64, s| m.max(*s));
                concrete.add(most, || entry("stress", most));
                let most = state.bars.iter().fold(0.0, |m: f64, b| m.max(b[1]));
                steel.add(most, || entry("stress", most));
                if let Some(width) = widest_crack(limits, section, &state)? {
                    cracks.add(width, || entry("width", width));
                }
            }
        }
        record["bending"] = json!(bending);
        record["shear"] = json!(shears);
        concrete.write(record, "concrete_stress");
        steel.write(record, "steel_stress");
        cracks.write(record, "crack_width");
        Ok(())
    }

    /// `[N, My, Mz]` on a section in service, the face that it stretches, and its moment.
    fn service(&self, parts: &Built, i: usize) -> Vec<([f64; 3], usize, f64, Place<'_>)> {
        let width = width(parts);
        let faces = self.in_service[i].moments.iter().zip([-1.0, 1.0]);
        let all = faces.enumerate().filter_map(|(face, (moment, sense))| {
            let (moment, place) = (*moment)?;
            Some(([0.0, sense * moment * width, 0.0], face, moment, place))
        });
        all.collect()
    }

    /// The least stirrups and bars of one direction that resist.
    fn choose(&self, section: &Input, i: usize) -> Result<Chosen, Failure> {
        let demand = &self.demands[i];
        let value = |most: Most<'_>| most.map_or(0.0, |(v, _)| v);
        let asked = section.service.as_ref().map(|s| &s.0);
        choose(
            self.options,
            section,
            self.cancel,
            |parts| resists_shear(parts, value(demand.shear)),
            |parts| {
                let strip = strip(parts, demand.is_pulled())?;
                let left = strip.at(0.0).unwrap_or([0.0; 2]);
                for (face, left) in left.into_iter().enumerate() {
                    if left < value(demand.moments[face]) {
                        return Ok(false);
                    }
                    // Here both are zero or the moment is not.
                    let most = demand.governing(parts, &strip, face, left)?;
                    if most.is_some_and(|m| m.share > 1.0) {
                        return Ok(false);
                    }
                }
                for (force, ..) in self.service(parts, i) {
                    if !cracks_fit(asked, parts, force)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            },
        )
    }
}

/// Force of the ground on a part of the plan, and its first moments about the origin along x
/// and y. `low` is a corner before all of it.
fn held(part: &Plan, plane: Plane, low: [f64; 2]) -> Result<[f64; 3], EngineError> {
    // All the part is to the left of a line along each side of the footing.
    let cut = |direction| {
        part.cut(
            plane,
            Line {
                point: low,
                direction,
            },
        )
    };
    let (x, y) = (cut([0.0, -1.0])?, cut([1.0, 0.0])?);
    Ok([
        x.force,
        x.moment + low[0] * x.force,
        y.moment + low[1] * y.force,
    ])
}
