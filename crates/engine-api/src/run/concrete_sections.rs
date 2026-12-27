//! Runs `concreteSections` and writes its results.
use super::concrete_choice::{choose, cracks_fit, every, within_limit};
use super::concrete_members::stations::constant_axial;
use super::*;
use crate::concrete_sections::{within, Demand, Input, Options, ServiceInput, StrengthInput};
use crate::concrete_sections::{WebInput, WebParts};
use crate::{analysis_input::Analysis, input::Object};
use engine_design::section::{Balanced, Section, SectionStrength, StrengthPoint};
use engine_design::shear::{combined, Combined};

pub(crate) fn budget(_: &input::Execution) -> usize {
    4
}

pub(crate) fn execute(
    e: &input::Execution,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    document: &mut Value,
    total: usize,
) -> Result<(), Failure> {
    let Some(Analysis::ConcreteSections {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent section dispatch.").into());
    };
    let mut found = Vec::with_capacity(options.sections.len());
    for Object(input) in &options.sections {
        found.push(section(options, input, cancel)?);
    }
    step(cancel, progress, "concreteSections", total - 1, total)?;
    document["concrete_sections"] = json!(found);
    if !options.trusses.is_empty() {
        document["concrete_trusses"] = json!(super::concrete_trusses::alone(e, options, cancel)?);
    }
    Ok(())
}

/// A section alone, against its own demands.
pub(super) fn section(
    options: &Options,
    input: &Input,
    cancel: &CancelToken,
) -> Result<Value, Failure> {
    let mut result = json!({"id": input.id});
    if input.has_options() && !input.has_demands() {
        return Ok(result); // The members that have it choose.
    }
    let bending: Vec<_> = input.strength.iter().flat_map(|s| &s.0.demands).collect();
    let in_service = input.service.as_ref().map(|s| &s.0);
    let cracking: Vec<_> = in_service.iter().flat_map(|s| &s.demands).collect();
    let (mut bent, mut cracked) = (0, 0);
    let chosen = choose(
        options,
        input,
        cancel,
        |parts| {
            let mut used = Vec::new();
            for (Object(w), parts) in input.webs.iter().zip(&parts.webs) {
                for Object(d) in &w.demands {
                    let tube = parts.torsion.as_ref().map(|t| (&t.tube, d.torsion));
                    used.push(combined(&parts.web, &parts.stirrups, d.shear, tube)?);
                }
            }
            if let (Some(Object(asked)), Some(parts)) = (&input.shear, &parts.shear) {
                for Object(d) in &asked.demands {
                    used.push(parts.usage(d.shear, d.torsion)?);
                }
            }
            Ok(used.iter().all(|u| u.stirrups.max(u.struts) <= 1.0))
        },
        |parts| {
            let resists = every(&bending, &mut bent, |Object(d)| match &parts.strength {
                Some(section) => within_limit(section.utilization(d.force), 1.0),
                None => Ok(true),
            })?;
            Ok(resists
                && every(&cracking, &mut cracked, |Object(d)| {
                    cracks_fit(in_service, parts, d.force)
                })?)
        },
    )?;
    if let Some(record) = chosen.record {
        result["chosen"] = record;
    }
    if let Some(stages) = options.construction(input, &chosen.choice)? {
        result["construction"] = stages;
    }
    let built = chosen.parts;
    if let (Some(Object(asked)), Some(section)) = (&input.strength, &built.strength) {
        result["strength"] = strength(input, asked, section, cancel)?;
    }
    if let (Some(Object(asked)), Some(section)) = (&input.service, &built.service) {
        result["service"] = service(input, asked, section, cancel)?;
    }
    if !input.webs.is_empty() {
        let webs = input.webs.iter().zip(&built.webs);
        let webs: Result<Vec<_>, Failure> = webs.map(|(Object(w), parts)| web(w, parts)).collect();
        result["webs"] = json!(webs?);
    }
    if let (Some(Object(asked)), Some(parts)) = (&input.shear, &built.shear) {
        let mut demands = Vec::with_capacity(asked.demands.len());
        for Object(d) in &asked.demands {
            let used = parts.usage(d.shear, d.torsion)?;
            let mut record = usage(&d.id, &used);
            if let Some(share) = parts.plain_usage(d.shear, d.torsion) {
                record["plain"] = json!(share);
            }
            demands.push(record);
        }
        result["shear"] = json!({ "demands": demands });
    }
    Ok(result)
}

fn place(section: &str, demand: &Demand) -> impl Fn(EngineError) -> EngineError {
    within(format!("Section {section}, demand {}", demand.id))
}

fn usage(id: &str, used: &Combined) -> Value {
    json!({"id": id, "stirrups": used.stirrups, "struts": used.struts,
        "longitudinal": used.longitudinal})
}

pub(super) fn point(input: &Input, section: &SectionStrength, p: &StrengthPoint) -> Value {
    let mut record = json!({"force": p.force, "factor": p.factor, "angle": p.angle,
        "face_strain": p.face_strain, "bar_strain": p.bar_strain, "capped": p.capped});
    if input.has_slender_walls() {
        if let Some(wall) = input.governing(&section.walls(p)) {
            record["wall"] = wall;
        }
    }
    record
}

fn strength(
    input: &Input,
    asked: &StrengthInput,
    section: &SectionStrength,
    cancel: &CancelToken,
) -> Result<Value, Failure> {
    let mut demands = Vec::with_capacity(asked.demands.len());
    for Object(demand) in &asked.demands {
        cancel.check()?;
        let at = place(&input.id, demand);
        let mut record = json!({"id": demand.id,
            "utilization": section.utilization(demand.force).map_err(&at)?});
        // A demand of zero has no direction in which to look for the strength.
        if let Some(p) = section.strength_along(demand.force).map_err(&at)? {
            record["resisted"] = point(input, section, &p);
        }
        if asked.constant_axial {
            record["constant_axial"] = constant_axial(input, section, demand.force).map_err(&at)?;
        }
        demands.push(record);
    }
    let mut diagrams = Vec::with_capacity(asked.diagrams.len());
    for Object(diagram) in &asked.diagrams {
        cancel.check()?;
        let curve = section.curve(diagram.angle, diagram.points)?;
        let points: Vec<_> = curve.iter().map(|p| point(input, section, p)).collect();
        diagrams.push(json!({"angle": diagram.angle, "points": points}));
    }
    let mut result = json!({"pure_compression": section.pure_compression(),
        "pure_tension": section.pure_tension(), "demands": demands, "diagrams": diagrams});
    if !asked.balanced.is_empty() {
        let mut states = Vec::with_capacity(asked.balanced.len());
        for (i, Object(state)) in asked.balanced.iter().enumerate() {
            cancel.check()?;
            let found = section
                .balanced(state.angle, state.axial, state.yield_strain)
                .map_err(within(format!("Section {}, balanced {i}", input.id)))?;
            states.push(balanced(input, section, state.axial, &found));
        }
        result["balanced"] = json!(states);
    }
    Ok(result)
}

fn balanced(input: &Input, section: &SectionStrength, axial: f64, found: &Balanced) -> Value {
    let mut record = json!({"axial": axial, "neutral_axis": found.neutral_axis,
        "point": point(input, section, &found.point)});
    if let Some(steel) = &found.steel {
        record["steel"] = json!({"area": steel.area, "depth": steel.depth,
            "effective_area": steel.effective_area, "ratio": steel.ratio(),
            "balanced_area": steel.balanced_area, "balanced_ratio": steel.balanced_ratio(),
            "concrete_area": steel.concrete_area, "concrete_ratio": steel.concrete_ratio()});
    }
    record
}

fn service(
    input: &Input,
    asked: &ServiceInput,
    section: &Section,
    cancel: &CancelToken,
) -> Result<Value, Failure> {
    let mut demands = Vec::with_capacity(asked.demands.len());
    for Object(demand) in &asked.demands {
        cancel.check()?;
        let at = place(&input.id, demand);
        let state = section.service_state(demand.force).map_err(&at)?;
        let bars = state.bars.iter();
        let bars: Vec<_> = bars
            .map(|[strain, stress]| json!({"strain": strain, "stress": stress}))
            .collect();
        let mut record = json!({"id": demand.id, "strains": state.strains, "angle": state.angle,
            "face_strain": state.face_strain, "far_strain": state.far_strain,
            "concrete_stress": state.concrete_stress, "bars": bars});
        if !state.profiles.is_empty() {
            record["profiles"] = json!(state.profiles);
        }
        if let Some(wall) = input.governing(&state.walls) {
            record["wall"] = wall;
        }
        if let Some(stiffness) = state.stiffness(demand.force) {
            record["stiffness"] = json!(stiffness);
        }
        if let Some(Object(cracks)) = &asked.cracks {
            let width = state
                .crack_width(cracks.spacing, cracks.stiffening)
                .map_err(&at)?;
            record["crack_width"] = json!({"bar": width.bar, "face": width.face});
        }
        if let Some(bond) = asked.bond() {
            if let Some(cracks) = section.cracks(&state, &bond).map_err(&at)? {
                record["crack_width"] = json!({"bar": cracks.width.bar, "face": cracks.width.face});
                record["cracks"] = json!({"spacing": cracks.spacing,
                    "stiffening": cracks.stiffening, "ratio": cracks.ratio,
                    "cover": cracks.cover, "diameter": cracks.diameter});
            }
        }
        if let Some(stiffening) = asked.stiffening() {
            let mean = section.mean_state(demand.force, &stiffening).map_err(&at)?;
            record["mean"] = json!({"strains": mean.strains, "cracked": mean.cracked});
        }
        demands.push(record);
    }
    Ok(json!({ "demands": demands }))
}

fn web(input: &WebInput, parts: &WebParts) -> Result<Value, Failure> {
    let WebParts {
        web,
        stirrups,
        torsion,
    } = parts;
    let s = web.strength(stirrups)?;
    let mut result = json!({"id": input.id, "strut_cot": web.struts.cot, "shear": {"concrete": s.concrete, "steel": s.steel,
        "crushing": s.crushing, "total": s.total}});
    if let Some(t) = torsion {
        let [area, strength] = t.longitudinal;
        let s = t.tube.strength(web.struts, stirrups, area, strength)?;
        result["torsion"] = json!({"stirrups": s.stirrups, "longitudinal": s.longitudinal,
            "crushing": s.crushing, "total": s.total});
    }
    let mut demands = Vec::with_capacity(input.demands.len());
    for Object(d) in &input.demands {
        let tube = torsion.as_ref().map(|t| (&t.tube, d.torsion));
        let used = combined(web, stirrups, d.shear, tube)?;
        demands.push(usage(&d.id, &used));
    }
    result["demands"] = json!(demands);
    Ok(result)
}
