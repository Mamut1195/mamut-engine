//! Shear around the columns of a slab, with the force that each node gives it: in the results
//! that the design names, and with [`Watch`] all along a nonlinear analysis.
use super::*;
use crate::concrete_punching::{strip, Checked};
use engine_design::punching::Loads;

/// Key of a document with what [`Watch`] saw, until the design takes it.
const WATCHED: &str = "concrete_punching_watched";

/// What a node gives to its slab in a case. The axes of the strip are those of the slab: the
/// shear goes along the third one.
fn given(case: &Value, id: &str) -> Result<[f64; 3], Failure> {
    let given = Bar::Strip(id).result(case).ok_or_else(|| {
        let text = format!("The results have no force of {id}.");
        EngineError::new("ENG-E-0012", text)
    })?;
    let given = &given["stations"][0]["forces_local"];
    Ok([2, 3, 4].map(|i| number(&given[i])))
}

/// Largest stress of a perimeter over what it resists, and the record of both.
fn compare(checked: &Checked, load: &Loads) -> Result<Option<(f64, Value)>, Failure> {
    let perimeter = &checked.perimeter;
    let stresses = perimeter.stresses(*load, checked.depth, checked.moment_shares)?;
    let most = [stresses.largest, stresses.least]
        .into_iter()
        .max_by(|a, b| a.stress.abs().total_cmp(&b.stress.abs()));
    Ok(most.map(|most| {
        let stress = most.stress.abs();
        let utilization = stress / checked.resisted;
        let record = json!({"shear": load.shear, "moments": [load.moment_x, load.moment_y],
            "stress": stress, "point": most.point, "utilization": utilization});
        (utilization, record)
    }))
}

/// One perimeter along the analysis.
struct Seen {
    slab: String,
    column: String,
    strip: String,
    checked: Checked,
    worst: Worst,
    /// First point beyond the resistance, and its place among those of the analysis.
    first: Option<(usize, Value)>,
}

/// Punching at every point of a nonlinear analysis, with the forces that act together there.
pub(in crate::run) struct Watch {
    seen: Vec<Seen>,
    count: usize,
    /// Displacement, time, or load factor of the last point.
    previous: Option<f64>,
}

impl Watch {
    /// `None` if the design does not ask for punching.
    pub fn new(e: &input::Execution) -> Result<Option<Self>, Failure> {
        let mut seen = Vec::new();
        for Object(slab) in e.concrete_design.iter().flat_map(|o| &o.slabs) {
            for Object(column) in &slab.columns {
                let Some(Object(punching)) = &column.punching else {
                    continue;
                };
                for checked in punching.perimeters(e, slab, column)? {
                    seen.push(Seen {
                        slab: slab.id.clone(),
                        column: column.id.clone(),
                        strip: strip(slab, column),
                        checked,
                        worst: Worst::default(),
                        first: None,
                    });
                }
            }
        }
        Ok((!seen.is_empty()).then_some(Self {
            seen,
            count: 0,
            previous: None,
        }))
    }

    /// Reads one point, where `key` is `value`. `at` has what else tells it.
    pub fn look(&mut self, case: &Value, key: &str, value: f64, at: Value) -> Result<(), Failure> {
        for seen in &mut self.seen {
            let [shear, moment_x, moment_y] = given(case, &seen.strip)?;
            let load = Loads {
                shear,
                moment_x,
                moment_y,
            };
            let Some((utilization, mut record)) = compare(&seen.checked, &load)? else {
                continue;
            };
            record[key] = json!(value);
            for (key, value) in at.as_object().into_iter().flatten() {
                record[key] = value.clone();
            }
            if utilization > 1.0 && seen.first.is_none() {
                let mut first = record.clone();
                if let Some(previous) = self.previous {
                    first["previous"] = json!(previous);
                }
                seen.first = Some((self.count, first));
            }
            seen.worst.add(utilization, || record);
        }
        self.count += 1;
        self.previous = Some(value);
        Ok(())
    }

