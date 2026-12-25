//! Runs `silos`: the pressures of each state along the bin and the hopper, and the largest ones.
use super::concrete_members::Worst;
use super::tanks::spread;
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use crate::silos::{Options, Silo};
use engine_hydro::silo::{HopperPressure, SolidPressure};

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
    let Some(Analysis::Silos {
        options: Object(Options { silos }),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent silo dispatch.").into());
    };
    let mut found = Vec::with_capacity(silos.len());
    for Object(silo) in silos {
        cancel.check()?;
        found.push(pressures(silo).map_err(within(format!("In silo {}", silo.id)))?);
    }
    step(cancel, progress, "silos", total - 1, total)?;
    document["silos"] = json!(found);
    Ok(())
}

fn in_bin(p: &SolidPressure) -> [(&'static str, f64); 4] {
    [
        ("horizontal", p.horizontal),
        ("friction", p.friction),
        ("vertical", p.vertical),
        ("wall_force", p.wall_force),
    ]
}

fn in_hopper(p: &HopperPressure) -> [(&'static str, f64); 4] {
    [
        ("normal", p.normal),
        ("friction", p.friction),
        ("vertical", p.vertical),
        ("wall_force", p.wall_force),
    ]
}

/// A place and the values there, noted among the largest ones.
fn station<const N: usize>(
    worst: &mut [Worst; N],
    from: &str,
    key: &str,
    place: f64,
    values: [(&'static str, f64); N],
) -> Value {
    let mut record = json!({key: place});
    for (worst, (name, value)) in worst.iter_mut().zip(values) {
        record[name] = json!(value);
        worst.add(value, || json!({"from": from, "value": value, key: place}));
    }
    record
}

fn pressures(silo: &Silo) -> Result<Value, EngineError> {
    // Janssen has its largest values at one of the ends, which are stations.
    let mut worst: [Worst; 4] = Default::default();
    let mut below: [Worst; 4] = Default::default();
    let mut states = Vec::with_capacity(silo.states.len());
    for Object(state) in &silo.states {
        let from = &state.id;
        let bin = state.bin(silo)?;
        let mut stations = Vec::with_capacity(silo.stations);
        for depth in spread(silo.stations, 0.0, silo.height) {
            let p = state.at(&bin, depth)?;
            stations.push(station(&mut worst, from, "depth", depth, in_bin(&p)));
        }
        let mut record = json!({"state": from, "bin": stations});
        if let (Some((hopper, outlet)), Some(Object(shape))) = (state.hopper(silo)?, &silo.hopper) {
            let mut stations = Vec::with_capacity(shape.stations);
            for height in spread(shape.stations, outlet, hopper.height) {
                let p = hopper.at(height)?;
                stations.push(station(&mut below, from, "height", height, in_hopper(&p)));
            }
            let height = hopper.worst_height(outlet)?;
            let p = hopper.at(height)?;
            station(&mut below, from, "height", height, in_hopper(&p));
            record["hopper"] = json!({"wall_ratio": hopper.wall_ratio,
                "wall_friction": hopper.wall_friction, "stations": stations});
        }
        states.push(record);
    }
    let mut record = json!({"silo": silo.id, "states": states});
    for (worst, name) in worst
        .into_iter()
        .zip(["horizontal", "friction", "vertical", "wall_force"])
    {
        worst.write(&mut record, name);
    }
    if let Some(Object(shape)) = &silo.hopper {
        let [outlet, top] = shape.heights(silo)?;
        let mut hopper = json!({"outlet": outlet, "top": top, "per_length": shape.is_wedge()});
        for (worst, name) in below
            .into_iter()
            .zip(["normal", "friction", "vertical", "wall_force"])
        {
            worst.write(&mut hopper, name);
        }
        record["hopper"] = hopper;
    }
    Ok(record)
}
