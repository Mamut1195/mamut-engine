// SPDX-License-Identifier: AGPL-3.0-only

//! `[[strips]]`, both ways, in document order. The engine checks the geometry; here only the
//! fields and the references.

use super::stories::{failure, unique, Known};
use super::*;

/// Vectors, with whether they are required.
const VECTORS: [(&str, bool); 3] = [("from", true), ("to", true), ("orientation", false)];
const KEYS: [&str; 7] = [
    "id",
    "members",
    "shells",
    "from",
    "to",
    "orientation",
    "positions",
];

pub(super) fn parse(items: Option<&Vec<Toml>>, known: &Known) -> Result<Vec<Json>, Failure> {
    let mut strips = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, item) in items.into_iter().flatten().enumerate() {
        let pointer = format!("/strips/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &KEYS, &pointer)?;
        let id = required_text(table, "id", &pointer)?;
        unique(&mut seen, &id, &pointer)?;
        let mut strip = json!({"id": id});
        for (key, known) in [("members", &known.members), ("shells", &known.shells)] {
            if table.contains_key(key) {
                strip[key] = json!(id_list(table.get(key), &pointer, known)?);
            }
        }
        for (key, required) in VECTORS {
            match table.get(key) {
                Some(value) => strip[key] = expect_vec3(value, &pointer)?,
                None if required => return Err(failure(&pointer, "A required field is missing.")),
                None => {}
            }
        }
        if let Some(positions) = optional_array(table, "positions")? {
            let positions = positions
                .iter()
                .map(|value| json_scalar(expect_scalar(value, &pointer)?));
            strip["positions"] = Json::Array(positions.collect::<Result<_, _>>()?);
        }
        strips.push(strip);
    }
    Ok(strips)
}

pub(super) fn write(out: &mut Out, strips: &[Json], known: &Known) -> Result<(), Failure> {
    let mut seen = BTreeSet::new();
    for (index, item) in strips.iter().enumerate() {
        let pointer = format!("/model/strips/{index}");
        let strip = as_object(item, &pointer)?;
        reject_json_keys(strip, &KEYS, &pointer)?;
        let id = json_text_field(strip, "id", &pointer)?;
        unique(&mut seen, &id, &pointer)?;
        out.header("[[strips]]");
        out.entry("id", &quoted(&id));
        for (key, known) in [("members", &known.members), ("shells", &known.shells)] {
            if let Some(ids) = strip.get(key) {
                out.entry(key, &format_id_list(&json_id_list(ids, &pointer, known)?));
            }
        }
        for (key, required) in VECTORS {
            match strip.get(key) {
                Some(value) => out.entry(key, &format_vec3_text(json_vec3(value, &pointer)?)?),
                None if required => return Err(failure(&pointer, "A required field is missing.")),
                None => {}
            }
        }
        if let Some(positions) = strip.get("positions").and_then(Json::as_array) {
            let positions = positions.iter().map(|p| format_f64(json_f64(p)?));
            let positions: Vec<_> = positions.collect::<Result<_, Failure>>()?;
            out.entry("positions", &format!("[{}]", positions.join(", ")));
        }
    }
    Ok(())
}
