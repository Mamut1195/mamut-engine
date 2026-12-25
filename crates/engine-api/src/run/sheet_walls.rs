//! Runs `sheetWalls`: limit equilibrium by every method in every state, the wall by stages, and
//! the checks of the bottom.
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use crate::sheet_walls::{Limit, Staged, State, Support, Wall};
use engine_geo::sheet_wall::{
    cantilever, cantilever_blum, fixed_earth, free_earth, LimitWall, StageResult, WallPoint,
    WallSection,
};

/// Bearing factor of the mechanism of Terzaghi for the bottom of an excavation.
const TERZAGHI: f64 = 5.7;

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
    let Some(Analysis::SheetWalls {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent sheet wall dispatch.").into());
    };
    let mut walls = Vec::with_capacity(options.walls.len());
    for Object(wall) in &options.walls {
        let place = within(format!("In wall {}", wall.id));
        let mut record = json!({"wall": wall.id});
        let mut failed = Vec::new();
        if !wall.methods.is_empty() {
            let found = equilibrium(wall, &place, cancel)?;
            for f in found.iter().filter(|f| f.get("reason").is_some()) {
                let name = |key: &str| f[key].as_str().unwrap_or_default().to_owned();
                failed.push(format!("{} in state {}", name("method"), name("state")));
            }
            record["governing"] = json!(governing(wall, &found));
            record["equilibrium"] = json!(found);
        }
        if let Some(Object(staged)) = &wall.staged {
            cancel.check()?;
            let (model, stages) = wall.staged(staged).map_err(&place)?;
            match model.run(&stages) {
                Ok(results) => {
                    record["stages"] = json!(staged_records(staged, &results));
                    record["peaks"] = peaks(staged, &results);
                }
                Err(error) => {
                    record["reason"] = json!(error.message);
                    failed.push("staged".into());
                }
            }
        }
        if !failed.is_empty() {
            push_warning(
                document,
                "API-W-GROUND-SOLUTION",
                format!(
                    "Wall {}: no equilibrium for {}; see their reason.",
                    wall.id,
                    failed.join(", ")
                ),
            );
        }
        walls.push(record);
    }
    let mut bottoms = Vec::with_capacity(options.bottoms.len());
    for Object(bottom) in &options.bottoms {
        let place = within(format!("In bottom {}", bottom.id));
        let clay = bottom.build();
        let factor = bottom.bearing_factor().map_err(&place)?;
        let mut record = json!({"bottom": bottom.id, "bearing_factor": factor,
            "bjerrum_eide": clay.bjerrum_eide(factor).map_err(&place)?});
        let block = clay.terzaghi(bottom.side_strength, bottom.firm_depth, TERZAGHI);
        if let Some(block) = block.map_err(&place)? {
            record["terzaghi"] = json!(block);
        }
        bottoms.push(record);
    }
    let mut piping = Vec::with_capacity(options.piping.len());
    for Object(water) in &options.piping {
        let place = within(format!("In piping {}", water.id));
        let soil = water.build();
        piping.push(json!({"piping": water.id,
            "exit_factor": soil.exit_factor().map_err(&place)?,
            "prism_factor": soil.prism_factor().map_err(&place)?}));
    }
    let mut anchors = Vec::with_capacity(options.anchors.len());
    for Object(anchor) in &options.anchors {
        let length = anchor.free_length();
        let length = length.map_err(within(format!("In anchor {}", anchor.id)))?;
        anchors.push(json!({"anchor": anchor.id, "free_length": length}));
    }
    step(cancel, progress, "sheetWalls", total - 1, total)?;
    for (key, found) in [
        ("sheet_walls", walls),
        ("excavation_bottoms", bottoms),
        ("excavation_piping", piping),
        ("anchor_lengths", anchors),
    ] {
        if !found.is_empty() {
            document[key] = json!(found);
        }
    }
    Ok(())
}

fn equilibrium(
    wall: &Wall,
    place: &dyn Fn(EngineError) -> EngineError,
    cancel: &CancelToken,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::with_capacity(wall.states.len() * wall.methods.len());
    for Object(state) in &wall.states {
        let limit = wall.limit(state).map_err(place)?;
        for method in &wall.methods {
            cancel.check()?;
            found.push(match balance(&limit, method) {
                Ok(solved) => solution(wall, state, method, &limit, &solved).map_err(place)?,
                Err(error) => {
                    json!({"state": state.id, "method": method, "reason": error.message})
                }
            });
        }
    }
    Ok(found)
}

fn balance(limit: &Limit, method: &str) -> Result<LimitWall, EngineError> {
    let (layers, conditions) = (&limit.layers, &limit.conditions);
    let support = || {
        let absent = || EngineError::new("ENG-E-0012", "Validation missed the support of a wall.");
        limit.support.ok_or_else(absent)
    };
    match method {
        "cantilever" => cantilever(layers, conditions),
        "cantilever_blum" => cantilever_blum(layers, conditions),
        "free_earth" => free_earth(layers, conditions, support()?),
        _ => fixed_earth(layers, conditions, support()?),
    }
}

fn section(s: WallSection) -> Value {
    json!({"depth": s.depth, "shear": s.shear, "moment": s.moment})
}

