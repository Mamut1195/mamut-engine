//! Compares the sections of `concrete_design` with the forces of the finished analysis.
//!
//! [`forces`] reads them, of a member or of a strip, and [`slenderness`] adds what a slender
//! member needs. [`deflections`] integrates the curvature of its sections. [`capacity`] replaces the forces of
//! the analysis with those of members that have yielded. [`walls`] takes the forces of a group
//! at each story, and from there on compares them as those of a member. [`trusses`] takes the loads
//! of a strip to a truss of struts and ties, and [`slabs`] the moments of shells to their bars.
mod capacity;
mod cuts;
mod deflections;
mod footings;
pub(super) mod forces;
mod infills;
pub(super) mod slabs;
mod slenderness;
pub(super) mod stations;
mod straps;
mod tendons;
mod trusses;
pub(super) mod walls;

use self::cuts::{Cuts, Sections};
use self::forces::{forces, Bar, Beside, Forces};
use self::infills::Pushes;
use self::stations::Along;
use super::concrete_choice::{choose, cracks_fit, every, widest_crack, within_limit, Chosen};
use super::concrete_sections::{point, section};
use super::*;
use crate::concrete_line::ends;
use crate::concrete_members::{Asked, Check};
use crate::concrete_sections::{within, Built, Options};
use crate::input::Object;
use engine_core::math;
use std::rc::Rc;

/// Forces that a section has to resist, and those of service.
pub(super) struct Demands<'a> {
    pub strength: Vec<Forces<'a>>,
    pub service: Vec<Forces<'a>>,
}

/// Forces without anything to resist them.
pub(super) struct Unchecked {
    place: String,
    /// The largest of them.
    size: f64,
    forces: String,
}

/// Forces smaller than this part of the largest one are what rounding leaves.
const ROUNDING: f64 = 1e-6;

/// The largest of a value and its record.
#[derive(Default)]
pub(super) struct Worst(pub Option<(f64, Value)>);

impl Worst {
    pub fn add(&mut self, value: f64, record: impl FnOnce() -> Value) {
        if self.0.as_ref().is_none_or(|(most, _)| value > *most) {
            self.0 = Some((value, record()));
        }
    }

    pub fn write(self, object: &mut Value, key: &str) {
        if let Some((_, record)) = self.0 {
            object[key] = record;
        }
    }
}

