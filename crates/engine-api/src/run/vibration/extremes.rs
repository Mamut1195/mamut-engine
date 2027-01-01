//! Greatest and least values of a case that changes in time.
use super::super::modal_pushover::drifts;
use super::*;
use engine_analysis::stories::StoryResult;

/// The cases `maximum` and `minimum`: each value has its own instant.
#[derive(Default)]
pub(super) struct Extremes {
    sides: Option<[Value; 2]>,
    /// Drifts of each vertical line.
    drifts: Option<[Vec<StoryResult>; 2]>,
}

impl Extremes {
    pub fn add(&mut self, case: &Value, cuts: &Cuts) -> EResult<()> {
        if !cuts.stories.is_empty() {
            let now = drifts(case, cuts)?;
            let sides = self
                .drifts
                .get_or_insert_with(|| [now.clone(), now.clone()]);
            for (side, keep) in sides.iter_mut().zip([f64::max, f64::min]) {
                let lines = side.iter_mut().flat_map(|s| &mut s.drifts);
                for (kept, new) in lines.zip(now.iter().flat_map(|s| &s.drifts)) {
                    kept.ratio = [0, 1].map(|axis| keep(kept.ratio[axis], new.ratio[axis]));
                }
            }
        }
        let Some(sides) = &mut self.sides else {
            let mut sides = [case.clone(), case.clone()];
            for (side, name) in sides.iter_mut().zip(["maximum", "minimum"]) {
                side["case"] = json!(name);
                side["factor"] = json!(1.0);
            }
            self.sides = Some(sides);
            return Ok(());
        };
        for (side, sense) in sides.iter_mut().zip([1.0, -1.0]) {
            widen(side, case, sense);
        }
        Ok(())
    }

    pub fn finish(self) -> Vec<Value> {
        let mut sides: Vec<_> = self.sides.into_iter().flatten().collect();
        for (side, (sense, inner)) in sides.iter_mut().zip([(1.0, "min"), (-1.0, "max")]) {
            // Along the member, as those of the other analyses in time: `inner` is the end of
            // the range that the stations of this case have.
            for member in side["members"].as_array_mut().into_iter().flatten() {
                let stations = member["stations"].as_array().cloned().unwrap_or_default();
                let fields = member["extremes"].as_array_mut().into_iter().flatten();
                for (i, field) in fields.enumerate() {
                    let value = |s: &Value| s["forces_local"][i].as_f64().unwrap_or(0.0);
                    let least = stations
                        .iter()
                        .min_by(|a, b| (sense * value(a)).total_cmp(&(sense * value(b))));
                    if let Some(s) = least {
                        field[inner] = json!({"value": value(s), "at_station": s["position"]});
                    }
                }
            }
        }
        for (side, stories) in sides.iter_mut().zip(self.drifts.into_iter().flatten()) {
            let found = crate::stories::results(&stories);
            for (i, row) in side["stories"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .enumerate()
            {
                row["drift_x"] = found[i]["drift_x"].clone();
                row["drift_y"] = found[i]["drift_y"].clone();
            }
        }
        sides
    }
}

/// Keeps in `kept` the greatest values for sense 1, and the least ones for −1.
fn widen(kept: &mut Value, new: &Value, sense: f64) {
    match (&mut *kept, new) {
        (Value::Number(a), Value::Number(b)) => {
            let [a, b] = [&*a, b].map(|v| v.as_f64().unwrap_or(0.0));
            if sense * b > sense * a {
                *kept = new.clone();
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for (a, b) in a.iter_mut().zip(b) {
                widen(a, b, sense);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            // A value and where it is.
            for key in ["value", "pressure"] {
                if let (Some(x), Some(y)) = (field(a, key), field(b, key)) {
                    // Beside other values of the same place, each has its own extreme.
                    if a.contains_key("load") {
                        break;
                    }
                    let [x, y] = [x, y].map(|v| v.as_f64().unwrap_or(0.0));
                    if sense * y > sense * x {
                        *kept = new.clone();
                    }
                    return;
                }
            }
            // Every instant has the same fields, in the same order.
            let mut fields = b.iter();
            for (key, a) in a.iter_mut() {
                let b = match fields.next() {
                    Some((same, b)) if same == key => b,
                    _ => match b.get(key) {
                        Some(b) => b,
                        None => continue,
                    },
                };
                match key.as_str() {
                    "case"
                    | "factor"
                    | "id"
                    | "position"
                    | "prescribed_displacements"
                    | "drift_x"
                    | "drift_y" => {}
                    // Each instant has some sections of its own, where the shear is zero.
                    "stations" => {
                        let new = b.as_array().map_or(&[][..], Vec::as_slice);
                        // Both go along the member.
                        let mut next = 0;
                        if let Value::Array(stations) = a {
                            stations.retain_mut(|s| {
                                let at = s["position"].as_f64();
                                while new.get(next).is_some_and(|n| n["position"].as_f64() < at) {
                                    next += 1;
                                }
                                let same = new.get(next).filter(|n| n["position"].as_f64() == at);
                                if let Some(new) = same {
                                    widen(s, new, sense);
                                }
                                same.is_some()
                            });
                        }
                    }
                    _ => widen(a, b, sense),
                }
            }
        }
        _ => {}
    }
}

/// A field of an object with few of them: most names already differ in their length, which a
/// search in order does not use.
fn field<'a>(object: &'a serde_json::Map<String, Value>, name: &str) -> Option<&'a Value> {
    object.iter().find(|(key, _)| *key == name).map(|(_, v)| v)
}
