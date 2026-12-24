//! Shear around the columns of a slab, with the force that each node gives it.
use super::*;
use crate::concrete_punching::strip;
use engine_design::punching::Loads;

/// One record for each perimeter of each column.
pub(super) fn execute(
    e: &input::Execution,
    slab: &Slab,
    document: &Value,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::new();
    for Object(column) in &slab.columns {
        let Some(Object(punching)) = &column.punching else {
            continue;
        };
        let id = strip(slab, column);
        let mut loads = Vec::new();
        for name in &slab.strength {
            let mut ends = Vec::with_capacity(2);
            for (case, _) in results(document, name)? {
                let given = Bar::Strip(&id).result(case).ok_or_else(|| {
                    let text = format!("The results have no force of column {}.", column.id);
                    EngineError::new("ENG-E-0012", text)
                })?;
                let given = &given["stations"][0]["forces_local"];
                // Its axes are those of the slab: the shear goes along the third one.
                ends.push([2, 3, 4].map(|i| number(&given[i])));
            }
            loads.extend(states(&ends).into_iter().map(|load| (name, load)));
        }
        for checked in punching.perimeters(e, slab, column)? {
            let mut worst = Worst::default();
            for (name, load) in &loads {
                let stresses =
                    checked
                        .perimeter
                        .stresses(*load, checked.depth, punching.moment_shares)?;
                let most = [stresses.largest, stresses.least]
                    .into_iter()
                    .max_by(|a, b| a.stress.abs().total_cmp(&b.stress.abs()));
                let Some(most) = most else { continue };
                let stress = most.stress.abs();
                worst.add(stress / checked.resisted, || {
                    json!({"column": column.id, "distance": checked.distance,
                        "length": checked.perimeter.length(), "from": name,
                        "shear": load.shear, "moments": [load.moment_x, load.moment_y],
                        "stress": stress, "point": most.point, "resisted": checked.resisted,
                        "utilization": stress / checked.resisted})
                });
            }
            found.extend(worst.0.map(|(_, record)| record));
        }
    }
    Ok(found)
}

/// Shear and moments that act together. The extremes of a spectrum do not: every combination
/// of them counts, and the stress is largest in one of those.
fn states(ends: &[[f64; 3]]) -> Vec<Loads> {
    let count = if ends.len() == 1 { 1 } else { 8 };
    (0..count)
        .map(|v: usize| {
            let [shear, moment_x, moment_y] = [0, 1, 2].map(|k| ends[v >> k & 1][k]);
            Loads {
                shear,
                moment_x,
                moment_y,
            }
        })
        .collect()
}
