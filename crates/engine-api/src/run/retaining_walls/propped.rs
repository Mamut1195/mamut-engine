//! Walls held by floors, struts or ties: what holds them, their spans, their strip and their
//! sections, in each case and with each seismic method.
use super::concrete::{gather, Compared, Cut};
use super::*;
use crate::retaining_walls::{Held, Place, ProppedWall};
use engine_geo::retaining::propped::{Peak, Solution};

/// A wall in one case, per metre.
struct Solved<'a> {
    from: &'a str,
    factors: &'a Factors,
    method: Option<&'a str>,
    found: Solution<'a>,
}

pub(super) fn execute(options: &Options, cancel: &CancelToken) -> Result<Vec<Value>, Failure> {
    let mut all = Vec::with_capacity(options.propped_walls.len());
    for Object(wall) in &options.propped_walls {
        cancel.check()?;
        let place = within(format!("In wall {}", wall.id));
        let held = wall.model().map_err(&place)?;
        let mut record = json!({"wall": wall.id});
        if !held.coefficients.is_empty() {
            record["coefficients"] = json!(held.coefficients);
        }
        let states = solve(options, &held, &wall.strength).map_err(&place)?;
        let cases = states.iter().map(|state| case(&held, state));
        let cases = cases.collect::<Result<Vec<_>, _>>().map_err(&place)?;
        record["cases"] = json!(cases);
        on_ground(&mut record, options, wall, &held, &states).map_err(&place)?;
        if wall.concrete.is_some() {
            record["concrete"] = json!(sections(options, wall, &held, &place, cancel)?);
        }
        all.push(record);
    }
    Ok(all)
}

/// Each case, once per seismic method if the earthquake pushes in it.
fn solve<'a>(
    options: &'a Options,
    held: &'a Held,
    names: &[String],
) -> Result<Vec<Solved<'a>>, EngineError> {
    let mut all = Vec::new();
    for name in names {
        let Case {
            id,
            factors: Object(factors),
        } = options.case(name)?;
        let mut methods: Vec<Option<&str>> = Vec::new();
        if factors.of(Action::Push(Cause::Seismic)) != 0.0 {
            methods.extend(held.methods().map(Some));
        }
        if methods.is_empty() {
            methods.push(None);
        }
        for method in methods {
            let found = held.solve(factors, method);
            all.push(Solved {
                from: id,
                factors,
                method,
                found: found.map_err(within(format!("case {id}")))?,
            });
        }
    }
    Ok(all)
}

fn case(held: &Held, state: &Solved<'_>) -> Result<Value, EngineError> {
    let found = &state.found;
    let foot = held.section(state.factors, found, held.wall.height())?;
    // A pinned foot leaves only what rounding does.
    let moment = if held.wall.fixed_foot {
        foot.moment
    } else {
        0.0
    };
    let supports = held.wall.supports.iter().zip(&found.reactions).enumerate();
    let supports = supports.map(|(i, (depth, reaction))| {
        json!({"depth": depth, "reaction": reaction, "along": held.along(i, *reaction)})
    });
    let spans = found.spans()?;
    let bent = |p: Peak| json!({"moment": p.value.abs(), "depth": p.depth});
    let spans = spans.iter().map(|s| {
        json!({"top": s.ends[0], "bottom": s.ends[1], "back": bent(s.back),
            "front": bent(s.front),
            "shear": {"force": s.shear.value.abs(), "depth": s.shear.depth}})
    });
    let mut record = json!({"case": state.from,
        "supports": supports.collect::<Vec<_>>(),
        "foot": {"horizontal": found.foot, "vertical": foot.compression, "moment": moment},
        "spans": spans.collect::<Vec<_>>()});
    if let Some(method) = state.method {
        record["seismic_method"] = json!(method);
    }
    Ok(record)
}

