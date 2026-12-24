//! Trusses of `concrete_design`: the loads of a strip, from its cuts to the nodes of a truss.
use super::forces::{number, results, Extremes};
use super::*;
use crate::concrete_sections::Choice;
use crate::concrete_trusses::{Across, PlaneForce, Shape, TrussInput};
use crate::run::concrete_choice::{bar_orders, describe, stirrup_orders};
use crate::run::concrete_trusses::{fit, trim, Fitted, Load, Usage};
use engine_design::struts::NodeForce;

/// Loads on the nodes, and the force at the start of the strip that they balance.
type Carried = (Vec<NodeForce>, PlaneForce);

/// A cut of a strip: its distance from the start and its forces.
type Cut = (f64, PlaneForce);

/// Largest forces of a strip that its truss does not take: shear and moment out of its plane,
/// and torsion.
type Outside = [f64; 3];

/// Where a load comes from: the place of its strip in the truss, its case, the force at the
/// start, and what the section uses.
struct Source<'a> {
    strip: usize,
    name: &'a str,
    force: PlaneForce,
    taken: f64,
}

/// One record per truss and strip, with the case that loads it most. What the truss does not
/// take goes to its section, which adds a record to `strips`, or to `unchecked`.
///
/// The shares of the truss and of the section add up. Both may use the same bars and concrete:
/// if each one resists its forces with a share `u` of the strength, the stresses of both
/// together are within the strength when the shares add up to 1 at most.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
    document: &Value,
    strips: &mut Vec<Value>,
    unchecked: &mut Vec<Unchecked>,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::new();
    for Object(input) in &options.trusses {
        let asked = input.asked(options)?;
        let place = |strip: &str, name: &str| {
            within(format!("In truss {}, strip {strip}, {name}", input.id))
        };
        // Forces that the truss does not take, for each strip and case.
        let mut rest = Vec::new();
        let mut longest = 0.0_f64;
        for strip in &input.strips {
            let length = length(e, Bar::Strip(strip))?;
            longest = longest.max(length);
            for name in &input.strength {
                cancel.check()?;
                let strength = outside(input, strip, length, name, document)?;
                rest.push(Demands {
                    strength,
                    service: Vec::new(),
                });
            }
        }
        let carried = |shape: &Shape, taken: &[f64]| -> Result<_, Failure> {
            let (mut all, mut from) = (vec![], vec![]);
            let mut taken = taken.iter();
            for (i, strip) in input.strips.iter().enumerate() {
                let length = length(e, Bar::Strip(strip))?;
                for name in &input.strength {
                    cancel.check()?;
                    let taken = taken.next().copied().unwrap_or(0.0);
                    let extremes = results(document, name)?;
                    let loads = loads(input, shape, strip, length, &extremes);
                    for (nodes, force) in loads.map_err(place(strip, name))? {
                        all.push(Load { nodes, taken });
                        from.push(Source {
                            strip: i,
                            name,
                            force,
                            taken,
                        });
                    }
                }
            }
            Ok((all, from))
        };
        let shapes = input.shapes(e)?;
        let Pair {
            section,
            taken,
            fitted,
        } = pair(
            options,
            asked,
            &rest,
            longest,
            |taken| fit(&shapes, |shape| Ok(carried(shape, taken)?.0), cancel),
            |fitted, taken| Ok(fitted.resists(&carried(&fitted.shape, taken)?.0, &mut 0)?),
            cancel,
        )?;
        let (all, from) = carried(&fitted.shape, &taken)?;
        let fitted = trim(input, e, fitted, &all, cancel)?;
        let mut rest = rest.into_iter();
        for (i, strip) in input.strips.iter().enumerate() {
            let own = rest.by_ref().take(input.strength.len());
            let demands = &Demands {
                strength: own.flat_map(|d| d.strength).collect(),
                service: Vec::new(),
            };
            let mut worst: Option<(Usage, &Source<'_>)> = None;
            for (load, source) in all.iter().zip(&from).filter(|(_, s)| s.strip == i) {
                cancel.check()?;
                let usage = fitted.usage(load).map_err(place(strip, source.name))?;
                if worst
                    .as_ref()
                    .is_none_or(|(most, _)| usage.share > most.share)
                {
                    worst = Some((usage, source));
                }
            }
            let (usage, source) = worst.ok_or_else(|| lost(strip))?;
            let mut record = json!({"truss": input.id, "strip": strip, "from": source.name,
                "force": source.force.local(input.across())});
            fitted.write(&usage, &mut record);
            let [shear, moment, torsion] = largest(input, demands);
            record["outside"] = json!({"shear": shear, "moment": moment, "torsion": torsion});
            if asked.is_some() {
                record["outside"]["utilization"] = json!(source.taken);
            }
            found.push(record);
            let place = format!("truss {}, strip {strip}", input.id);
            if let (Some(asked), Some(chosen)) = (&asked, &section) {
                let mut record =
                    json!({"strip": strip, "truss": input.id, "section": asked.section.id});
                compare(&place, &mut record, asked, chosen, demands)?;
                unchecked.extend(left_out(place, asked, &record, demands));
                strips.push(record);
            } else {
                unchecked.extend(alone(place, largest(input, demands), demands));
            }
        }
    }
    Ok(found)
}

