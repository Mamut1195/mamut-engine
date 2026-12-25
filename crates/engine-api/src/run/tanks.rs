//! Runs `tanks`: the forces of each wall in its cases, what pushes on the cells, flotation, and
//! the liquid in an earthquake.
use super::concrete_members::Worst;
use super::foundations::compare;
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use crate::tanks::{Cells, Contents, Elevated, Flotation, Options, Wall};
use engine_geo::earth_pressure::Distribution;
use engine_hydro::tank::{self, LiquidPressure, Neighbor, Peak, Side, WallForces};
use serde_json::Map;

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
    let Some(Analysis::Tanks {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent tank dispatch.").into());
    };
    let mut found = Map::new();
    let mut write = |key: &str, records: Vec<Value>| {
        if !records.is_empty() {
            found.insert(key.into(), json!(records));
        }
    };
    let mut records = Vec::with_capacity(options.walls.len());
    for Object(wall) in &options.walls {
        cancel.check()?;
        records.push(forces(wall).map_err(within(format!("In wall {}", wall.id)))?);
    }
    write("tank_walls", records);
    let mut records = Vec::with_capacity(options.cells.len());
    for Object(tank) in &options.cells {
        cancel.check()?;
        records.push(cells(tank).map_err(within(format!("In cells {}", tank.id)))?);
    }
    write("tank_cells", records);
    let mut records = Vec::with_capacity(options.flotation.len());
    for Object(tank) in &options.flotation {
        records.push(flotation(tank).map_err(within(format!("In flotation {}", tank.id)))?);
    }
    write("tank_flotation", records);
    let mut records = Vec::with_capacity(options.liquids.len());
    for Object(liquid) in &options.liquids {
        cancel.check()?;
        records.push(sloshing(liquid).map_err(within(format!("In liquid {}", liquid.id)))?);
    }
    write("tank_liquids", records);
    let mut records = Vec::with_capacity(options.elevated.len());
    for Object(tank) in &options.elevated {
        cancel.check()?;
        records.push(elevated(options, tank).map_err(within(format!("In elevated {}", tank.id)))?);
    }
    write("elevated_tanks", records);
    step(cancel, progress, "tanks", total - 1, total)?;
    if let Some(object) = document.as_object_mut() {
        object.append(&mut found);
    }
    Ok(())
}

/// Points at the same distance, both ends included.
pub(super) fn spread(count: usize, from: f64, to: f64) -> impl Iterator<Item = f64> {
    let last = count - 1;
    (0..count).map(move |i| {
        if i == last {
            to
        } else {
            from + (to - from) * (i as f64 / last as f64)
        }
    })
}

/// Adds a value to the largest ones, by its size.
pub(super) fn note(worst: &mut Worst, from: &str, value: f64) {
    worst.add(value.abs(), || json!({"from": from, "value": value}));
}

fn forces(wall: &Wall) -> Result<Value, EngineError> {
    let shell = wall.shell()?;
    let solved = wall.solve(&shell)?;
    let (thinnest, marks) = wall.jumps(&solved);
    let mut worst: [Worst; 6] = Default::default();
    let mut cases = Vec::with_capacity(wall.cases.len());
    for Object(case) in &wall.cases {
        let parts = case.parts(wall)?;
        let at = |depth: f64| -> Result<WallForces, EngineError> {
            let mut all = Vec::with_capacity(parts.len());
            for &(factor, load) in &parts {
                all.push((factor, solved[load].at(depth)?));
            }
            Ok(WallForces::combine(&all))
        };
        let mut stations = Vec::with_capacity(wall.stations);
        for depth in spread(wall.stations, 0.0, wall.height) {
            let f = at(depth)?;
            let pressure: f64 = parts
                .iter()
                .filter_map(|&(factor, load)| {
                    let p = solved[load].pressure.as_ref()?;
                    Some(factor * tank::pressure_at(p, depth))
                })
                .sum();
            stations.push(json!({"depth": depth, "pressure": pressure,
                "displacement": f.displacement, "hoop": f.hoop, "moment": f.moment,
                "hoop_moment": f.hoop_moment, "shear": f.shear}));
        }
        cases.push(json!({"case": case.id, "stations": stations}));
        let peaks = shell.peaks(thinnest, &marks, at)?;
        let found = [
            peaks.displacement,
            peaks.hoop_tension,
            peaks.hoop_compression,
            peaks.outer_moment,
            peaks.inner_moment,
            peaks.shear,
        ];
        for (worst, peak) in worst.iter_mut().zip(found) {
            if let Some(Peak { value, depth }) = peak {
                worst.add(
                    value.abs(),
                    || json!({"from": case.id, "value": value, "depth": depth}),
                );
            }
        }
    }
    let mut record = json!({"wall": wall.id, "cases": cases});
    let names = [
        "displacement",
        "hoop_tension",
        "hoop_compression",
        "outer_moment",
        "inner_moment",
        "shear",
    ];
    for (name, worst) in names.into_iter().zip(worst) {
        worst.write(&mut record, name);
    }
    Ok(record)
}

