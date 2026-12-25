// SPDX-License-Identifier: AGPL-3.0-only

//! `[[analysis.combinations]]` of a spectrum with their `static_loads`, both ways. The engine
//! checks the identifiers; here only the fields and the references.

use super::*;

pub(super) const KEY: &str = "combinations";
const LOADS: &str = "static_loads";
const FACTOR: &str = "spectrum_factor";
const KEYS: [&str; 3] = ["id", FACTOR, LOADS];

pub(super) fn parse(table: &toml::Table, cases: &BTreeSet<String>) -> Result<Json, Failure> {
    let mut combinations = Vec::new();
    for (i, item) in array_of(table, KEY, "/analysis")?.iter().enumerate() {
        let pointer = format!("/analysis/{KEY}/{i}");
        let item = super::super::as_table(item, &pointer)?;
        super::super::reject_toml_keys(item, &KEYS, &pointer)?;
        let mut loads = Vec::new();
        for (j, term) in array_of(item, LOADS, &pointer)?.iter().enumerate() {
            let child = format!("{pointer}/{LOADS}/{j}");
            loads.push(term_toml(
                super::super::as_table(term, &child)?,
                cases,
                &child,
            )?);
        }
        let (factor, factor_json) = owned_number(required(item, FACTOR, &pointer)?, &pointer)?;
        range(factor, loads.len(), &pointer)?;
        combinations.push(json!({
            "id": text_toml(item, "id", &pointer)?,
            LOADS: loads,
            FACTOR: factor_json,
        }));
    }
    Ok(Json::Array(combinations))
}

pub(super) fn check(
    options: &Map<String, Json>,
    cases: &BTreeSet<String>,
    parent: &str,
) -> Result<(), Failure> {
    if !options.contains_key(KEY) {
        return Ok(());
    }
    for (i, item) in json_items(options, KEY, parent)?.iter().enumerate() {
        let pointer = format!("{parent}/{KEY}/{i}");
        let item = super::super::as_object(item, &pointer)?;
        super::super::reject_json_keys(item, &KEYS, &pointer)?;
        super::super::json_text_field(item, "id", &pointer)?;
        let loads = json_items(item, LOADS, &pointer)?;
        for (j, term) in loads.iter().enumerate() {
            json_term(term, cases, &format!("{pointer}/{LOADS}/{j}"))?;
        }
        let factor = super::super::json_f64(require_json(item, FACTOR, &pointer)?)?;
        range(factor, loads.len(), &pointer)?;
    }
    Ok(())
}

fn range(factor: f64, loads: usize, pointer: &str) -> Result<(), Failure> {
    at_least(loads, 1, pointer)?;
    if factor < 0.0 {
        return Err(invalid(pointer, "A value is outside the allowed range."));
    }
    Ok(())
}

pub(super) fn write(
    out: &mut super::super::Out,
    options: &Map<String, Json>,
    parent: &str,
) -> Result<(), Failure> {
    if !options.contains_key(KEY) {
        return Ok(());
    }
    for item in json_items(options, KEY, parent)? {
        let item = super::super::as_object(item, parent)?;
        out.header("[[analysis.combinations]]");
        emit_text(out, "id", require_json(item, "id", parent)?)?;
        emit_f64(out, FACTOR, require_json(item, FACTOR, parent)?)?;
        for term in json_items(item, LOADS, parent)? {
            write_term(out, "[[analysis.combinations.static_loads]]", term, parent)?;
        }
    }
    Ok(())
}