/// The section and the truss that share the forces.
struct Pair {
    section: Option<Chosen>,
    /// What the section uses in each strip and case.
    taken: Vec<f64>,
    fitted: Fitted,
}

/// Takes the stirrups with least steel that resist with some bars and ties, and with them the
/// bars and ties with least steel together, on the `length` of a strip. If none resists, the
/// largest ones.
///
/// `fit` gives the ties for what the section uses, and `resists` tells whether they are enough
/// when there was nothing to choose.
fn pair(
    options: &Options,
    asked: Option<Asked<'_>>,
    rest: &[Demands<'_>],
    length: f64,
    fit: impl Fn(&[f64]) -> Result<Fitted, Failure>,
    resists: impl Fn(&Fitted, &[f64]) -> Result<bool, Failure>,
    cancel: &CancelToken,
) -> Result<Pair, Failure> {
    let nothing = vec![0.0; rest.len()];
    let Some(asked) = asked else {
        return Ok(Pair {
            section: None,
            fitted: fit(&nothing)?,
            taken: nothing,
        });
    };
    let input = asked.section;
    let build = |choice: &Choice, tries: bool| -> Result<(Chosen, Vec<f64>), Failure> {
        let parts = options.build(input, choice)?;
        let chosen = Chosen {
            parts,
            record: None,
        };
        let mut taken = Vec::with_capacity(rest.len());
        for demands in rest {
            let mut record = json!({});
            match compare("the section", &mut record, &asked, &chosen, demands) {
                Ok(()) => taken.push(share(&record)),
                // No equilibrium: another option may have it.
                Err(Failure(Status::NotConverged, _)) if tries => taken.push(f64::INFINITY),
                Err(failure) => return Err(failure),
            }
        }
        Ok((chosen, taken))
    };
    if !input.has_options() {
        let (chosen, taken) = build(&Choice::default(), false)?;
        return Ok(Pair {
            section: Some(chosen),
            fitted: fit(&taken)?,
            taken,
        });
    }
    let bars = bar_orders(input)?;
    let hoops = stirrup_orders(input)?;
    // No section leaves more than all the strength to the truss.
    let free = fit(&nothing)?;
    let possible = resists(&free, &nothing)?;
    // Uses of the section that left too little to every truss.
    let mut short: Vec<Vec<f64>> = Vec::new();
    for &stirrups in hoops.iter().filter(|_| possible) {
        let mut best: Option<(f64, Pair)> = None;
        for (area, taken) in &bars {
            cancel.check()?;
            let steel = area * length;
            if (best.as_ref()).is_some_and(|(least, _)| steel + free.volume >= *least) {
                break;
            }
            let choice = Choice {
                bars: taken.clone(),
                stirrups,
            };
            let (mut chosen, taken) = build(&choice, true)?;
            let more = |other: &Vec<f64>| taken.iter().zip(other).all(|(a, b)| a >= b);
            if taken.iter().any(|share| *share > 1.0) || short.iter().any(more) {
                continue;
            }
            let fitted = fit(&taken)?;
            if !resists(&fitted, &taken)? {
                short.push(taken);
                continue;
            }
            let all = steel + fitted.volume;
            if best.as_ref().is_none_or(|(least, _)| all < *least) {
                chosen.record = Some(describe(input, &choice, *area, true)?);
                let section = Some(chosen);
                best = Some((
                    all,
                    Pair {
                        section,
                        taken,
                        fitted,
                    },
                ));
            }
        }
        if let Some((_, pair)) = best {
            return Ok(pair);
        }
    }
    let (area, bars) = bars.last().cloned().unwrap_or_default();
    let choice = Choice {
        bars,
        stirrups: hoops.last().copied().unwrap_or(0),
    };
    let (mut chosen, taken) = build(&choice, false)?;
    let alone = taken.iter().all(|share| *share <= 1.0);
    chosen.record = Some(describe(input, &choice, area, alone)?);
    Ok(Pair {
        section: Some(chosen),
        fitted: fit(&taken)?,
        taken,
    })
}

/// Largest share of the strength in the record of a section.
fn share(record: &Value) -> f64 {
    let keys = ["strength", "stirrups", "struts", "plain"];
    let shares = keys.map(|key| number(&record[key]["utilization"]));
    shares.into_iter().fold(0.0, f64::max)
}

/// Forces of a strip without those that its truss takes: the axial force and, in its plane, the
/// shear and the moment. The moment out of its plane has what slenderness adds. What rounding
/// leaves counts as zero.
fn outside<'a>(
    input: &TrussInput,
    strip: &str,
    length: f64,
    name: &'a str,
    document: &Value,
) -> Result<Vec<Forces<'a>>, Failure> {
    let (shear, moment) = match input.across() {
        Across::Y => (0, 2),
        Across::Z => (1, 1),
    };
    let mut whole = Demands {
        strength: forces(document, name, Bar::Strip(strip))?,
        service: Vec::new(),
    };
    let least = ROUNDING * size(&whole);
    if let Some(slenderness) = input.slenderness() {
        // It adds nothing at the ends, so they alone would hide it.
        let mut places = whole.strength.iter().map(|f| f.position);
        if !places.any(|at| (0.25..=0.75).contains(&at)) {
            let text = format!(
                "strip {strip}: `slenderness` of truss {} needs a position between 0.25 and 0.75.",
                input.id
            );
            return Err(EngineError::new("ENG-E-0010", text).into());
        }
        slenderness::bend(&slenderness, length, &mut whole.strength).map_err(within(format!(
            "In truss {}, strip {strip}, {name}",
            input.id
        )))?;
    }
    let clean = |v: &mut f64| {
        if v.abs() <= least {
            *v = 0.0;
        }
    };
    for f in &mut whole.strength {
        f.shear[shear] = 0.0;
        f.largest[shear] = 0.0;
        for row in &mut f.bending {
            row[0] = 0.0;
            row[moment] = 0.0;
            row.iter_mut().for_each(clean);
        }
        f.shear.iter_mut().for_each(clean);
        f.largest.iter_mut().for_each(clean);
        clean(&mut f.torsion);
    }
    Ok(whole.strength)
}