fn cells(tank: &Cells) -> Result<Value, EngineError> {
    let built = tank.build();
    let outside = tank.outside()?;
    let columns = built.along_x.len();
    let name = |cell: usize| json!([cell % columns + 1, cell / columns + 1]);
    // Of each wall: force and moment away from its cell, and toward it.
    let mut worst: Vec<[Worst; 4]> = Vec::new();
    let mut panels = Vec::new();
    let mut fillings = Vec::with_capacity(tank.fillings.len());
    for Object(filling) in &tank.fillings {
        let depths = filling.depths(&built)?;
        let around = outside.as_ref().filter(|_| filling.outside == Some(true));
        let walls = built.walls(&depths, tank.unit_weight, around)?;
        if panels.is_empty() {
            worst.resize_with(walls.len(), Default::default);
            for wall in &walls {
                let side = match wall.side {
                    Side::MinX => "min_x",
                    Side::MaxX => "max_x",
                    Side::MinY => "min_y",
                    Side::MaxY => "max_y",
                };
                let mut record = json!({"cell": name(wall.cell), "side": side, "span": wall.span});
                if let Neighbor::Cell(other) = wall.neighbor {
                    record["neighbor"] = name(other);
                }
                panels.push(record);
            }
        }
        for (wall, worst) in walls.iter().zip(&mut worst) {
            // Outside, the pressure may go on below the walls.
            let at_foot = |p: &Option<Distribution>| {
                use engine_geo::earth_pressure::Thrust;
                p.as_ref().map_or(Ok([0.0; 2]), |p| {
                    p.above(built.height).map(|cut| [cut.force, cut.moment])
                })
            };
            let (inside, behind) = (at_foot(&wall.inside)?, at_foot(&wall.behind)?);
            for k in 0..2 {
                let net = inside[k] - behind[k];
                if net != 0.0 {
                    let toward = if net > 0.0 { k } else { k + 2 };
                    note(&mut worst[toward], &filling.id, net.abs());
                }
            }
        }
        let load = built.liquid_load(&depths, tank.unit_weight)?;
        let mut record = json!({"filling": filling.id, "weight": load.n,
            "floors": built.floors(&depths, tank.unit_weight)?});
        if load.n > 0.0 {
            record["center"] = json!([load.my / load.n, -load.mx / load.n]);
        }
        fillings.push(record);
    }
    let names = [
        "outward_force",
        "outward_moment",
        "inward_force",
        "inward_moment",
    ];
    for (panel, worst) in panels.iter_mut().zip(worst) {
        for (name, worst) in names.into_iter().zip(worst) {
            worst.write(panel, name);
        }
    }
    Ok(json!({"tank": tank.id, "panels": panels, "fillings": fillings}))
}

fn flotation(tank: &Flotation) -> Result<Value, EngineError> {
    let (mut check, mut lift) = (Worst::default(), Worst::default());
    for (Object(state), found) in tank.states.iter().zip(tank.compare()?) {
        compare(
            &mut check,
            &state.id,
            found.check.demand,
            found.check.resistance,
        );
        let value = found.lifting_head;
        lift.add(-value, || json!({"from": state.id, "value": value}));
    }
    let mut record = json!({"tank": tank.id});
    check.write(&mut record, "uplift");
    lift.write(&mut record, "lifting_head");
    Ok(record)
}

