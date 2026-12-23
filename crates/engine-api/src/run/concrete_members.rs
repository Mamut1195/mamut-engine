//! Compares the sections of `concrete_design` with the forces of the finished analysis.
//!
//! [`forces`] reads them, [`slenderness`] adds what a slender member needs, and
//! [`deflections`] integrates the curvature of its sections. [`capacity`] replaces the forces of
//! the analysis with those of members that have yielded.
mod capacity;
mod deflections;
mod forces;
mod slenderness;

use self::forces::{forces, Forces};
use super::concrete_choice::{choose, cracks_fit, every, widest_crack, within_limit, Chosen};
use super::concrete_sections::{point, section};
use super::*;
use crate::concrete_line::ends;
use crate::concrete_members::Check;
use crate::concrete_sections::{within, Built, Input, Options};
use crate::input::Object;
use engine_core::math;

/// Forces of a member that its section has to resist, and those of service.
struct Demands<'a> {
    strength: Vec<Forces<'a>>,
    service: Vec<Forces<'a>>,
}

/// Largest shear and torsion without anything to resist them.
struct Unchecked {
    member: u32,
    section: String,
    forces: [f64; 3],
}

/// The largest of a value and its record.
#[derive(Default)]
struct Worst(Option<(f64, Value)>);

impl Worst {
    fn add(&mut self, value: f64, record: impl FnOnce() -> Value) {
        if self.0.as_ref().is_none_or(|(most, _)| value > *most) {
            self.0 = Some((value, record()));
        }
    }

    fn write(self, object: &mut Value, key: &str) {
        if let Some((_, record)) = self.0 {
            object[key] = record;
        }
    }
}

/// Adds `concrete_sections`, `concrete_members`, and `concrete_deflections` to a document with
/// the results.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<(), Failure> {
    let mut sections = Vec::with_capacity(options.sections.len());
    for Object(input) in &options.sections {
        sections.push(section(options, input, cancel)?);
    }
    let (mut found, mut built) = (vec![], Vec::with_capacity(options.members.len()));
    let mut unchecked = Vec::new();
    for Object(check) in &options.members {
        let input = options.sections.iter().find(|s| s.0.id == check.section);
        let Some(Object(input)) = input else {
            return Err(EngineError::new("ENG-E-0012", "Validation missed a section.").into());
        };
        let chosen = reinforce(e, options, check, input, cancel, document)?;
        for &id in &check.members {
            cancel.check()?;
            if check.strength.is_empty() && check.service.is_empty() {
                continue; // It only gives its curvature to a deflection.
            }
            let demands = demands(e, check, id, document)?;
            let mut record = member(id, check, input, &chosen.parts, &demands)?;
            if let Some(options) = &chosen.record {
                record["chosen"] = options.clone();
            }
            unchecked.extend(left_out(id, check, &record, &demands));
            found.push(record);
        }
        built.push(chosen.parts);
    }
    let moved = deflections::execute(e, options, &built, cancel, document)?;
    let [sheared, joined] = capacity::execute(e, options, &built, cancel, document)?;
    document["concrete_sections"] = json!(sections);
    document["concrete_members"] = json!(found);
    if !options.deflections.is_empty() {
        document["concrete_deflections"] = json!(moved);
    }
    if !options.capacity_shears.is_empty() {
        document["concrete_capacity_shears"] = json!(sheared);
    }
    if !options.joints.is_empty() {
        document["concrete_joints"] = json!(joined);
    }
    warn(document, &unchecked);
    Ok(())
}