fn largest(input: &TrussInput, demands: &Demands<'_>) -> Outside {
    let (shear, moment) = match input.across() {
        Across::Y => (1, 1),
        Across::Z => (0, 2),
    };
    let mut most = [0.0_f64; 3];
    for f in &demands.strength {
        let bent = f
            .bending
            .iter()
            .fold(0.0, |m: f64, r| m.max(r[moment].abs()));
        let here = [f.shear[shear].abs(), bent, f.torsion.abs()];
        most = [0, 1, 2].map(|i| most[i].max(here[i]));
    }
    most
}

/// What a truss without a section leaves out, unless it is rounding.
fn alone(
    place: String,
    [shear, moment, torsion]: Outside,
    demands: &Demands<'_>,
) -> Option<Unchecked> {
    let forces = [shear, moment, torsion];
    let above = forces.iter().any(|v| *v > ROUNDING * size(demands));
    above.then(|| Unchecked {
        place,
        size: forces.iter().fold(0.0, |m: f64, v| m.max(*v)),
        forces: format!(
            "out of its plane V {shear:.4e} N and M {moment:.4e} N·m, and T {torsion:.4e} N·m"
        ),
    })
}

fn loads(
    input: &TrussInput,
    shape: &Shape,
    strip: &str,
    length: f64,
    extremes: &Extremes<'_>,
) -> Result<Vec<Carried>, EngineError> {
    let mut sides = Vec::with_capacity(extremes.len());
    for (case, _) in extremes {
        sides.push(cuts(input, case, strip, length)?);
    }
    match sides.as_slice() {
        [cuts] => Ok(vec![together(shape, cuts)?]),
        [most, least] => apart(shape, most, least),
        _ => Err(lost(strip)),
    }
}

