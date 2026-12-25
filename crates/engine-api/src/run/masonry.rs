//! Runs `masonry` and writes its results. [`building`] has those of whole buildings.
mod building;

use super::concrete_members::Worst;
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use crate::masonry::across::{Arch, Facade, Panel, PressureDemand, SlenderWall};
use crate::masonry::plane::{Infill, PerforatedWall, Pier};
use crate::masonry::{Options, Sections};
use engine_design::masonry::infill::{EndForces, StrutMode};
use engine_design::masonry::mechanism::CurvePoint;
use engine_design::masonry::pier::{Mode, Strengths};
use engine_design::masonry::yield_line::Side;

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
    let Some(Analysis::Masonry {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent masonry dispatch.").into());
    };
    let sections = options.sections()?;
    let mut found = json!({});
    let mut write = |key: &str, records: Vec<Value>| {
        if !records.is_empty() {
            found[key] = json!(records);
        }
    };
    write(
        "piers",
        each(&options.piers, cancel, |p| {
            pier(p, options, &sections).map_err(within(format!("In pier {}", p.id)))
        })?,
    );
    write(
        "perforated_walls",
        each(&options.perforated_walls, cancel, |w| {
            perforated(w, options).map_err(within(format!("In perforated wall {}", w.id)))
        })?,
    );
    let mut buildings = Vec::with_capacity(options.buildings.len());
    for Object(building) in &options.buildings {
        buildings.push(building::execute(building, options, &sections, cancel)?);
    }
    write("buildings", buildings);
    write(
        "infills",
        each(&options.infills, cancel, |i| {
            infill(i, options).map_err(within(format!("In infill {}", i.id)))
        })?,
    );
    write(
        "arches",
        each(&options.arches, cancel, |a| {
            arch(a, options).map_err(within(format!("In arch {}", a.id)))
        })?,
    );
    write(
        "panels",
        each(&options.panels, cancel, |p| {
            panel(p).map_err(within(format!("In panel {}", p.id)))
        })?,
    );
    write(
        "slender_walls",
        each(&options.slender_walls, cancel, |w| {
            slender(w, options).map_err(within(format!("In slender wall {}", w.id)))
        })?,
    );
    write(
        "facades",
        each(&options.facades, cancel, |f| {
            facade(f).map_err(within(format!("In facade {}", f.id)))
        })?,
    );
    step(cancel, progress, "masonry", total - 1, total)?;
    document["masonry"] = found;
    Ok(())
}

fn each<T>(
    items: &[Object<T>],
    cancel: &CancelToken,
    record: impl Fn(&T) -> Result<Value, EngineError>,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::with_capacity(items.len());
    for Object(item) in items {
        cancel.check()?;
        found.push(record(item)?);
    }
    Ok(found)
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Sliding => "sliding",
        Mode::Diagonal => "diagonal",
        Mode::ToeCrushing => "toe_crushing",
        Mode::Rocking => "rocking",
        Mode::Flexure => "flexure",
    }
}

/// Writes a share of the strength; without it, nothing resists.
pub(super) fn write_share(record: &mut Value, share: f64) {
    if share.is_finite() {
        record["utilization"] = json!(share);
    }
}

/// Demand over strength; infinite when there is a demand and nothing resists it.
pub(super) fn share(demand: f64, strength: f64) -> f64 {
    if demand <= 0.0 {
        0.0
    } else if strength > 0.0 {
        demand / strength
    } else {
        f64::INFINITY
    }
}

/// The modes of a wall, its strength, and the cracking of one with ties or bars.
fn strengths(found: &Strengths, reinforced: bool) -> Value {
    let mut modes = json!({});
    for (mode, strength) in &found.modes {
        modes[mode_name(*mode)] = json!(strength);
    }
    let (mode, strength) = found.governing();
    let mut record = json!({"modes": modes, "mode": mode_name(mode), "strength": strength});
    if reinforced {
        record["cracking"] = json!(found.cracking);
    }
    record
}

fn pier(input: &Pier, options: &Options, sections: &Sections) -> Result<Value, EngineError> {
    let found = input.solve(options, sections)?;
    let mut worst = Worst::default();
    let mut demands = Vec::with_capacity(found.len());
    for (Object(demand), found) in input.demands.iter().zip(&found) {
        let mut record = strengths(found, input.reinforced());
        record["id"] = json!(demand.id);
        if let Some(shear) = demand.shear {
            let (mode, strength) = found.governing();
            let used = share(shear, strength);
            write_share(&mut record, used);
            worst.add(used, || {
                let mut worst = json!({"from": demand.id, "mode": mode_name(mode)});
                write_share(&mut worst, used);
                worst
            });
        }
        demands.push(record);
    }
    let mut record = json!({"pier": input.id, "demands": demands});
    worst.write(&mut record, "worst");
    Ok(record)
}

fn perforated(input: &PerforatedWall, options: &Options) -> Result<Value, EngineError> {
    let found = input.solve(options)?;
    let piers =
        found.joined.piers.iter().map(
            |pier| json!({"center": pier.center, "length": pier.length, "between": pier.between}),
        );
    let piers: Vec<_> = piers.collect();
    let demands = input.demands.iter().zip(&found.demands);
    let demands = demands.map(|(Object(demand), piers)| {
        let forces = piers.iter().map(|pier| {
            json!({"shear": pier.shear, "compression": pier.compression,
                "moments": pier.moments})
        });
        json!({"id": demand.id, "piers": forces.collect::<Vec<_>>()})
    });
    Ok(
        json!({"wall": input.id, "stiffness": found.joined.stiffness,
        "solid_stiffness": found.solid, "piers": piers,
        "demands": demands.collect::<Vec<_>>()}),
    )
}

