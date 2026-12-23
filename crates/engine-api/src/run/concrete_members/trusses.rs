//! Trusses of `concrete_design`: the loads of a strip, from its cuts to the nodes of a truss.
use super::forces::{number, results, Extremes};
use super::*;
use crate::concrete_trusses::{Built, PlaneForce, TrussInput};
use engine_design::struts::NodeForce;

/// Loads on the nodes, and the force at the start of the strip that they balance.
type Load = (Vec<NodeForce>, PlaneForce);

/// A cut of a strip: its distance from the start and its forces.
type Cut = (f64, PlaneForce);

/// One record per truss and strip, with the case that loads it most.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
    document: &Value,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::new();
    for Object(input) in &options.trusses {
        let built = input.build()?;
        for strip in &input.strips {
            let length = length(e, Bar::Strip(strip))?;
            let mut worst = Worst::default();
            for name in &input.strength {
                cancel.check()?;
                let place = || within(format!("In truss {}, strip {strip}, {name}", input.id));
                let extremes = results(document, name)?;
                for load in loads(input, &built, strip, length, &extremes).map_err(place())? {
                    let (share, forces) = compare(&built, &load.0).map_err(place())?;
                    worst.add(share, || {
                        json!({"truss": input.id, "strip": strip, "from": name,
                            "utilization": share, "force": load.1.local(input.across),
                            "bars": bars(input, &forces)})
                    });
                }
            }
            found.extend(worst.0.map(|(_, record)| record));
        }
    }
    Ok(found)
}

/// Demand over strength and the forces of the bars under the demand.
fn compare(built: &Built, load: &[NodeForce]) -> Result<(f64, Vec<f64>), EngineError> {
    if load.iter().flat_map(|(_, f)| f).all(|v| *v == 0.0) {
        return Ok((0.0, Vec::new()));
    }
    // Without fixed loads there is always a solution, if only that of no load.
    let strength = built.truss.strength(&[], load)?;
    let strength = strength.filter(|s| s.factor > 1e-9).ok_or_else(|| {
        let text = "no forces in its bars balance the loads: it needs more bars or supports, or bars that work in both senses.";
        EngineError::new("ENG-E-0007", text)
    })?;
    let forces = strength.forces.iter().map(|f| f / strength.factor);
    Ok((1.0 / strength.factor, forces.collect()))
}

fn bars(input: &TrussInput, forces: &[f64]) -> Value {
    let bar = |(i, Object(bar)): (usize, &Object<crate::concrete_trusses::BarInput>)| {
        let force = forces.get(i).copied().unwrap_or(0.0);
        let strength = if force < 0.0 {
            bar.compression
        } else {
            bar.tension
        };
        let share = if force == 0.0 {
            0.0
        } else {
            force.abs() / strength
        };
        json!({"id": bar.id, "force": force, "utilization": share})
    };
    input.bars.iter().enumerate().map(bar).collect()
}

fn loads(
    input: &TrussInput,
    built: &Built,
    strip: &str,
    length: f64,
    extremes: &Extremes<'_>,
) -> Result<Vec<Load>, EngineError> {
    let mut sides = Vec::with_capacity(extremes.len());
    for (case, _) in extremes {
        sides.push(cuts(input, case, strip, length)?);
    }
    match sides.as_slice() {
        [cuts] => Ok(vec![together(built, cuts)?]),
        [most, least] => apart(built, most, least),
        _ => Err(lost(strip)),
    }
}

/// Every load of the strip goes to the nearest gate, with the moment of moving it, so the
/// truss has at its start the forces of the strip.
fn together(built: &Built, cuts: &[Cut]) -> Result<Load, EngineError> {
    let mut nodes = Vec::new();
    let mut beyond = PlaneForce::default();
    for (i, gate) in built.gates.iter().enumerate().rev() {
        let (x, force) = match i.checked_sub(1) {
            Some(before) => between(cuts, built.gates[before].at, gate.at)?,
            None => cuts[0],
        };
        // `beyond` is what the farther gates take, about the plane of this one.
        if let Some(next) = built.gates.get(i + 1) {
            beyond = beyond.moved(gate.at - next.at);
        }
        let here = force.moved(gate.at - x);
        nodes.extend(gate.share(here.less(beyond))?);
        beyond = here;
    }
    Ok((nodes, beyond.moved(-built.gates[0].at)))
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
fn apart(built: &Built, most: &[Cut], least: &[Cut]) -> Result<Vec<Load>, EngineError> {
    let gate = &built.gates[0];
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
        let force = PlaneForce::read(forces, input.across);
        (number(&s["position"]) * length, force)
    };
    let stations = stations.ok_or_else(|| lost(strip))?;
    Ok(stations.iter().map(cut).collect())
}
