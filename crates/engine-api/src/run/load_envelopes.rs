//! Envelopes of the finished results: the greatest and the least of each response, the case or
//! combination that gives it, and the rest of its row at that moment.
//!
//! [`engine_analysis::envelope`] decides what governs. Here each response is read from the
//! document, so the envelope serves every method, also with a spectrum, whose extremes do not
//! act together: there only the values of `concurrent` are known to come with each other.
use super::concrete_members::forces::{number, results};
use super::*;
use crate::input::Object;
use crate::load_envelopes::{jumps, Envelope};
use engine_analysis::envelope::{RowEnvelope, Side};
use engine_core::MemberId;

/// One set of results: `side` when it only has the extremes of one side.
struct Source<'d> {
    index: usize,
    side: Option<Side>,
    case: &'d Value,
}

/// Values of a row and the rows of `concurrent` that go with some of them.
struct Row<'d> {
    values: Vec<f64>,
    concurrent: Option<(&'d Value, [usize; 3])>,
}

/// Finds the stations of a member or strip in the results of a case, and says which ones the
/// curve has; none are all those that the cases share.
struct Line<'l>(&'l dyn Fn(&Value) -> &Value, Option<&'l [f64]>);

/// Axial force and moments among the six forces of a section.
const SECTION: [usize; 3] = [0, 4, 5];

pub(super) fn execute(
    e: &input::Execution,
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<(), Failure> {
    let flat = e.model.nodes.iter().all(|n| n.dim == engine_core::Dim::D2);
    // The axial force and both moments of a cut across a story.
    let cut = if flat { [1, 3, 5] } else { [2, 3, 4] };
    let jumps = jumps(e);
    let mut found = Vec::with_capacity(e.load_envelopes.len());
    // What [`curves`] left.
    let mut curves = match document["load_envelopes"].take() {
        Value::Array(curves) => curves.into_iter(),
        _ => vec![].into_iter(),
    };
    for Object(envelope) in &e.load_envelopes {
        cancel.check()?;
        let sources = sources(envelope, document)?;
        let reader = Reader {
            envelope,
            sources: &sources,
            jumps: &jumps,
        };
        found.push(reader.read(cut, curves.next())?);
    }
    document["load_envelopes"] = json!(found);
    Ok(())
}

/// Curves of the envelopes that choose their places, from the forces of each case of the model
/// at the `places` of each one: `rows[case][member][place]`. A case would take much more memory with them.
/// It leaves them for [`execute`].
pub(super) fn curves(
    e: &input::Execution,
    places: &[Vec<f64>],
    rows: &[Vec<Vec<[f64; 6]>>],
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<(), Failure> {
    let case = |name: &str| e.model.cases.iter().position(|c| c.name == name);
    let forces = |case: usize, member: usize, at: usize| rows[case][member][at];
    let jumps = jumps(e);
    let mut found = Vec::with_capacity(e.load_envelopes.len());
    for Object(envelope) in &e.load_envelopes {
        if envelope.stations.is_none() {
            found.push(Value::Null);
            continue;
        }
        let mut terms: Vec<Vec<(usize, f64)>> = Vec::with_capacity(envelope.of.len());
        for name in &envelope.of {
            let mut all = e.model.combinations.iter();
            terms.push(match (case(name), all.find(|c| c.id == *name)) {
                (Some(case), _) => vec![(case, 1.0)],
                (None, combination) => combination
                    .into_iter()
                    .flat_map(|c| &c.terms)
                    .filter_map(|t| Some((case(&t.case)?, t.factor)))
                    .collect(),
            });
        }
        let mut lines = Vec::with_capacity(places.len());
        for (member, places) in places.iter().enumerate() {
            cancel.check()?;
            // The springs come after the members, and carry no loads.
            let id = e.model.members.get(member).map(|m| m.id);
            let sides = id
                .and_then(|id| jumps.get(&id))
                .map_or(&[][..], Vec::as_slice);
            let own = envelope.places(sides).unwrap_or_default();
            let mut stations = Vec::with_capacity(own.len());
            for place in &own {
                let Some(at) = places.iter().position(|p| p == place) else {
                    continue;
                };
                let mut line = RowEnvelope::new(6);
                for (source, terms) in terms.iter().enumerate() {
                    let mut row = [0.0; 6];
                    for &(case, factor) in terms {
                        for (sum, value) in row.iter_mut().zip(forces(case, member, at)) {
                            *sum += factor * value;
                        }
                    }
                    line.add(source, *place, &row)?;
                }
                let mut record = write(envelope, &line, false);
                record["position"] = json!(place);
                stations.push(record);
            }
            lines.push(Value::Array(stations));
        }
        found.push(Value::Array(lines));
    }
    document["load_envelopes"] = Value::Array(found);
    Ok(())
}

fn sources<'d>(envelope: &Envelope, document: &'d Value) -> Result<Vec<Source<'d>>, Failure> {
    let mut found = Vec::with_capacity(envelope.of.len());
    for (index, name) in envelope.of.iter().enumerate() {
        for (case, side) in results(document, name)? {
            let side = side.map(|side| match side {
                "maximum" => Side::Maximum,
                _ => Side::Minimum,
            });
            found.push(Source { index, side, case });
        }
    }
    Ok(found)
}