    /// Joins that of another analysis of the same slabs, which goes after.
    pub fn with(mut self, other: Self) -> Self {
        for (own, other) in self.seen.iter_mut().zip(other.seen) {
            if let Some((value, record)) = other.worst.0 {
                own.worst.add(value, || record);
            }
            let after = other.first.map(|(i, first)| (self.count + i, first));
            own.first = own.first.take().or(after);
        }
        self.count += other.count;
        self
    }

    /// Leaves what it saw for the design, and warns of the first perimeter that is exceeded.
    pub fn finish(watch: Option<Self>, document: &mut Value) {
        let Some(watch) = watch else { return };
        let exceeded = || watch.seen.iter().filter(|s| s.first.is_some());
        let first = exceeded().min_by(|a, b| {
            let key = |s: &Seen| {
                let (place, record) = s.first.as_ref()?;
                Some((*place, -number(&record["utilization"])))
            };
            let [a, b] = [key(a), key(b)].map(|k| k.unwrap_or((usize::MAX, 0.0)));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        if let Some((seen, (_, at))) = first.and_then(|s| Some((s, s.first.as_ref()?))) {
            let place = if at["time"].is_number() {
                format!("{:.4} s", number(&at["time"]))
            } else if at["displacement"].is_number() {
                let mode = at["mode"].as_u64().map(|m| format!(" in mode {m}"));
                format!(
                    "a control displacement of {:.4e} m or rad{}, load factor {:.4e}",
                    number(&at["displacement"]),
                    mode.unwrap_or_default(),
                    number(&at["load_factor"])
                )
            } else {
                format!("a load factor of {:.4e}", number(&at["load_factor"]))
            };
            push_warning(document, "API-W-PUNCHING", format!(
                "Slab {}, column {}: the punching resistance of the perimeter at {} m is first exceeded at {place}, with a utilization of {:.3}. The analysis keeps the connection, so its results from there on are not valid. Perimeters exceeded along it: {} of {}.",
                seen.slab, seen.column, seen.checked.distance, number(&at["utilization"]),
                exceeded().count(), watch.seen.len()
            ));
        }
        let seen = watch.seen.into_iter().map(|s| {
            let mut path = json!({"worst": s.worst.0.map(|(_, record)| record)});
            if let Some((_, first)) = s.first {
                path["first_exceeded"] = first;
            }
            path
        });
        document[WATCHED] = seen.collect();
    }
}

/// Takes what [`Watch`] left: one record per perimeter, in the order of the design.
pub(in crate::run) fn take_watched(document: &mut Value) -> Vec<Value> {
    let found = document.as_object_mut().and_then(|d| d.remove(WATCHED));
    found.map_or_else(Vec::new, |v| match v {
        Value::Array(all) => all,
        _ => vec![],
    })
}

/// One record for each perimeter of each column.
pub(super) fn execute(
    e: &input::Execution,
    slab: &Slab,
    document: &Value,
    watched: &mut impl Iterator<Item = Value>,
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
                ends.push(given(case, &id)?);
            }
            loads.extend(states(&ends).into_iter().map(|load| (name, load)));
        }
        for checked in punching.perimeters(e, slab, column)? {
            let mut worst = Worst::default();
            for (name, load) in &loads {
                let Some((utilization, record)) = compare(&checked, load)? else {
                    continue;
                };
                worst.add(utilization, || {
                    let mut record = record;
                    record["column"] = json!(column.id);
                    record["distance"] = json!(checked.distance);
                    record["length"] = json!(checked.perimeter.length());
                    record["from"] = json!(name);
                    record["resisted"] = json!(checked.resisted);
                    record
                });
            }
            let path = watched.next();
            if let (Some((_, record)), Some(path)) = (&mut worst.0, path) {
                record["path"] = path;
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