/// Adds `concrete_sections`, `concrete_members`, and what else the design asks for to a
/// document with the results.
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
    let (mut found, mut strips) = (vec![], vec![]);
    let mut built = Vec::with_capacity(options.members.len());
    let mut choices = Vec::with_capacity(options.members.len());
    let mut unchecked = Vec::new();
    let staged = tendons::Tendons::new(e)?;
    let pushes = Pushes::new(e, options)?;
    for Object(check) in &options.members {
        let asked = check.asked(options.section(&check.section)?);
        let bars = bars(e, check)?;
        let mut all = Vec::new();
        if asked.section.has_options() {
            for &bar in &bars {
                let read = demands((e, options), check, bar, document, &staged, &pushes);
                all.push(read.map_err(|f| bar.blame(f))?);
            }
        }
        let chosen = reinforce(options, &asked, &all, cancel)?;
        let sections = Sections::new(options, asked.section);
        for bar in bars {
            cancel.check()?;
            if check.strength.is_empty() && check.service.is_empty() {
                continue; // It only gives its curvature to a deflection.
            }
            let demands = demands((e, options), check, bar, document, &staged, &pushes);
            let demands = demands.map_err(|f| bar.blame(f))?;
            let (mut record, list) = match bar {
                Bar::Member(id, _) => (json!({"member": id}), &mut found),
                Bar::Strip(id) => (json!({"strip": id}), &mut strips),
            };
            record["section"] = json!(check.section);
            if let Some(range) = check.range {
                record["range"] = json!(range);
            }
            let place = bar.to_string();
            let cuts = Cuts::new(&check.bars, length(e, bar)?);
            let with = |f: &Forces<'_>| sections.at(&cuts, f);
            compare_with(&place, &mut record, &asked, &chosen, &demands, with)
                .map_err(|f| bar.blame(f))?;
            if let Some(shear) = chosen.parts.shear.as_ref().filter(|_| check.shear_resisted) {
                // The bars and the tendons of a place do not change its webs.
                let resisted = json!([shear.strength(0)?, shear.strength(1)?]);
                for key in ["stirrups", "struts", "plain"] {
                    if let Some(worst) = record.get_mut(key) {
                        worst["resisted"] = resisted.clone();
                    }
                }
            }
            if let Some(Object(wanted)) = &check.stations {
                let along = Along {
                    options,
                    asked,
                    wanted,
                    sections: &sections,
                    cuts: &cuts,
                    chosen: &chosen,
                };
                let records = along.records(&place, &demands, cancel);
                record["stations"] = json!(records.map_err(|f| bar.blame(f))?);
            }
            unchecked.extend(left_out(place, &asked, &record, &demands));
            list.push(record);
        }
        built.push(chosen.parts);
        choices.push(chosen.choice);
    }
    let walls = walls::execute(e, options, cancel, document, &mut unchecked)?;
    let carried = trusses::execute(e, options, cancel, document, &mut strips, &mut unchecked)?;
    let watched = slabs::punching::take_watched(document);
    let flat = slabs::execute(
        (e, options),
        (&built, &choices),
        cancel,
        document,
        watched,
        &mut unchecked,
    )?;
    let based = footings::execute(e, options, cancel, document, &mut unchecked)?;
    let tied = straps::execute(e, options, cancel, document, &mut unchecked)?;
    let moved = deflections::execute(e, options, &built, cancel, document)?;
    let [sheared, joined] = capacity::execute(e, options, &built, &pushes, cancel, document)?;
    document["concrete_sections"] = json!(sections);
    document["concrete_members"] = json!(found);
    if !strips.is_empty() {
        document["concrete_strips"] = json!(strips);
    }
    if !options.walls.is_empty() {
        document["concrete_walls"] = json!(walls);
    }
    if !options.trusses.is_empty() {
        document["concrete_trusses"] = json!(carried);
    }
    if !options.slabs.is_empty() {
        document["concrete_slabs"] = json!(flat);
    }
    if !options.footings.is_empty() {
        document["concrete_footings"] = json!(based);
    }
    if !options.straps.is_empty() {
        document["concrete_straps"] = json!(tied);
    }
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
    hide_joints(e, document)
}

/// Takes out of the results the strips that only the design reads.
fn hide_joints(e: &input::Execution, document: &mut Value) -> Result<(), Failure> {
    let hidden: Vec<_> = crate::concrete_punching::joints(e)?
        .into_iter()
        .map(|joint| joint.id)
        .collect();
    if hidden.is_empty() {
        return Ok(());
    }
    let clean = |results: &mut Value| {
        let Some(results) = results.as_object_mut() else {
            return;
        };
        if let Some(strips) = results.get_mut("strips").and_then(Value::as_array_mut) {
            strips.retain(|s| hidden.iter().all(|id| s["id"] != **id));
            if strips.is_empty() {
                results.remove("strips");
            }
        }
    };
    for key in ["cases", "combinations", "seismic_combinations", "envelopes"] {
        let list = document.get_mut(key).and_then(Value::as_array_mut);
        for case in list.into_iter().flatten() {
            clean(case);
            for part in ["results", "maximum", "minimum"] {
                if let Some(part) = case.get_mut(part) {
                    clean(part);
                }
            }
        }
    }
    let steps = document.pointer_mut("/convergence/steps");
    for step in steps.and_then(Value::as_array_mut).into_iter().flatten() {
        clean(&mut step["results"]);
    }
    Ok(())
}