fn pressure(key: &str, place: f64, p: &LiquidPressure) -> Value {
    json!({key: place, "impulsive": p.impulsive, "convective": p.convective,
        "vertical": p.vertical, "total": p.total})
}

fn sloshing(contents: &Contents) -> Result<Value, EngineError> {
    let (basin, liquid) = contents.build()?;
    let rigid = liquid.impulsive();
    let waves: Vec<_> = liquid
        .convective()
        .iter()
        .map(|c| {
            json!({"mass": c.mass, "height_walls": c.height_walls,
                "height_with_floor": c.height_with_floor, "stiffness": c.stiffness,
                "period": c.period})
        })
        .collect();
    let mut record = json!({"liquid": contents.id, "mass": basin.mass(),
        "impulsive": {"mass": rigid.mass, "height_walls": rigid.height_walls,
            "height_with_floor": rigid.height_with_floor},
        "convective": waves});
    if contents.motions.is_empty() {
        return Ok(record);
    }
    let rule = contents.rule()?;
    let mut worst: [Worst; 4] = Default::default();
    let mut motions = Vec::with_capacity(contents.motions.len());
    for Object(given) in &contents.motions {
        let convective = given.convective(&liquid)?;
        let motion = tank::Motion {
            impulsive: given.impulsive,
            convective: &convective,
            vertical: given.vertical,
        };
        let forces = liquid.forces(&motion, rule)?;
        let (mut wall, mut floor) = (Vec::new(), Vec::new());
        for depth in spread(contents.stations, 0.0, basin.depth) {
            wall.push(pressure(
                "depth",
                depth,
                &liquid.wall(&motion, depth, rule)?,
            ));
        }
        for x in spread(contents.stations, 0.0, contents.reach()) {
            floor.push(pressure("x", x, &liquid.floor(&motion, x, rule)?));
        }
        let [shear, walls, with_floor, wave] = &mut worst;
        note(shear, &given.id, forces.shear);
        note(walls, &given.id, forces.moment_walls);
        note(with_floor, &given.id, forces.moment_with_floor);
        wave.add(forces.wave, || {
            let mut at = json!({"from": given.id, "value": forces.wave});
            if let Some(freeboard) = contents.freeboard {
                at["utilization"] = json!(forces.wave / freeboard);
            }
            at
        });
        motions.push(json!({"motion": given.id, "shear": forces.shear,
            "moment_walls": forces.moment_walls,
            "moment_with_floor": forces.moment_with_floor, "wave": forces.wave,
            "wall": wall, "floor": floor}));
    }
    record["motions"] = json!(motions);
    let names = ["shear", "moment_walls", "moment_with_floor", "wave"];
    for (name, worst) in names.into_iter().zip(worst) {
        worst.write(&mut record, name);
    }
    Ok(record)
}

fn elevated(options: &Options, tank: &Elevated) -> Result<Value, EngineError> {
    let (masses, heights) = tank.build(options)?;
    let modes = masses.modes()?;
    let rule = tank.combine.rule();
    let (mut most_shear, mut most_moment) = (Worst::default(), Worst::default());
    let mut motions = Vec::with_capacity(tank.motions.len());
    for Object(shake) in &tank.motions {
        let accelerations = shake.accelerations(&modes)?;
        let mut parts = [[0.0; 2]; 2];
        for ((part, mode), a) in parts.iter_mut().zip(&modes).zip(accelerations) {
            *part = masses.base(mode, a, heights)?;
        }
        let [shear, moment] = [0, 1].map(|k| rule.join(parts.map(|p| p[k])));
        note(&mut most_shear, &shake.id, shear);
        note(&mut most_moment, &shake.id, moment);
        motions.push(json!({"motion": shake.id, "shear": shear, "moment": moment}));
    }
    let modes = modes
        .map(|m| json!({"period": m.period, "shape": m.shape, "effective_mass": m.effective_mass}));
    let mut record = json!({"tank": tank.id, "modes": modes, "motions": motions});
    most_shear.write(&mut record, "shear");
    most_moment.write(&mut record, "moment");
    Ok(record)
}