pub(super) fn infill(input: &Infill, options: &Options) -> Result<Value, EngineError> {
    let found = input.solve(options)?;
    let name = |mode| match mode {
        StrutMode::Compression => "compression",
        StrutMode::Corner => "corner",
        StrutMode::Sliding => "sliding",
        StrutMode::Diagonal => "diagonal",
    };
    let modes = &found.modes;
    let (mode, strength) = modes.governing();
    let mut record = json!({"infill": input.id, "diagonal": found.diagonal,
        "width": found.width, "contact": found.contact, "lateral_stiffness": found.stiffness,
        "modes": {"compression": modes.compression, "corner": modes.corner,
            "diagonal": modes.diagonal},
        "mode": name(mode), "strength": strength});
    if let Some(sliding) = modes.sliding {
        record["modes"]["sliding"] = json!(sliding);
    }
    if let Some(push) = &found.frame {
        let ends = |forces: &EndForces| json!({"shears": forces.shears, "moments": forces.moments});
        record["frame"] = json!({"force": push.force,
            "seats": [push.seats.column, push.seats.beam],
            "column": ends(&push.column), "beam": ends(&push.beam)});
    }
    let mut worst = Worst::default();
    for Object(demand) in &input.demands {
        add(&mut worst, &demand.id, demand.force, strength);
    }
    worst.write(&mut record, "worst");
    Ok(record)
}

fn add(worst: &mut Worst, from: &str, demand: f64, strength: f64) {
    let used = share(demand, strength);
    worst.add(used, || {
        let mut record = json!({ "from": from });
        write_share(&mut record, used);
        record
    });
}

fn worst_pressure(demands: &[Object<PressureDemand>], strength: f64) -> Worst {
    let mut worst = Worst::default();
    for Object(demand) in demands {
        add(&mut worst, &demand.id, demand.pressure, strength);
    }
    worst
}

fn arch(input: &Arch, options: &Options) -> Result<Value, EngineError> {
    let found = input.solve(options)?;
    let pressure = input.factor * found.pressure;
    let mut record = json!({"arch": input.id, "pressure": pressure, "thrust": found.thrust,
        "contact": found.contact, "deflection": found.deflection, "snaps": found.snaps});
    worst_pressure(&input.demands, pressure).write(&mut record, "worst");
    Ok(record)
}

fn panel(input: &Panel) -> Result<Value, EngineError> {
    let found = input.solve()?;
    let pressure = input.factor * found.pressure;
    let pieces = found.pieces.iter().map(|piece| {
        let side = match piece.side {
            Side::Left => "left",
            Side::Right => "right",
            Side::Bottom => "bottom",
            Side::Top => "top",
        };
        json!({"side": side, "corners": piece.corners})
    });
    let mut record = json!({"panel": input.id, "pressure": pressure,
        "pieces": pieces.collect::<Vec<_>>()});
    worst_pressure(&input.demands, pressure).write(&mut record, "worst");
    Ok(record)
}

fn slender(input: &SlenderWall, options: &Options) -> Result<Value, EngineError> {
    let compression = input.factor * input.compression(options)?;
    let mut worst = Worst::default();
    let mut demands = Vec::with_capacity(input.demands.len());
    for Object(demand) in &input.demands {
        let found = input.solve(options, demand)?;
        let mut record = json!({"id": demand.id});
        if let Some(state) = &found.state {
            record["state"] = json!({"eccentricity": state.eccentricity, "at": state.at,
                "stress": state.stress});
        }
        let mut used = share(demand.compression, compression);
        let mut mode = "compression";
        if let Some(pressure) = found.pressure {
            let pressure = input.factor * pressure;
            record["pressure"] = json!(pressure);
            let across = share(demand.pressure.abs(), pressure);
            if across > used {
                (used, mode) = (across, "pressure");
            }
        }
        record["mode"] = json!(mode);
        write_share(&mut record, used);
        worst.add(used, || {
            let mut worst = json!({"from": demand.id, "mode": mode});
            write_share(&mut worst, used);
            worst
        });
        demands.push(record);
    }
    let mut record = json!({"wall": input.id, "compression": compression, "demands": demands});
    worst.write(&mut record, "worst");
    Ok(record)
}

fn facade(input: &Facade) -> Result<Value, EngineError> {
    let found = input.solve()?;
    let mut worst = Worst::default();
    let mut mechanisms = Vec::with_capacity(found.len());
    for (Object(asked), found) in input.mechanisms.iter().zip(&found) {
        let start = &found.start;
        let mut record = json!({"id": asked.id, "height": found.height,
            "multiplier": start.multiplier, "mass_share": start.mass_share});
        if !found.curve.is_empty() {
            let point = |p: &CurvePoint| {
                json!({"turn": p.turn, "displacement": p.displacement,
                    "multiplier": p.multiplier})
            };
            record["curve"] = json!(found.curve.iter().map(point).collect::<Vec<_>>());
        }
        if let Some(demand) = asked.demand {
            // A wall that falls alone does not resist even a demand of zero.
            let used = if start.multiplier > 0.0 {
                demand / start.multiplier
            } else {
                f64::INFINITY
            };
            write_share(&mut record, used);
            worst.add(used, || {
                let mut worst = json!({"from": asked.id});
                write_share(&mut worst, used);
                worst
            });
        }
        mechanisms.push(record);
    }
    let mut record = json!({"facade": input.id, "mechanisms": mechanisms});
    worst.write(&mut record, "worst");
    Ok(record)
}