/// Contact of the strip in each case, and the worst pressure and sliding.
fn on_ground(
    record: &mut Value,
    options: &Options,
    wall: &ProppedWall,
    held: &Held,
    states: &[Solved<'_>],
) -> Result<(), EngineError> {
    let soil = wall.soil(options)?;
    let slab = wall.footing.as_ref().is_some_and(|f| f.0.slab);
    let (mut pressed, mut slid) = <(Worst, Worst)>::default();
    let mut fallen: Vec<&str> = Vec::new();
    let mut unstable: Vec<&str> = Vec::new();
    let mut pressures = Vec::with_capacity(states.len());
    for (i, state) in states.iter().enumerate() {
        let foot = held.section(state.factors, &state.found, held.wall.height())?;
        let Some((plan, load)) = held.on_base(state.factors, &foot)? else {
            return Ok(());
        };
        let from = state.from;
        let contact = plan.contact(load).map_err(within(format!("case {from}")))?;
        let mut base = json!({"vertical": load.n});
        let (mut stands, mut area) = (false, 0.0);
        if let Contact::Pressed(p) = contact {
            stands = true;
            area = p.contact_area;
            base["from_front"] = json!(p.resultant[0]);
            base["pressures"] = json!([p.at([0.0; 2]), p.at([plan.area(), 0.0])]);
            base["fraction"] = json!(p.contact_fraction);
            pressures.push((from, p));
        } else if !fallen.contains(&from) {
            fallen.push(from);
        }
        record["cases"][i]["footing"] = base;
        if let (Some(Object(sliding)), false) = (soil.and_then(|s| s.sliding.as_ref()), slab) {
            let result = footing::sliding(&SlidingInput {
                horizontal: [state.found.foot, 0.0],
                normal: load.n.max(0.0),
                friction: Friction::Coefficient(sliding.friction),
                adhesion: sliding.adhesion,
                adhesion_area: area,
                passive: None,
            })?;
            let resisted = options.factors().sliding * result.resistance;
            stands &= compare(&mut slid, from, result.demand, resisted);
        }
        if !stands && !unstable.contains(&from) {
            unstable.push(from);
        }
    }
    // A case that falls with one seismic method does not stand with the others.
    for (from, p) in pressures.iter().filter(|(from, _)| !fallen.contains(from)) {
        pressed.add(p.max, || {
            let mut at = json!({"from": from, "pressure": p.max, "from_front": p.max_point[0]});
            if let Some(most) = soil.and_then(|s| s.pressure) {
                at["utilization"] = json!(p.max / most);
            }
            at
        });
    }
    pressed.write(record, "pressure");
    slid.write(record, "sliding");
    if !unstable.is_empty() {
        record["unstable"] = json!(unstable);
    }
    Ok(())
}

fn sections<'a>(
    options: &'a Options,
    wall: &ProppedWall,
    held: &'a Held,
    place: &dyn Fn(EngineError) -> EngineError,
    cancel: &CancelToken,
) -> Result<Vec<Value>, Failure> {
    let Some(Object(asked)) = &wall.concrete else {
        return Ok(vec![]);
    };
    let strength = solve(options, held, &asked.strength).map_err(place)?;
    let service = solve(options, held, &asked.service).map_err(place)?;
    let mut parts = Vec::new();
    for part in asked.parts() {
        cancel.check()?;
        let Place::Propped(depth) = part.place else {
            continue;
        };
        let cuts = |states: &[Solved<'a>], away: f64| {
            let all = states.iter().map(|s| cut(held, s, depth, away));
            all.collect::<Result<Vec<_>, _>>().map_err(place)
        };
        let shear = cuts(&strength, part.shear_distance)?;
        let demands = gather(cuts(&strength, 0.0)?, shear, cuts(&service, 0.0)?, false);
        let mut one = json!({"part": part.place.name(), "depth": depth});
        let compared = Compared {
            name: part.place.name(),
            section: part.section(options).map_err(place)?,
            faces: part.place.faces(),
        };
        concrete::compare(&mut one, compared, &demands, place, cancel)?;
        parts.push(one);
    }
    Ok(parts)
}

/// Forces of a section, with the largest shear at a distance to each side of it.
fn cut<'a>(held: &Held, state: &Solved<'a>, depth: f64, away: f64) -> Result<Cut<'a>, EngineError> {
    let own = held.section(state.factors, &state.found, depth)?;
    let height = held.wall.height();
    let side = |at: f64, k: usize| -> Result<f64, EngineError> {
        if !(0.0..=height).contains(&at) {
            return Ok(0.0);
        }
        Ok(held.section(state.factors, &state.found, at)?.shear[k])
    };
    let [above, below] = if away > 0.0 {
        [side(depth - away, 1)?, side(depth + away, 0)?]
    } else {
        own.shear
    };
    Ok(Cut {
        from: state.from,
        axial: -own.compression,
        moment: -own.moment,
        shear: if above.abs() > below.abs() {
            above
        } else {
            below
        },
    })
}
