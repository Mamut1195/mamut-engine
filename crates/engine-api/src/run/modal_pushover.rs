//! Modal pushover: the responses to each mode, combined.
use super::*;
use engine_analysis::spectrum::{combine_modal, ModalCombination};
use engine_analysis::stories::StoryResult;
use engine_core::EResult;
use std::f64::consts::TAU;

/// Combines the difference from gravity, `cases[0]`, of the state of each mode. The sign of
/// each one is that of an earthquake along the direction, as a push can go the other way.
pub(super) fn envelope(
    cases: &[Value],
    curves: &[Value],
    rule: &str,
    damping: f64,
    cuts: &Cuts,
) -> Result<Value, Failure> {
    let rule = match rule {
        "srss" => ModalCombination::Srss,
        "cqc" => ModalCombination::Cqc,
        _ => {
            return Err(crate::extensions::invalid("Pushover: combination is srss or cqc.").into())
        }
    };
    let missing = || EngineError::new("ENG-E-0012", "Modal pushover: incomplete response.");
    let (gravity, modes) = cases.split_first().ok_or_else(missing)?;
    let mut signs = Vec::with_capacity(modes.len());
    let mut frequencies = Vec::with_capacity(modes.len());
    for (case, curve) in modes.iter().zip(curves) {
        let factor = case["factor"].as_f64().ok_or_else(missing)?;
        signs.push(if factor < 0.0 { -1.0 } else { 1.0 });
        let period = curve["performance"]["period"].as_f64();
        frequencies.push(TAU / period.ok_or_else(missing)?);
    }
    let dampings = vec![damping; modes.len()];
    let combined = |values: &[f64]| combine_modal(values, &frequencies, &dampings, rule);
    let part = |key: &str| -> EResult<Option<Value>> {
        if gravity.get(key).is_none() {
            return Ok(None);
        }
        let values: Vec<_> = modes.iter().map(|m| &m[key]).collect();
        walk(&gravity[key], &values, &signs, &combined).map(Some)
    };
    let mut out = json!({"direction": null, "factor": null});
    for key in ["nodes", "members", "shells", "strips"] {
        if let Some(found) = part(key)? {
            out[key] = found;
        }
    }
    for member in out["members"].as_array_mut().into_iter().flatten() {
        let stations = member["stations"].as_array().cloned().unwrap_or_default();
        for (i, field) in member["extremes"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let mut most = (0.0, 0.0);
            for s in &stations {
                let value = s["forces_local"][i].as_f64().unwrap_or(0.0);
                if value > most.0 {
                    most = (value, s["position"].as_f64().unwrap_or(0.0));
                }
            }
            field["max"] = json!({"value": most.0, "at_station": most.1});
            field["min"] = json!({"value": -most.0, "at_station": most.1});
        }
    }
    if let Some(mut forces) = part("stories")? {
        // Each vertical line has its own combined drift.
        let read = |case: &Value| drifts(case, cuts);
        let still = read(gravity)?;
        let all = modes.iter().map(read).collect::<EResult<Vec<_>>>()?;
        let mut stories = still.clone();
        for (s, story) in stories.iter_mut().enumerate() {
            for (l, line) in story.drifts.iter_mut().enumerate() {
                for axis in 0..2 {
                    let base = still[s].drifts[l].ratio[axis];
                    let each = all.iter().zip(&signs);
                    let each = each.map(|(m, sign)| sign * (m[s].drifts[l].ratio[axis] - base));
                    line.ratio[axis] = combined(&each.collect::<Vec<_>>())?;
                }
            }
        }
        let drifts = crate::stories::results(&stories);
        for (i, row) in forces.as_array_mut().into_iter().flatten().enumerate() {
            row["drift_x"] = drifts[i]["drift_x"].clone();
            row["drift_y"] = drifts[i]["drift_y"].clone();
        }
        out["stories"] = forces;
    }
    // Every pattern pushes with 1 N along the direction.
    let factors: Vec<_> = modes.iter().filter_map(|m| m["factor"].as_f64()).collect();
    let shear = |values: Vec<f64>| combined(&values);
    out["base_shear"] = json!(shear(factors.iter().map(|f| f.abs()).collect())?);
    let mut base = [0.0; 3];
    for (axis, total) in base.iter_mut().enumerate() {
        let units = curves.iter().map(|c| c["unit_force"][axis].as_f64());
        let each = units.zip(&factors).map(|(u, f)| u.unwrap_or(0.0) * f.abs());
        *total = shear(each.collect())?;
    }
    out["base_force"] = json!(base);
    Ok(out)
}

/// Drifts of every vertical line, from the displacements of a case.
pub(super) fn drifts(case: &Value, cuts: &Cuts) -> EResult<Vec<StoryResult>> {
    let mut moved = BTreeMap::new();
    for node in case["nodes"].as_array().into_iter().flatten() {
        let u = std::array::from_fn(|i| node["displacements"][i].as_f64().unwrap_or(0.0));
        moved.insert(node["id"].as_u64(), u);
    }
    let read = |n: engine_core::NodeId| moved.get(&Some(u64::from(n.0))).copied();
    cuts.stories.drifts(read)
}

/// Combines the numbers in the same place, except those that say where they are. Stations are
/// matched by position, since each state can have some of its own.
fn walk(
    gravity: &Value,
    modes: &[&Value],
    signs: &[f64],
    combined: &dyn Fn(&[f64]) -> EResult<f64>,
) -> EResult<Value> {
    match gravity {
        Value::Object(fields) => {
            let mut out = serde_json::Map::new();
            for (key, value) in fields {
                let kept = match key.as_str() {
                    "id" | "position" | "prescribed_displacements" | "field" | "extremes" => {
                        value.clone()
                    }
                    // Strains and hinges have no meaning once combined between modes.
                    "sections" | "hinges" | "drift_x" | "drift_y" | "lateral" => continue,
                    "stations" => {
                        let rows = value.as_array().into_iter().flatten().filter(|row| {
                            let has = |m: &&Value| {
                                let own = m["stations"].as_array();
                                own.is_some_and(|l| {
                                    l.iter().any(|s| s["position"] == row["position"])
                                })
                            };
                            modes.iter().all(has)
                        });
                        let rows = rows.map(|row| {
                            let own: Vec<_> = modes
                                .iter()
                                .filter_map(|m| {
                                    let list = m["stations"].as_array()?;
                                    list.iter().find(|s| s["position"] == row["position"])
                                })
                                .collect();
                            walk(row, &own, signs, combined)
                        });
                        Value::Array(rows.collect::<EResult<_>>()?)
                    }
                    _ => {
                        let own: Vec<_> = modes.iter().map(|m| &m[key]).collect();
                        walk(value, &own, signs, combined)?
                    }
                };
                out.insert(key.clone(), kept);
            }
            Ok(Value::Object(out))
        }
        Value::Array(items) => {
            let rows = items.iter().enumerate().map(|(i, item)| {
                let own: Vec<_> = modes.iter().map(|m| &m[i]).collect();
                walk(item, &own, signs, combined)
            });
            Ok(Value::Array(rows.collect::<EResult<_>>()?))
        }
        Value::Number(base) => {
            let base = base.as_f64().unwrap_or(0.0);
            let each = modes.iter().zip(signs);
            let each = each.map(|(m, sign)| sign * (m.as_f64().unwrap_or(0.0) - base));
            Ok(json!(combined(&each.collect::<Vec<_>>())?))
        }
        other => Ok(other.clone()),
    }
}