fn solution(
    wall: &Wall,
    state: &State,
    method: &str,
    limit: &Limit,
    solved: &LimitWall,
) -> Result<Value, EngineError> {
    let parts = wall.stations();
    let mut stations = Vec::with_capacity(parts + 1);
    for i in 0..=parts {
        let depth = if i == parts {
            solved.toe
        } else {
            solved.toe * i as f64 / parts as f64
        };
        stations.push(section(solved.section(depth)?));
    }
    let pressure = |s: &engine_geo::earth_pressure::Segment| json!({"top": s.top, "bottom": s.bottom, "at_top": s.at_top, "at_bottom": s.at_bottom});
    let pressures: Vec<_> = solved.pressure.segments().iter().map(pressure).collect();
    let mut record = json!({"state": state.id, "method": method, "toe": solved.toe,
        "embedment": solved.toe - limit.conditions.excavation,
        "largest_moment": section(solved.largest_moment()?),
        "largest_shear": section(solved.largest_shear()?),
        "stations": stations, "pressure": pressures});
    if let Some(support) = solved.support {
        record["support_force"] = json!(support.force);
    }
    if matches!(method, "cantilever_blum" | "fixed_earth") {
        record["toe_force"] = json!(solved.toe_force);
    }
    Ok(record)
}

/// Record with the largest size of a value, the first one if several have it.
fn largest<'a>(
    records: impl Iterator<Item = &'a Value>,
    value: impl Fn(&Value) -> Option<f64>,
) -> Option<(f64, &'a Value)> {
    let mut most: Option<(f64, &Value)> = None;
    for record in records {
        if let Some(own) = value(record) {
            if most.is_none_or(|(m, _)| own.abs() > m.abs()) {
                most = Some((own, record));
            }
        }
    }
    most
}

/// Largest values of each method that balances some state.
fn governing(wall: &Wall, found: &[Value]) -> Vec<Value> {
    let of = |method: &String| {
        let mine = || found.iter().filter(|f| f["method"] == **method);
        let (embedment, deepest) = largest(mine(), |f| f["embedment"].as_f64())?;
        let (moment, bent) = largest(mine(), |f| f["largest_moment"]["moment"].as_f64())?;
        let (shear, cut) = largest(mine(), |f| f["largest_shear"]["shear"].as_f64())?;
        let mut record = json!({"method": method,
            "embedment": embedment, "embedment_state": deepest["state"],
            "moment": moment, "moment_state": bent["state"],
            "shear": shear, "shear_state": cut["state"]});
        if let Some((force, held)) = largest(mine(), |f| f["support_force"].as_f64()) {
            record["support_force"] = json!(force);
            record["support_state"] = held["state"].clone();
        }
        Some(record)
    };
    wall.methods.iter().filter_map(of).collect()
}

fn staged_records(staged: &Staged, results: &[StageResult]) -> Vec<Value> {
    let mut placed: Vec<&str> = Vec::new();
    let mut removed: Vec<&String> = Vec::new();
    let mut records = Vec::with_capacity(results.len());
    for (Object(stage), result) in staged.stages.iter().zip(results) {
        placed.extend(stage.place.iter().map(|s| s.0.id.as_str()));
        removed.extend(&stage.remove);
        let there = placed.iter().zip(&result.supports);
        let there = there.filter(|(id, _)| !removed.iter().any(|r| r == *id));
        let supports: Vec<_> = there
            .map(|(id, force)| json!({"support": id, "force": force}))
            .collect();
        let point = |p: &WallPoint| {
            json!({"depth": p.depth, "deflection": p.deflection, "shear": p.shear,
                "moment": p.moment})
        };
        let mut record = json!({"stage": stage.id, "passive_used": result.passive_used,
            "supports": supports, "points": result.wall.iter().map(point).collect::<Vec<_>>()});
        if staged.soil_pressures {
            let soil = result.soil.iter();
            let soil =
                soil.map(|p| json!({"depth": p.depth, "behind": p.behind, "front": p.front}));
            record["soil"] = json!(soil.collect::<Vec<_>>());
        }
        records.push(record);
    }
    records
}

type Quantity = fn(&WallPoint) -> f64;

/// Largest values among the stages.
fn peaks(staged: &Staged, results: &[StageResult]) -> Value {
    let stages = || staged.stages.iter().map(|s| s.0.id.as_str()).zip(results);
    let mut record = json!({});
    let values: [(&str, Quantity); 3] = [
        ("deflection", |p| p.deflection),
        ("moment", |p| p.moment),
        ("shear", |p| {
            if p.shear_above.abs() > p.shear.abs() {
                p.shear_above
            } else {
                p.shear
            }
        }),
    ];
    for (name, value) in values {
        let (mut most, mut stage, mut depth) = (0.0_f64, "", 0.0);
        for (id, result) in stages() {
            for point in &result.wall {
                if stage.is_empty() || value(point).abs() > most.abs() {
                    (most, stage, depth) = (value(point), id, point.depth);
                }
            }
        }
        record[name] = json!(most);
        record[format!("{name}_stage")] = json!(stage);
        record[format!("{name}_depth")] = json!(depth);
    }
    let (mut used, mut stage) = (0.0, "");
    for (id, result) in stages() {
        if stage.is_empty() || result.passive_used > used {
            (used, stage) = (result.passive_used, id);
        }
    }
    record["passive_used"] = json!(used);
    record["passive_stage"] = json!(stage);
    let supports = staged.stages.iter().flat_map(|s| &s.0.place).enumerate();
    let support = |(i, Object(support)): (usize, &Object<Support>)| {
        let (mut most, mut stage) = (0.0, "");
        for (id, result) in stages() {
            if let Some(force) = result.supports.get(i) {
                if stage.is_empty() || *force > most {
                    (most, stage) = (*force, id);
                }
            }
        }
        let mut record = json!({"support": support.id, "stage": stage, "force": most});
        if let Some(strength) = support.strength {
            record["utilization"] = json!(most / strength);
        }
        record
    };
    record["supports"] = json!(supports.map(support).collect::<Vec<_>>());
    record
}