/// Every load of the strip goes to the nearest gate, with the moment of moving it, so the
/// truss has at its start the forces of the strip.
fn together(shape: &Shape, cuts: &[Cut]) -> Result<Carried, EngineError> {
    let mut nodes = Vec::new();
    let mut beyond = PlaneForce::default();
    for (i, gate) in shape.gates.iter().enumerate().rev() {
        let (x, force) = match i.checked_sub(1) {
            Some(before) => between(cuts, shape.gates[before].at, gate.at)?,
            None => cuts[0],
        };
        // `beyond` is what the farther gates take, about the plane of this one.
        if let Some(next) = shape.gates.get(i + 1) {
            beyond = beyond.moved(gate.at - next.at);
        }
        let here = force.moved(gate.at - x);
        nodes.extend(gate.share(here.less(beyond))?);
        beyond = here;
    }
    Ok((nodes, beyond.moved(-shape.gates[0].at)))
}

/// Cut nearest to halfway between two gates. The loads on its plane go to the first one.
fn between(cuts: &[Cut], from: f64, to: f64) -> Result<Cut, EngineError> {
    let near = 1e-9 * to.abs();
    let middle = (from + to) / 2.0;
    let inside = cuts
        .iter()
        .filter(|(x, _)| from - near <= *x && *x < to - near);
    let nearest = inside.rev().min_by(|a, b| {
        let [a, b] = [a, b].map(|(x, _)| (x - middle).abs());
        a.total_cmp(&b)
    });
    nearest.copied().ok_or_else(|| {
        let text = format!("the strip has no cut between {from} and {to} m to separate the loads.");
        EngineError::new("ENG-E-0010", text)
    })
}

/// Both extremes of a spectrum, whose forces do not act together: every combination of them,
/// which is on the safe side.
///
/// The axial force and the shear are those at the start, which has all the loads of the strip,
/// and the moment that of the cut nearest to the gate.
fn apart(shape: &Shape, most: &[Cut], least: &[Cut]) -> Result<Vec<Carried>, EngineError> {
    let gate = &shape.gates[0];
    let away = |i: &usize| (most[*i].0 - gate.at).abs();
    let near = (0..most.len()).min_by(|a, b| away(a).total_cmp(&away(b)));
    let near = near.unwrap_or(0);
    let (first, last) = (most[0].1, least[0].1);
    let couples = [most[near].1.couple, least[near].1.couple];
    let slack = away(&near) * first.shear.abs().max(last.shear.abs());
    let couples = [
        couples[0].max(couples[1]) + slack,
        couples[0].min(couples[1]) - slack,
    ];
    let mut loads = Vec::with_capacity(8);
    for axial in [first.axial, last.axial] {
        for shear in [first.shear, last.shear] {
            for couple in couples {
                let force = PlaneForce {
                    axial,
                    shear,
                    couple,
                };
                loads.push((gate.share(force)?, force.moved(-gate.at)));
            }
        }
    }
    Ok(loads)
}

fn lost(strip: &str) -> EngineError {
    let text = format!("The results have no forces of strip {strip}.");
    EngineError::new("ENG-E-0012", text)
}

fn cuts(
    input: &TrussInput,
    case: &Value,
    strip: &str,
    length: f64,
) -> Result<Vec<Cut>, EngineError> {
    let mut strips = case["strips"].as_array().into_iter().flatten();
    let found = strips.find(|s| s["id"] == *strip);
    let stations = found.and_then(|s| s["stations"].as_array());
    let stations = stations.filter(|s| !s.is_empty());
    let cut = |s: &Value| {
        let forces = [0, 1, 2, 3, 4, 5].map(|i| number(&s["forces_local"][i]));
        let force = PlaneForce::read(forces, input.across());
        (number(&s["position"]) * length, force)
    };
    let stations = stations.ok_or_else(|| lost(strip))?;
    Ok(stations.iter().map(cut).collect())
}
