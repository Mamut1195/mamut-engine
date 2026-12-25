// SPDX-License-Identifier: AGPL-3.0-only

//! `[cases.seismic_load]` with its `[[cases.seismic_load.weight]]`, both ways. The engine
//! checks the options; here only the fields and the references.

use super::*;
use serde_json::Map;

pub(super) const KEY: &str = "seismic_load";
const KEYS: [&str; 8] = [
    "direction",
    "coefficient",
    "base_shear",
    "exponent",
    "eccentricity",
    "base",
    "weight",
    analysis::AMPLIFICATION,
];

fn missing(pointer: &str) -> Failure {
    Failure::validation(Some(pointer.to_string()), "A required field is missing.")
}

/// `cases` has the names of all of them, since the weight may come from a later case.
pub(super) fn parse(
    case: &toml::Table,
    parent: &str,
    cases: &BTreeSet<String>,
) -> Result<Option<Json>, Failure> {
    let Some(value) = case.get(KEY) else {
        return Ok(None);
    };
    let pointer = format!("{parent}/{KEY}");
    let table = as_table(value, &pointer)?;
    reject_toml_keys(table, &KEYS, &pointer)?;
    let direction = table.get("direction").ok_or_else(|| missing(&pointer))?;
    let mut load = json!({"direction": expect_vec3(direction, &pointer)?});
    for key in &KEYS[1..6] {
        if *key == "exponent" || table.contains_key(*key) {
            load[*key] = json_scalar(required_scalar(table, key, &pointer)?)?;
        }
    }
    let mut weight = Vec::new();
    let terms = array_at(table, "weight", &format!("{pointer}/weight"))?;
    for (index, term) in terms.into_iter().flatten().enumerate() {
        let pointer = format!("{pointer}/weight/{index}");
        weight.push(analysis::term_toml(
            as_table(term, &pointer)?,
            cases,
            &pointer,
        )?);
    }
    load["weight"] = Json::Array(weight);
    analysis::amplification_toml(table, &mut load, &pointer)?;
    Ok(Some(load))
}

pub(super) fn write(
    out: &mut Out,
    case: &Map<String, Json>,
    parent: &str,
    cases: &BTreeSet<String>,
) -> Result<(), Failure> {
    let Some(value) = case.get(KEY) else {
        return Ok(());
    };
    let pointer = format!("{parent}/{KEY}");
    let load = as_object(value, &pointer)?;
    reject_json_keys(load, &KEYS, &pointer)?;
    out.header("[cases.seismic_load]");
    let direction = load.get("direction").ok_or_else(|| missing(&pointer))?;
    out.entry(
        "direction",
        &format_vec3_text(json_vec3(direction, &pointer)?)?,
    );
    for key in &KEYS[1..6] {
        match load.get(*key) {
            Some(value) => out.entry(key, &format_f64(json_f64(value)?)?),
            None if *key == "exponent" => return Err(missing(&pointer)),
            None => {}
        }
    }
    analysis::write_amplification(out, load, &pointer)?;
    for term in required_array(load, "weight", &format!("{pointer}/weight"))? {
        analysis::json_term(term, cases, &pointer)?;
        analysis::write_term(out, "[[cases.seismic_load.weight]]", term, &pointer)?;
    }
    Ok(())
}
