//! Trusses of `concrete_design`: the loads of a strip, from its cuts to the nodes of a truss.
use super::forces::{number, results, Extremes};
use super::*;
use crate::concrete_trusses::{Across, PlaneForce, Shape, TrussInput};
use crate::run::concrete_trusses::{fit, Usage};
use engine_design::struts::NodeForce;

/// Loads on the nodes, and the force at the start of the strip that they balance.
type Load = (Vec<NodeForce>, PlaneForce);

/// A cut of a strip: its distance from the start and its forces.
type Cut = (f64, PlaneForce);

/// Largest forces of a strip that its truss does not take: shear and moment out of its plane,
/// and torsion.
type Outside = [f64; 3];

/// One record per truss and strip, with the case that loads it most. What the truss does not
/// take goes to its section, which adds a record to `strips`, or to `unchecked`.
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
        let shape = input.shape(e)?;
        let place = |strip: &str, name: &str| {
            within(format!("In truss {}, strip {strip}, {name}", input.id))
        };
        let (mut all, mut from, mut rest) = (vec![], vec![], vec![]);
        for strip in &input.strips {
            let length = length(e, Bar::Strip(strip))?;
            for name in &input.strength {
                cancel.check()?;
                let extremes = results(document, name)?;
                let loads = loads(input, &shape, strip, length, &extremes);
                for (load, force) in loads.map_err(place(strip, name))? {
                    all.push(load);
                    from.push((strip, name, force));
                }
            }
            rest.push(outside(input, strip, document)?);
        }
        let fitted = fit(&shape, &all, cancel)?;
        for (strip, demands) in input.strips.iter().zip(&rest) {
            let mut worst: Option<(Usage, Value)> = None;
            for (load, (_, name, force)) in all.iter().zip(&from).filter(|(_, f)| f.0 == strip) {
                cancel.check()?;
                let usage = fitted.usage(load).map_err(place(strip, name))?;
                if worst
                    .as_ref()
                    .is_none_or(|(most, _)| usage.share > most.share)
                {
                    let force = force.local(input.across());
                    let record =
                        json!({"truss": input.id, "strip": strip, "from": name, "force": force});
                    worst = Some((usage, record));
                }
            }
            let (usage, mut record) = worst.ok_or_else(|| lost(strip))?;
            fitted.write(&usage, &mut record);
            let [shear, moment, torsion] = largest(input, demands);
            record["outside"] = json!({"shear": shear, "moment": moment, "torsion": torsion});
            found.push(record);
        }
        match input.asked(options)? {
            Some(asked) => {
                let chosen = reinforce(options, &asked, &rest, cancel)?;
                for (strip, demands) in input.strips.iter().zip(&rest) {
                    cancel.check()?;
                    let mut record =
                        json!({"strip": strip, "truss": input.id, "section": asked.section.id});
                    let place = format!("truss {}, strip {strip}", input.id);
                    compare(&place, &mut record, &asked, &chosen, demands)?;
                    unchecked.extend(left_out(place, &asked, &record, demands));
                    strips.push(record);
                }
            }
            None => {
                for (strip, demands) in input.strips.iter().zip(&rest) {
                    let place = format!("truss {}, strip {strip}", input.id);
                    unchecked.extend(alone(place, largest(input, demands), demands));
                }
            }
        }
    }
    Ok(found)
}

/// Forces of a strip without the shear and the moment that its truss takes. The axial force
/// stays, because it acts with the moment out of the plane.
fn outside<'a>(
    input: &'a TrussInput,
    strip: &str,
    document: &Value,
) -> Result<Demands<'a>, Failure> {
    let (shear, moment) = match input.across() {
        Across::Y => (0, 2),
        Across::Z => (1, 1),
    };
    let mut strength = Vec::new();
    for name in &input.strength {
        for mut f in forces(document, name, Bar::Strip(strip))? {
            f.shear[shear] = 0.0;
            f.largest[shear] = 0.0;
            for row in &mut f.bending {
                row[moment] = 0.0;
            }
            strength.push(f);
        }
    }
    Ok(Demands {
        strength,
        service: Vec::new(),
    })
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
) -> Result<Vec<Load>, EngineError> {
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
fn together(shape: &Shape, cuts: &[Cut]) -> Result<Load, EngineError> {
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
fn apart(shape: &Shape, most: &[Cut], least: &[Cut]) -> Result<Vec<Load>, EngineError> {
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
