//! Trusses of `concrete_design`: the loads of a strip, from its cuts to the nodes of a truss.
use super::forces::{number, results, Extremes};
use super::*;
use crate::concrete_trusses::{Across, PlaneForce, Shape, TrussInput};
use crate::run::concrete_trusses::{fit, Load, Usage};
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
        let shapes = input.shapes(e)?;
        let section = match input.asked(options)? {
            Some(asked) => Some((asked, reinforce(options, &asked, &[], cancel)?)),
            None => None,
        };
        let place = |strip: &str, name: &str| {
            within(format!("In truss {}, strip {strip}, {name}", input.id))
        };
        let (mut rest, mut taken) = (vec![], vec![]);
        for strip in &input.strips {
            let mut all = Vec::new();
            for name in &input.strength {
                cancel.check()?;
                let mut own = Demands {
                    strength: outside(input, strip, name, document)?,
                    service: Vec::new(),
                };
                if let Some((asked, chosen)) = &section {
                    let mut record = json!({});
                    compare(&format!("strip {strip}"), &mut record, asked, chosen, &own)?;
                    taken.push(share(&record));
                } else {
                    taken.push(0.0);
                }
                all.append(&mut own.strength);
            }
            rest.push(Demands {
                strength: all,
                service: Vec::new(),
            });
        }
        let carried = |shape: &Shape| -> Result<(Vec<Load>, Vec<Source<'_>>), Failure> {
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
        let fitted = fit(&shapes, |shape| Ok(carried(shape)?.0), cancel)?;
        let (all, from) = carried(fitted.shape)?;
        for (i, (strip, demands)) in input.strips.iter().zip(&rest).enumerate() {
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
            if section.is_some() {
                record["outside"]["utilization"] = json!(source.taken);
            }
            found.push(record);
            let place = format!("truss {}, strip {strip}", input.id);
            if let Some((asked, chosen)) = &section {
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

/// Largest share of the strength in the record of a section.
fn share(record: &Value) -> f64 {
    let keys = ["strength", "stirrups", "struts", "plain"];
    let shares = keys.map(|key| number(&record[key]["utilization"]));
    shares.into_iter().fold(0.0, f64::max)
}

/// Forces of a strip without those that its truss takes: the axial force and, in its plane, the
/// shear and the moment. What rounding leaves counts as zero.
fn outside<'a>(
    input: &TrussInput,
    strip: &str,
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