struct Reader<'a> {
    envelope: &'a Envelope,
    sources: &'a [Source<'a>],
    /// By member.
    jumps: &'a BTreeMap<MemberId, Vec<f64>>,
}

impl Reader<'_> {
    /// Every response of the results.
    fn read(&self, cut: [usize; 3], curves: Option<Value>) -> Result<Value, Failure> {
        let mut found = json!({"id": self.envelope.id, "of": self.envelope.of});
        found["nodes"] = self.each("nodes", |i| {
            Ok(json!({
                "displacements": self.row(&|c| plain(&c["nodes"][i]["displacements"]))?,
                "reactions": self.row(&|c| plain(&c["nodes"][i]["reactions"]))?,
            }))
        })?;
        let curves = match curves {
            Some(Value::Array(curves)) => Some(curves),
            _ => None,
        };
        found["members"] = self.each("members", |i| {
            let id = self.first()["members"][i]["id"].as_u64();
            let id = id.and_then(|id| u32::try_from(id).ok()).map(MemberId);
            let sides = id.and_then(|id| self.jumps.get(&id));
            let places = self.envelope.places(sides.map_or(&[], Vec::as_slice));
            let line = Line(&|c| &c["members"][i]["stations"], places.as_deref());
            let stations = match curves.is_some() {
                true => vec![],
                false => self.stations(&line)?,
            };
            Ok(json!({"stations": stations, "extremes": self.along(&line)?}))
        })?;
        for (i, curve) in curves.into_iter().flatten().enumerate() {
            found["members"][i]["stations"] = curve;
        }
        if self.has("shells") {
            found["shells"] = self.each("shells", |i| {
                let points = self.list(&|c| &c["shells"][i]["points"], |p, first| {
                    let row = self.row(&|c| plain(&c["shells"][i]["points"][p]["resultants"]))?;
                    Ok(json!({"position": first["position"], "resultants": row}))
                })?;
                Ok(json!({"points": points}))
            })?;
        }
        if self.has("stories") {
            found["stories"] = self.each("stories", |i| {
                let levels = |at: &dyn Fn(&'_ Value) -> &'_ Value| -> Result<Value, Failure> {
                    let level = |name: &'static str| {
                        self.row(&|c| {
                            let part = at(c);
                            Row {
                                values: numbers(&part[name]),
                                concurrent: concurrent(&part["concurrent"][name], cut),
                            }
                        })
                    };
                    Ok(json!({"bottom": level("bottom")?, "top": level("top")?}))
                };
                let mut story = levels(&|c| &c["stories"][i])?;
                for key in ["drift_x", "drift_y"] {
                    story[key] = self.range(&|c| &c["stories"][i][key], "value")?;
                }
                story["groups"] = self.list(&|c| &c["stories"][i]["groups"], |g, first| {
                    let mut group = levels(&|c| &c["stories"][i]["groups"][g])?;
                    group["id"] = first["id"].clone();
                    Ok(group)
                })?;
                Ok(story)
            })?;
        }
        if self.has("strips") {
            found["strips"] = self.each("strips", |i| {
                let line = Line(&|c| &c["strips"][i]["stations"], None);
                Ok(json!({"stations": self.stations(&line)?, "extremes": self.along(&line)?}))
            })?;
        }
        if self.has("ground") {
            found["ground"] = self.each("ground", |i| {
                Ok(json!({
                    "force": self.row(&|c| plain(&c["ground"][i]["force"]))?,
                    "pressure": self.range(&|c| &c["ground"][i], "pressure")?,
                }))
            })?;
        }
        if self.has("member_ground") {
            found["member_ground"] = self.each("member_ground", |i| {
                let mut bed = json!({
                    "force": self.row(&|c| plain(&c["member_ground"][i]["force"]))?,
                    "moment": self.row(&|c| plain(&c["member_ground"][i]["moment"]))?,
                });
                let pressure = self.range(&|c| &c["member_ground"][i], "pressure")?;
                if !pressure.is_null() {
                    bed["pressure"] = pressure;
                }
                Ok(bed)
            })?;
        }
        Ok(found)
    }

    fn first(&self) -> &Value {
        self.sources.first().map_or(&Value::Null, |s| s.case)
    }

    fn has(&self, key: &str) -> bool {
        self.first()[key].is_array()
    }

    /// One record for each entity of a list, with its ID. Every case has the same entities in
    /// the same order.
    fn each(
        &self,
        key: &str,
        record: impl Fn(usize) -> Result<Value, Failure>,
    ) -> Result<Value, Failure> {
        self.list(&|c| &c[key], |i, first| {
            for source in self.sources {
                if source.case[key][i]["id"] != first["id"] {
                    return Err(self.unlike(&format!("{key} {}", first["id"])));
                }
            }
            let mut record = record(i)?;
            record["id"] = first["id"].clone();
            Ok(record)
        })
    }

    fn list(
        &self,
        read: &dyn Fn(&'_ Value) -> &'_ Value,
        record: impl Fn(usize, &Value) -> Result<Value, Failure>,
    ) -> Result<Value, Failure> {
        let list = read(self.first()).as_array();
        let records = list.into_iter().flatten().enumerate();
        let records: Result<Vec<_>, _> = records.map(|(i, first)| record(i, first)).collect();
        records.map(Value::Array)
    }

    fn unlike(&self, what: &str) -> Failure {
        let message = format!(
            "load_envelopes {}: its cases do not have the same {what}.",
            self.envelope.id
        );
        EngineError::new("ENG-E-0010", message).into()
    }

    fn row(&self, read: &dyn Fn(&'_ Value) -> Row<'_>) -> Result<Value, Failure> {
        let mut found: Option<RowEnvelope> = None;
        for source in self.sources {
            let row = read(source.case);
            let known = found.get_or_insert_with(|| RowEnvelope::new(row.values.len()));
            add(known, source, 0.0, &row)?;
        }
        Ok(found.map_or(Value::Null, |f| write(self.envelope, &f, false)))
    }

    /// Envelope at each station of the curve, or at those that all the cases have. A combination also has the places where
    /// its own diagrams turn, and those only count for [`Self::along`].
    fn stations(&self, line: &Line<'_>) -> Result<Vec<Value>, Failure> {
        // A cut inside a strip has two stations in the same place.
        let places = |case: &Value| {
            let mut seen: Vec<(f64, usize)> = Vec::new();
            for station in (line.0)(case).as_array().into_iter().flatten() {
                let position = number(&station["position"]);
                let before = seen.last().filter(|(p, _)| *p == position);
                seen.push((position, before.map_or(0, |(_, k)| k + 1)));
            }
            seen
        };
        let all: Vec<_> = self.sources.iter().map(|s| places(s.case)).collect();
        let mut found = Vec::new();
        let asked = |(p, side): &(f64, usize)| line.1.is_none_or(|a| *side == 0 && a.contains(p));
        for place in all.first().into_iter().flatten().filter(|p| asked(p)) {
            let mut envelope = RowEnvelope::new(6);
            let mut whole = true;
            for (source, places) in self.sources.iter().zip(&all) {
                let Some(at) = places.iter().position(|p| p == place) else {
                    whole = false;
                    break;
                };
                let row = section(&(line.0)(source.case)[at]);
                add(&mut envelope, source, place.0, &row)?;
            }
            if whole {
                let mut record = write(self.envelope, &envelope, false);
                record["position"] = json!(place.0);
                found.push(record);
            }
        }
        if line.1.is_some_and(|asked| asked.len() != found.len()) {
            return Err(self.unlike("stations"));
        }
        Ok(found)
    }

    /// Envelope over all the stations of all the cases, with the place of each peak.
    fn along(&self, line: &Line<'_>) -> Result<Value, Failure> {
        let mut found = RowEnvelope::new(6);
        for source in self.sources {
            for station in (line.0)(source.case).as_array().into_iter().flatten() {
                let position = number(&station["position"]);
                add(&mut found, source, position, &section(station))?;
            }
        }
        Ok(write(self.envelope, &found, true))
    }

    /// Envelope of a record that already has the greatest and the least of some nodes.
    fn range(&self, read: &dyn Fn(&'_ Value) -> &'_ Value, key: &str) -> Result<Value, Failure> {
        let mut found = json!({});
        for (side, sign) in [("max", 1.0), ("min", -1.0)] {
            let mut most: Option<(f64, Value)> = None;
            for source in self.sources {
                let skip = match source.side {
                    Some(Side::Maximum) => sign < 0.0,
                    Some(Side::Minimum) => sign > 0.0,
                    None => false,
                };
                let record = &read(source.case)[side];
                let Some(value) = record[key].as_f64().filter(|_| !skip) else {
                    continue;
                };
                if most
                    .as_ref()
                    .is_none_or(|(known, _)| sign * value > sign * known)
                {
                    let mut record = record.clone();
                    record["from"] = json!(self.envelope.of[source.index]);
                    most = Some((value, record));
                }
            }
            match most {
                Some((_, record)) => found[side] = record,
                // A story without vertical lines, or a bed without nodes.
                None => return Ok(Value::Null),
            }
        }
        Ok(found)
    }
}

fn write(envelope: &Envelope, found: &RowEnvelope, along: bool) -> Value {
    let mut record = json!({});
    for (side, name) in [(Side::Maximum, "maximum"), (Side::Minimum, "minimum")] {
        let peaks: Vec<_> = found.peaks(side).iter().flatten().collect();
        let from: Vec<_> = peaks.iter().map(|p| &envelope.of[p.source]).collect();
        let mut own = json!({"rows": peaks.iter().map(|p| &p.row).collect::<Vec<_>>(),
            "from": from});
        if along {
            own["at"] = json!(peaks.iter().map(|p| p.at).collect::<Vec<_>>());
        }
        record[name] = own;
    }
    record
}

fn numbers(list: &Value) -> Vec<f64> {
    list.as_array().into_iter().flatten().map(number).collect()
}

fn plain(list: &Value) -> Row<'_> {
    Row {
        values: numbers(list),
        concurrent: None,
    }
}

fn concurrent(rows: &Value, places: [usize; 3]) -> Option<(&Value, [usize; 3])> {
    rows.is_array().then_some((rows, places))
}

fn section(station: &Value) -> Row<'_> {
    Row {
        values: numbers(&station["forces_local"]),
        concurrent: concurrent(&station["concurrent"], SECTION),
    }
}

fn add(
    found: &mut RowEnvelope,
    source: &Source<'_>,
    at: f64,
    row: &Row<'_>,
) -> Result<(), EngineError> {
    let Some(side) = source.side else {
        return found.add(source.index, at, &row.values);
    };
    found.add_extremes(side, (source.index, at), &row.values, |i| {
        let Some((rows, places)) = row.concurrent else {
            return Vec::new();
        };
        let Some(k) = places.iter().position(|place| *place == i) else {
            return Vec::new();
        };
        let value = |j: usize| (places[j], number(&rows[k][j]));
        [0, 1, 2].map(value).to_vec()
    })
}