/// The section of a check, with the options that all its members need.
fn reinforce(
    e: &input::Execution,
    options: &Options,
    check: &Check,
    input: &Input,
    cancel: &CancelToken,
    document: &Value,
) -> Result<Chosen, Failure> {
    let (mut strength, mut service) = (vec![], vec![]);
    if input.has_options() {
        for &id in &check.members {
            let found = demands(e, check, id, document)?;
            strength.extend(found.strength);
            service.extend(found.service);
        }
    }
    let rows = |all: &[Forces<'_>]| -> Vec<(usize, [f64; 3])> {
        let row = |(i, f): (usize, &Forces<'_>)| f.bending.iter().map(move |r| (i, *r)).collect();
        all.iter().enumerate().flat_map::<Vec<_>, _>(row).collect()
    };
    let (bending, cracking) = (rows(&strength), rows(&service));
    let (mut sheared, mut bent, mut cracked) = (0, 0, 0);
    let asked = input.service.as_ref().map(|s| &s.0);
    choose(
        options,
        input,
        cancel,
        |parts| {
            let Some(shear) = &parts.shear else {
                return Ok(true);
            };
            every(&strength, &mut sheared, |f| {
                let used = shear.usage(f.shear, f.torsion)?;
                Ok(used.stirrups.max(used.struts) <= 1.0)
            })
        },
        |parts| {
            let resists = every(&bending, &mut bent, |(i, row)| {
                let Some(section) = &parts.strength else {
                    return Ok(true);
                };
                let force = pulled(check, parts, &strength[*i], *row)?;
                within_limit(section.utilization(force), 1.0)
            })?;
            Ok(resists
                && every(&cracking, &mut cracked, |(_, row)| {
                    cracks_fit(asked, parts, *row)
                })?)
        },
    )
}

/// Forces that load a member in every case and combination of its check.
fn demands<'a>(
    e: &input::Execution,
    check: &'a Check,
    id: u32,
    document: &Value,
) -> Result<Demands<'a>, Failure> {
    let index = e.model.members.iter().position(|m| m.id.0 == id);
    let index =
        index.ok_or_else(|| EngineError::new("ENG-E-0012", "Validation missed a member."))?;
    let read = |names: &'a [String], slender: bool| -> Result<Vec<Forces<'a>>, Failure> {
        let mut all = Vec::new();
        for name in names {
            let mut found = forces(document, name, (id, index))?;
            if let (Some(Object(input)), true) = (&check.slenderness, slender) {
                let [a, b] = ends(e, index)?;
                let length = math::hypot(math::hypot(b[0] - a[0], b[1] - a[1]), b[2] - a[2]);
                slenderness::bend(input, length, &mut found)
                    .map_err(within(format!("Member {id}, {name}")))?;
            }
            if let Some([from, to]) = check.range {
                found.retain(|f| from <= f.position && f.position <= to);
            }
            if found.is_empty() {
                let message =
                    format!("concrete_design: {name} has no station of member {id} in range.");
                return Err(EngineError::new("ENG-E-0010", message).into());
            }
            all.extend(found);
        }
        Ok(all)
    };
    Ok(Demands {
        strength: read(&check.strength, true)?,
        service: read(&check.service, false)?,
    })
}

/// Forces on the bars and the concrete, with the tension of shear if the check asks for it.
fn pulled(
    check: &Check,
    parts: &Built,
    f: &Forces<'_>,
    [axial, my, mz]: [f64; 3],
) -> Result<[f64; 3], EngineError> {
    let tension = match &parts.shear {
        Some(shear) if check.shear_tension => shear.usage(f.shear, f.torsion)?.longitudinal,
        _ => 0.0,
    };
    Ok([axial + tension, my, mz])
}

