//! Runs `compositeBeams`: deflections, forces of both parts, and slip under each load.
use super::*;
use crate::analysis_input::Analysis;
use crate::composite_beams::{Beam, Load, Options};
use crate::concrete_sections::within;
use crate::input::Object;
use engine_design::composite::CompositeBeam;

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
    let Some(Analysis::CompositeBeams {
        options: Object(Options { beams }),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent beam dispatch.").into());
    };
    let mut found = Vec::with_capacity(beams.len());
    for Object(beam) in beams {
        let place = within(format!("In beam {}", beam.id));
        let core = beam.build().map_err(&place)?;
        let mut loads = Vec::with_capacity(beam.loads.len());
        for Object(load) in &beam.loads {
            cancel.check()?;
            loads.push(solve(beam, &core, load).map_err(&place)?);
        }
        found.push(json!({"beam": beam.id, "stiffness": core.stiffness(), "loads": loads}));
    }
    step(cancel, progress, "compositeBeams", total - 1, total)?;
    document["composite_beams"] = json!(found);
    Ok(())
}

fn solve(beam: &Beam, core: &CompositeBeam, load: &Load) -> Result<Value, EngineError> {
    let alone;
    let core = if load.lower_only {
        alone = core.second_alone();
        &alone
    } else {
        core
    };
    let stations = core
        .solve(&load.build(beam.length), &beam.places())
        .map_err(within(format!("load {}", load.id)))?;
    let (mut down, mut slip) = ([0.0_f64; 2], [0.0_f64; 2]);
    let mut written = Vec::with_capacity(stations.len());
    for s in &stations {
        for (most, value) in [(&mut down, s.deflection), (&mut slip, s.slip)] {
            if value.abs() > most[1].abs() {
                *most = [s.at, value];
            }
        }
        let part = |i: usize, part: &crate::composite_beams::Part| {
            let mut record = json!({"axial": s.axial[i], "moment": s.moments[i]});
            if let Some(stress) = part.stresses(s.axial[i], s.moments[i]) {
                record["stress"] = json!(stress);
            }
            record
        };
        let mut record = json!({"at": s.at, "deflection": s.deflection, "moment": s.moment,
            "lower": part(1, &beam.lower.0)});
        if !load.lower_only {
            record["upper"] = part(0, &beam.upper.0);
            record["slip"] = json!(s.slip);
            if let Some(force) = core.connection(&stations, s.at) {
                record["connection"] = json!(force);
            }
        }
        written.push(record);
    }
    let mut record = json!({"load": load.id, "stations": written,
        "largest_deflection": {"at": down[0], "value": down[1]}});
    if !load.lower_only {
        record["largest_slip"] = json!({"at": slip[0], "value": slip[1]});
        let stretches = core.connector_forces(&stations).into_iter().map(|c| {
            let forces = c
                .forces
                .iter()
                .map(|(at, force)| json!({"at": at, "force": force}));
            let mut stretch = json!({"range": c.range, "forces": forces.collect::<Vec<_>>(),
                "largest": {"at": c.largest.0, "force": c.largest.1}});
            if let Some(utilization) = c.utilization {
                stretch["utilization"] = json!(utilization);
            }
            stretch
        });
        record["connectors"] = json!(stretches.collect::<Vec<_>>());
    }
    Ok(record)
}