/// The section with the options that all the demands need, if it has any.
pub(super) fn reinforce(
    options: &Options,
    asked: &Asked<'_>,
    all: &[Demands<'_>],
    cancel: &CancelToken,
) -> Result<Chosen, Failure> {
    let input = asked.section;
    let strength: Vec<_> = all.iter().flat_map(|d| &d.strength).collect();
    let service: Vec<_> = all.iter().flat_map(|d| &d.service).collect();
    let rows = |all: &[&Forces<'_>]| -> Vec<(usize, [f64; 3])> {
        let row = |(i, f): (usize, &&Forces<'_>)| f.bending.iter().map(move |r| (i, *r)).collect();
        all.iter().enumerate().flat_map::<Vec<_>, _>(row).collect()
    };
    let (bending, cracking) = (rows(&strength), rows(&service));
    let (mut sheared, mut bent, mut cracked) = (0, 0, 0);
    let in_service = input.service.as_ref().map(|s| &s.0);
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
                let force = pulled(asked, parts, strength[*i], *row)?;
                within_limit(section.utilization(force), 1.0)
            })?;
            Ok(resists
                && every(&cracking, &mut cracked, |(_, row)| {
                    cracks_fit(in_service, parts, *row)
                })?)
        },
    )
}

/// The members of a check and then its strips.
fn bars<'a>(e: &input::Execution, check: &'a Check) -> Result<Vec<Bar<'a>>, Failure> {
    let mut bars = Vec::with_capacity(check.members.len() + check.strips.len());
    for &id in &check.members {
        let index = e.model.members.iter().position(|m| m.id.0 == id);
        let index =
            index.ok_or_else(|| EngineError::new("ENG-E-0012", "Validation missed a member."))?;
        bars.push(Bar::Member(id, index));
    }
    bars.extend(check.strips.iter().map(|id| Bar::Strip(id)));
    Ok(bars)
}

/// Length of the deformable part of a member, or of the axis of a strip.
pub(super) fn length(e: &input::Execution, bar: Bar<'_>) -> Result<f64, Failure> {
    Ok(match bar {
        Bar::Member(_, index) => {
            let [a, b] = ends(e, index)?;
            math::hypot(math::hypot(b[0] - a[0], b[1] - a[1]), b[2] - a[2])
        }
        Bar::Strip(id) => {
            let strip = e.strips.iter().find(|s| s.id == id);
            strip.map_or(0.0, |s| s.axis().1)
        }
    })
}

