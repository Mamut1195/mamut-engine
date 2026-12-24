//! Footings of `concrete_design`: bending and shear at the faces of the column, and punching,
//! with the pressure of the ground that balances each case.
use super::slabs::{
    pull, resists_shear, shear_strength, strip, strip_utilization, width, DIRECTIONS, FACES,
};
use super::*;
use crate::concrete_footings::{limits, Footing};
use crate::concrete_punching::Checked;
use crate::concrete_sections::Input;
use crate::foundations::Footing as Base;
use crate::run::foundations::{states, Check, State};
use engine_design::punching::{Loads, Stresses};
use engine_design::slab::StripStrength;
use engine_geo::footing::{Line, Plan, Plane, Pressure};

/// Largest value and the case that gives it.
type Most<'a> = Option<(f64, &'a str)>;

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
    from: &'a str,
}

/// The state that asks most of the bars of a face.
struct Governing<'a> {
    from: &'a str,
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
        let Some((moment, from)) = self.moments[face] else {
            return Ok(None);
        };
        let mut most = Governing {
            from,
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
                    from: at.from,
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

fn take<'a>(most: &mut Most<'a>, value: f64, from: &'a str) {
    if value > most.map_or(0.0, |(v, _)| v) {
        *most = Some((value, from));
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
        let plan = base.plan()?;
        let perimeters = footing.perimeters(base).map_err(&place)?;
        let cuts = cut_checks(footing, base, &plan)?;
        let read = |names, checks: &[_]| states(document, foundations, base, &plan, names, checks);
        let service = read(&footing.service, &cuts)?;
        let mut checks = cuts;
        checks.extend(perimeters.iter().map(|(checked, inside)| {
            let plan = &plan;
            Check::new(true, move |state| {
                let Some(contact) = &state.contact else {
                    return Ok(f64::INFINITY);
                };
                let (_, stresses) = pierce(checked, inside, base, plan, state, contact)?;
                let [most, least] = [stresses.largest, stresses.least].map(|s| s.stress.abs());
                Ok(most.max(least))
            })
        }));
        let strength = read(&footing.strength, &checks)?;
        let mut record = json!({"footing": footing.footing});
        let demands = demands(footing, base, &plan, &strength).map_err(&place)?;
        let in_service = self::demands(footing, base, &plan, &service).map_err(&place)?;
        let bars = Bars {
            options,
            cancel,
            demands: &demands,
            in_service: &in_service,
        };
        bars.compare(footing, &mut record, unchecked)?;
        let punched = punching(&perimeters, base, &plan, &strength).map_err(&place)?;
        if !punched.is_empty() {
            record["punching"] = json!(punched);
        }
        let mut unstable: Vec<&str> = Vec::new();
        for state in strength.iter().chain(&service) {
            if state.contact.is_none() && !unstable.contains(&state.from) {
                unstable.push(state.from);
            }
        }
        if !unstable.is_empty() {
            record["unstable"] = json!(unstable);
        }
        found.push(record);
    }
    Ok(found)
}

/// Upward pressure of the water less the weight, spread over the base, Pa.
fn spread(state: &State<'_>, plan: &Plan) -> f64 {
    (state.buoyancy - state.weight) / plan.area()
}

/// The two sides of the column in each direction.
const SIDES: [(usize, f64); 2] = [(0, -1.0), (1, 1.0)];

/// Upward force on the footing beyond a line, and its moment about it, per unit width of the
/// footing. The line is `at` from the node, on one side of direction `i`.
fn beyond(
    base: &Base,
    plan: &Plan,
    state: &State<'_>,
    contact: &Pressure,
    i: usize,
    (side, sense): (usize, f64),
    at: f64,
) -> Result<[f64; 2], EngineError> {
    let arm = limits(base, i)[side] * sense - at;
    if arm <= 0.0 {
        return Ok([0.0; 2]);
    }
    let width = base.size[1 - i];
    let (mut point, mut direction) = ([0.0; 2], [0.0; 2]);
    point[i] = sense * at;
    // The part beyond is to the left of the line.
    direction[1 - i] = if i == 0 { -sense } else { sense };
    let ground = plan.cut(contact.plane, Line { point, direction })?;
    let more = spread(state, plan) * arm;
    Ok([
        ground.force / width + more,
        ground.moment / width + more * arm / 2.0,
    ])
}