fn member(
    id: u32,
    check: &Check,
    input: &Input,
    parts: &Built,
    demands: &Demands<'_>,
) -> Result<Value, Failure> {
    let within_member =
        |f: &Forces<'_>| within(format!("Member {id}, {}, x/L {}", f.from, f.position));
    let mut result = json!({"member": id, "section": check.section});
    if let Some(range) = check.range {
        result["range"] = json!(range);
    }
    let (mut bending, mut stirrups, mut struts, mut plain) =
        <(Worst, Worst, Worst, Worst)>::default();
    let mut unresisted = [0.0; 3];
    for f in &demands.strength {
        let all = [f.shear[0].abs(), f.shear[1].abs(), f.torsion.abs()];
        let mut left = all;
        if let Some(shear) = &parts.shear {
            let used = shear.usage(f.shear, f.torsion).map_err(within_member(f))?;
            let record = |share: f64| {
                let mut place = place(f);
                place["utilization"] = json!(share);
                place["shear"] = json!(f.shear);
                place["torsion"] = json!(f.torsion);
                place["longitudinal"] = json!(used.longitudinal);
                place
            };
            if shear.has_webs() {
                stirrups.add(used.stirrups, || record(used.stirrups));
                struts.add(used.struts, || record(used.struts));
            }
            if let Some(share) = shear.plain_usage(f.shear, f.torsion) {
                plain.add(share, || record(share));
            }
            left = shear.unresisted(f.shear, f.torsion);
        }
        for i in 0..3 {
            unresisted[i] = left[i].max(unresisted[i]);
        }
        if let Some(strength) = &parts.strength {
            for row in &f.bending {
                let force = pulled(check, parts, f, *row).map_err(within_member(f))?;
                let share = strength.utilization(force).map_err(within_member(f))?;
                bending.add(share, || {
                    let mut place = place(f);
                    place["utilization"] = json!(share);
                    place["force"] = json!(force);
                    place
                });
            }
        }
    }
    if let (Some((_, record)), Some(strength)) = (&mut bending.0, &parts.strength) {
        let force = &record["force"];
        let force = [0, 1, 2].map(|i| force[i].as_f64().unwrap_or(0.0));
        if let Some(p) = strength.strength_along(force)? {
            record["resisted"] = point(&p);
        }
    }
    bending.write(&mut result, "strength");
    stirrups.write(&mut result, "stirrups");
    struts.write(&mut result, "struts");
    plain.write(&mut result, "plain");
    if !check.strength.is_empty() {
        result["unresisted"] =
            json!({"shear": [unresisted[0], unresisted[1]], "torsion": unresisted[2]});
    }
    let (mut concrete, mut steel, mut cracks) = <(Worst, Worst, Worst)>::default();
    if let (Some(section), Some(Object(asked))) = (&parts.service, &input.service) {
        for f in &demands.service {
            for force in &f.bending {
                let state = section.service_state(*force).map_err(within_member(f))?;
                let record = |key: &str, value: f64| {
                    let mut place = place(f);
                    place["force"] = json!(force);
                    place[key] = json!(value);
                    place
                };
                let most = state
                    .concrete_stress
                    .iter()
                    .fold(0.0, |m: f64, s| m.max(*s));
                concrete.add(most, || record("stress", most));
                let most = state.bars.iter().fold(0.0, |m: f64, b| m.max(b[1]));
                steel.add(most, || record("stress", most));
                let width = widest_crack(asked, section, &state).map_err(within_member(f))?;
                if let Some(width) = width {
                    cracks.add(width, || record("width", width));
                }
            }
        }
    }
    concrete.write(&mut result, "concrete_stress");
    steel.write(&mut result, "steel_stress");
    cracks.write(&mut result, "crack_width");
    Ok(result)
}

/// What nothing in the section resists, unless it is rounding beside the other forces.
fn left_out(id: u32, check: &Check, record: &Value, demands: &Demands<'_>) -> Option<Unchecked> {
    let left = record.get("unresisted")?;
    let number = |v: &Value| v.as_f64().unwrap_or(0.0);
    let forces = [&left["shear"][0], &left["shear"][1], &left["torsion"]].map(number);
    let all = demands.strength.iter().flat_map(|f| {
        let bending = f.bending.iter().flatten().copied();
        bending.chain(f.shear).chain([f.torsion])
    });
    let largest = all.fold(0.0, |m: f64, v| m.max(v.abs()));
    forces
        .iter()
        .any(|v| *v > 1e-6 * largest)
        .then(|| Unchecked {
            member: id,
            section: check.section.clone(),
            forces,
        })
}

/// One warning for all the members, with the one that leaves out most.
fn warn(document: &mut Value, unchecked: &[Unchecked]) {
    let size = |u: &Unchecked| u.forces.iter().fold(0.0, |m: f64, v| m.max(*v));
    let Some(worst) = unchecked.iter().max_by(|a, b| size(a).total_cmp(&size(b))) else {
        return;
    };
    let [vy, vz, torsion] = worst.forces;
    let message = format!(
        "{} checks of concrete_design have shear or torsion that nothing in their section resists, so it is not checked. Worst: member {}, section {}, Vy {vy:.4e} N, Vz {vz:.4e} N, T {torsion:.4e} N·m.",
        unchecked.len(),
        worst.member,
        worst.section
    );
    push_warning(document, "API-W-UNCHECKED-SHEAR", message);
}

fn place(f: &Forces<'_>) -> Value {
    let mut place = json!({"from": f.from, "position": f.position});
    if let Some(side) = f.side {
        place["side"] = json!(side);
    }
    place
}