/// Forces that load a bar in every case and combination of its check.
fn demands<'a>(
    (e, options): (&'a input::Execution, &'a Options),
    check: &'a Check,
    bar: Bar<'_>,
    document: &Value,
    staged: &tendons::Tendons<'_>,
    pushes: &Pushes<'a>,
) -> Result<Demands<'a>, Failure> {
    let read = |names: &'a [String], strength: bool| -> Result<Vec<Forces<'a>>, Failure> {
        let mut all = Vec::new();
        for name in names {
            let found = forces(document, name, bar)?;
            let found = Cuts::new(&check.bars, length(e, bar)?).places(found);
            let member = match bar {
                Bar::Member(id, _) => Some(id),
                Bar::Strip(_) => None,
            };
            for state in pushes.states(member.as_slice(), document, name, strength)? {
                let mut found = found.clone();
                if let Some(id) = member {
                    state.add(id, &mut found)?;
                }
                staged.count(e, options, check, bar, document, &mut found)?;
                if let (Some(Object(input)), true) = (&check.slenderness, strength) {
                    slenderness::bend(input, length(e, bar)?, &mut found).map_err(|e| {
                        within(format!("In {bar}, {name}"))(e.with("case", name.as_str()))
                    })?;
                }
                if let Some([from, to]) = check.range {
                    found.retain(|f| from <= f.position && f.position <= to);
                }
                if found.is_empty() {
                    let message =
                        format!("concrete_design: {name} has no station of {bar} in range.");
                    return Err(EngineError::new("ENG-E-0010", message).into());
                }
                all.extend(found);
            }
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
    asked: &Asked<'_>,
    parts: &Built,
    f: &Forces<'_>,
    [axial, my, mz]: [f64; 3],
) -> Result<[f64; 3], EngineError> {
    let tension = match &parts.shear {
        Some(shear) if asked.shear_tension => {
            let [y, z, torsion] = f.largest;
            shear.usage([y, z], torsion)?.longitudinal
        }
        _ => 0.0,
    };
    Ok([axial + tension, my, mz])
}

/// Adds to a record where each value is largest. `part` is what the section belongs to.
pub(super) fn compare(
    part: &str,
    result: &mut Value,
    asked: &Asked<'_>,
    chosen: &Chosen,
    demands: &Demands<'_>,
) -> Result<(), Failure> {
    compare_with(part, result, asked, chosen, demands, |_| Ok(None))
}

/// The same where the section can change along the part: `own` gives the one of a place, or
/// none for the chosen one.
fn compare_with(
    part: &str,
    result: &mut Value,
    asked: &Asked<'_>,
    chosen: &Chosen,
    demands: &Demands<'_>,
    own: impl Fn(&Forces<'_>) -> Result<Option<Rc<Built>>, EngineError>,
) -> Result<(), Failure> {
    let mut worst: Option<Rc<Built>> = None;
    let at = |f: &Forces<'_>| blamed(part, asked, f);
    let (mut bending, mut stirrups, mut struts, mut plain) =
        <(Worst, Worst, Worst, Worst)>::default();
    let mut unresisted = [0.0; 3];
    for f in &demands.strength {
        let own = own(f).map_err(at(f))?;
        let parts = own.as_deref().unwrap_or(&chosen.parts);
        let before = bending.0.as_ref().map(|(most, _)| *most);
        let all = [f.shear[0].abs(), f.shear[1].abs(), f.torsion.abs()];
        let mut left = all;
        if let Some(shear) = &parts.shear {
            let used = shear.usage(f.shear, f.torsion).map_err(at(f))?;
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
                let force = pulled(asked, parts, f, *row).map_err(at(f))?;
                let share = strength.utilization(force).map_err(at(f))?;
                bending.add(share, || {
                    let mut place = place(f);
                    place["utilization"] = json!(share);
                    place["force"] = json!(force);
                    crossed(&mut place, f);
                    place
                });
            }
        }
        if bending.0.as_ref().map(|(most, _)| *most) != before {
            worst = own;
        }
    }
    let parts = worst.as_deref().unwrap_or(&chosen.parts);
    if let (Some((_, record)), Some(strength)) = (&mut bending.0, &parts.strength) {
        let force = &record["force"];
        let force = [0, 1, 2].map(|i| force[i].as_f64().unwrap_or(0.0));
        if let Some(p) = strength.strength_along(force)? {
            record["resisted"] = point(asked.section, strength, &p);
        }
    }
    bending.write(result, "strength");
    stirrups.write(result, "stirrups");
    struts.write(result, "struts");
    plain.write(result, "plain");
    if !asked.strength.is_empty() {
        result["unresisted"] =
            json!({"shear": [unresisted[0], unresisted[1]], "torsion": unresisted[2]});
    }
    let (mut concrete, mut steel, mut cracks) = <(Worst, Worst, Worst)>::default();
    let (mut prestressed, mut walls) = <(Worst, Worst)>::default();
    if let Some(Object(limits)) = &asked.section.service {
        for f in &demands.service {
            let own = own(f).map_err(at(f))?;
            let Some(section) = &own.as_deref().unwrap_or(&chosen.parts).service else {
                continue;
            };
            for force in &f.bending {
                let state = section.service_state(*force).map_err(at(f))?;
                let record = |key: &str, value: f64| {
                    let mut place = place(f);
                    place["force"] = json!(force);
                    place[key] = json!(value);
                    crossed(&mut place, f);
                    place
                };
                let most = state
                    .concrete_stress
                    .iter()
                    .fold(0.0, |m: f64, s| m.max(*s));
                concrete.add(most, || record("stress", most));
                if let Some(wall) = asked.section.governing(&state.walls) {
                    walls.add(wall["slenderness"].as_f64().unwrap_or(0.0), || {
                        let mut place = place(f);
                        place["force"] = json!(force);
                        place["wall"] = wall;
                        crossed(&mut place, f);
                        place
                    });
                }
                // The tendons are the last bars.
                let (bars, tendons) = state.bars.split_at(state.bars.len() - f.tendons.len());
                let most = bars.iter().fold(0.0, |m: f64, b| m.max(b[1]));
                steel.add(most, || record("stress", most));
                if !tendons.is_empty() {
                    let most = tendons.iter().fold(0.0, |m: f64, b| m.max(b[1]));
                    prestressed.add(most, || record("stress", most));
                }
                let width = widest_crack(limits, section, &state).map_err(at(f))?;
                if let Some(width) = width {
                    cracks.add(width, || record("width", width));
                }
            }
        }
    }
    concrete.write(result, "concrete_stress");
    steel.write(result, "steel_stress");
    prestressed.write(result, "tendon_stress");
    walls.write(result, "wall_stress");
    cracks.write(result, "crack_width");
    if let Some(options) = &chosen.record {
        result["chosen"] = options.clone();
    }
    Ok(())
}

/// The same error, saying in which place of what it happened.
fn blamed(part: &str, asked: &Asked<'_>, f: &Forces<'_>) -> impl Fn(EngineError) -> EngineError {
    let (section, from, position) = (asked.section.id.clone(), f.from.to_owned(), f.position);
    let place = within(format!("In {part}, {from}, x/L {position}"));
    move |error| {
        let error = error.with("section_id", section.as_str());
        place(error.with("case", from.as_str()).with("position", position))
    }
}

/// What nothing in the section resists, unless it is rounding beside the other forces.
pub(super) fn left_out(
    place: String,
    asked: &Asked<'_>,
    record: &Value,
    demands: &Demands<'_>,
) -> Option<Unchecked> {
    let left = record.get("unresisted")?;
    let number = |v: &Value| v.as_f64().unwrap_or(0.0);
    let forces = [&left["shear"][0], &left["shear"][1], &left["torsion"]].map(number);
    let [vy, vz, torsion] = forces;
    let above = forces.iter().any(|v| *v > ROUNDING * size(demands));
    above.then(|| Unchecked {
        place: format!("{place}, section {}", asked.section.id),
        size: forces.iter().fold(0.0, |m: f64, v| m.max(*v)),
        forces: format!("Vy {vy:.4e} N, Vz {vz:.4e} N, T {torsion:.4e} N·m"),
    })
}

/// Largest value among the forces of strength.
fn size(demands: &Demands<'_>) -> f64 {
    let all = demands.strength.iter().flat_map(|f| {
        let bending = f.bending.iter().flatten().copied();
        bending.chain(f.shear).chain([f.torsion])
    });
    all.fold(0.0, |m: f64, v| m.max(v.abs()))
}

/// One warning for all the checks, with the one that leaves out most.
pub(super) fn warn(document: &mut Value, unchecked: &[Unchecked]) {
    let Some(worst) = unchecked.iter().max_by(|a, b| a.size.total_cmp(&b.size)) else {
        return;
    };
    let message = format!(
        "{} checks of concrete_design have forces that nothing in them resists, so they are not checked. Worst: {}, {}.",
        unchecked.len(),
        worst.place,
        worst.forces
    );
    push_warning(document, "API-W-UNCHECKED-SHEAR", message);
}

/// Adds the tendons that the section has in a place.
fn crossed(place: &mut Value, f: &Forces<'_>) {
    if !f.tendons.is_empty() {
        let each = f.tendons.iter().map(|t| {
            let bar = t.strand.bar;
            json!({"id": t.id, "at": [bar.y, bar.z], "stress": t.strand.stress})
        });
        place["tendons"] = each.collect();
    }
}

fn place(f: &Forces<'_>) -> Value {
    let mut place = json!({"from": f.from, "position": f.position});
    if let Some(side) = f.side {
        place["side"] = json!(side);
    }
    infills::write(&mut place, &f.infills);
    place
}