/// What may be worse between the extremes of a spectrum: at each side of the column, the moment
/// that stretches each face, the shear with either sign and, if it pulls the bars, both together.
fn cut_checks<'c>(
    footing: &Footing,
    base: &'c Base,
    plan: &'c Plan,
) -> Result<Vec<Check<'c>>, EngineError> {
    let half = footing.faces()?;
    let mut checks = Vec::new();
    for (i, face) in half.into_iter().enumerate() {
        let away = face + footing.shear_distances[i];
        for side in SIDES {
            let beyond = move |state: &State<'_>, at| match &state.contact {
                Some(contact) => beyond(base, plan, state, contact, i, side, at).map(Some),
                None => Ok(None),
            };
            for sign in [1.0, -1.0] {
                checks.push(Check::new(true, move |state| {
                    Ok(beyond(state, face)?.map_or(f64::INFINITY, |[_, moment]| sign * moment))
                }));
                checks.push(Check::new(true, move |state| {
                    Ok(beyond(state, away)?.map_or(f64::INFINITY, |[shear, _]| sign * shear))
                }));
                if footing.shear_tension {
                    // Only the bars know how much the shear adds: about its force times half the
                    // lever arm and the cotangent of the struts, which is near this one.
                    let lever = 0.75 * base.thickness;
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
    Ok(checks)
}

/// Moments and shears of each direction beyond the faces of the column. Without contact there
/// is no pressure to take them from.
fn demands<'a>(
    footing: &Footing,
    base: &Base,
    plan: &Plan,
    states: &[State<'a>],
) -> Result<[Demand<'a>; 2], EngineError> {
    let half = footing.faces()?;
    let bands = footing.widths(base);
    let mut found = <[Demand<'_>; 2]>::default();
    for state in states {
        let Some(contact) = &state.contact else {
            continue;
        };
        for (i, demand) in found.iter_mut().enumerate() {
            let width = base.size[1 - i];
            let crowded = width / bands[i];
            for side in SIDES {
                let beyond = |at| beyond(base, plan, state, contact, i, side, at);
                let [_, moment] = beyond(half[i])?;
                let [shear, farther] = beyond(half[i] + footing.shear_distances[i])?;
                let face = usize::from(moment < 0.0);
                take(
                    &mut demand.moments[face],
                    moment.abs() * crowded,
                    state.from,
                );
                take(&mut demand.shear, shear.abs(), state.from);
                if footing.shear_tension && shear != 0.0 {
                    demand.pulled.push(Pulled {
                        face,
                        moment: if face == 0 { farther } else { -farther } * crowded,
                        shear: shear.abs(),
                        crowded,
                        from: state.from,
                    });
                }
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

struct Bars<'a> {
    options: &'a Options,
    cancel: &'a CancelToken,
    demands: &'a [Demand<'a>; 2],
    in_service: &'a [Demand<'a>; 2],
}

impl Bars<'_> {
    fn compare(
        &self,
        footing: &Footing,
        record: &mut Value,
        unchecked: &mut Vec<Unchecked>,
    ) -> Result<(), Failure> {
        let sections = footing.sections(self.options)?;
        let (mut bending, mut shears) = (Vec::new(), Vec::new());
        let (mut concrete, mut steel, mut cracks) = <(Worst, Worst, Worst)>::default();
        for (i, direction) in DIRECTIONS.iter().enumerate() {
            let demand = &self.demands[i];
            let built = match &sections {
                Some(sections) => Some((sections[i], self.choose(sections[i], i)?)),
                None => None,
            };
            if let Some((_, chosen)) = &built {
                if let Some(options) = &chosen.record {
                    record["chosen"][*direction] = options.clone();
                }
            }
            let strip = match &built {
                Some((_, chosen)) => Some(strip(&chosen.parts, demand.is_pulled())?),
                None => None,
            };
            for (face, name) in FACES.iter().enumerate() {
                let Some((moment, from)) = demand.moments[face] else {
                    continue;
                };
                let mut entry =
                    json!({"direction": direction, "face": name, "from": from, "moment": moment});
                if let (Some(strip), Some((section, chosen))) = (&strip, &built) {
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
                        entry["from"] = json!(most.from);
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
            if let Some((force, from)) = demand.shear {
                let mut entry = json!({"direction": direction, "from": from, "force": force});
                if let Some((section, chosen)) = &built {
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
            let Some((input, chosen)) = &built else {
                continue;
            };
            let (Some(section), Some(Object(limits))) = (&chosen.parts.service, &input.service)
            else {
                continue;
            };
            for (force, face, moment, from) in self.service(&chosen.parts, i) {
                let state = section.service_state(force)?;
                let entry = |key: &str, value: f64| {
                    let mut entry = json!({"direction": direction, "face": FACES[face],
                        "from": from, "moment": moment});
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
    fn service(&self, parts: &Built, i: usize) -> Vec<([f64; 3], usize, f64, &str)> {
        let width = width(parts);
        let faces = self.in_service[i].moments.iter().zip([-1.0, 1.0]);
        let all = faces.enumerate().filter_map(|(face, (moment, sense))| {
            let (moment, from) = (*moment)?;
            Some(([0.0, sense * moment * width, 0.0], face, moment, from))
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

/// One record for each perimeter. What the column gives, less the pressure inside it, goes
/// through the perimeter: this is the equilibrium of the part of the footing inside.
fn punching(
    perimeters: &[(Checked, Plan)],
    base: &Base,
    plan: &Plan,
    states: &[State<'_>],
) -> Result<Vec<Value>, EngineError> {
    let mut found = Vec::new();
    for (checked, inside) in perimeters {
        let mut worst = Worst::default();
        for state in states {
            let Some(contact) = &state.contact else {
                continue;
            };
            let (load, stresses) = pierce(checked, inside, base, plan, state, contact)?;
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
        found.extend(worst.0.map(|(_, record)| record));
    }
    Ok(found)
}

/// What goes through a perimeter in one state, and its stresses.
fn pierce(
    checked: &Checked,
    inside: &Plan,
    base: &Base,
    plan: &Plan,
    state: &State<'_>,
    contact: &Pressure,
) -> Result<(Loads, Stresses), EngineError> {
    let [ground, x, y] = held(inside, contact.plane, base)?;
    let more = spread(state, plan) * inside.area();
    let center = inside.centroid();
    // The column pushes down, and the ground, up.
    let load = Loads {
        shear: ground + more - state.column.n,
        moment_x: state.column.mx + y + more * center[1],
        moment_y: state.column.my - x - more * center[0],
    };
    let stresses = checked
        .perimeter
        .stresses(load, checked.depth, checked.moment_shares)?;
    Ok((load, stresses))
}

/// Force of the ground on a part of the plan, and its first moments about the node along x
/// and y.
fn held(part: &Plan, plane: Plane, base: &Base) -> Result<[f64; 3], EngineError> {
    let low = [limits(base, 0)[0], limits(base, 1)[0]];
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
