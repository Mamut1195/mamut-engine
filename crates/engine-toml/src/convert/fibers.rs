// SPDX-License-Identifier: AGPL-3.0-only

//! `[[sections.NAME.patches]]`, `[[sections.NAME.bars]]`, `crushing_length`, and `density`, both ways.

use super::*;

const LISTS: [&str; 2] = ["patches", "bars"];
const NUMBERS: [&str; 2] = ["crushing_length", "density"];
/// Keys that are not properties of the section.
pub(super) const KEYWORDS: [&str; 4] = [LISTS[0], LISTS[1], NUMBERS[0], NUMBERS[1]];
const KEYS: [&[&str]; 2] = [&["law", "y", "z", "strips"], &["law", "area", "y"]];
pub(super) const KIND: &str = "frame2d.fiber";

fn failure(pointer: &str, message: &'static str) -> Failure {
    Failure::validation(Some(pointer.to_string()), message)
}

fn pair(value: &Toml, pointer: &str) -> Result<Json, Failure> {
    let Toml::Array(items) = value else {
        return Err(failure(pointer, "A collection has the wrong shape."));
    };
    if items.len() != 2 {
        return Err(failure(pointer, "A collection has the wrong shape."));
    }
    let numbers = items
        .iter()
        .map(|item| json_scalar(expect_scalar(item, pointer)?));
    Ok(Json::Array(numbers.collect::<Result<_, _>>()?))
}

/// The `fibers` of a section, if it has any of their keys.
pub(super) fn parse(section: &toml::Table, pointer: &str) -> Result<Option<Json>, Failure> {
    let mut fibers = serde_json::Map::new();
    for (list, keys) in LISTS.into_iter().zip(KEYS) {
        let Some(items) = optional_array(section, list)? else {
            continue;
        };
        let mut records = Vec::with_capacity(items.len());
        for item in items {
            let table = as_table(item, pointer)?;
            reject_toml_keys(table, keys, pointer)?;
            let mut record = json!({"law": required_text(table, "law", pointer)?});
            for key in &keys[1..] {
                record[*key] = match table.get(*key) {
                    None => return Err(failure(pointer, "A required field is missing.")),
                    Some(value) if list == "patches" && *key != "strips" => pair(value, pointer)?,
                    Some(Toml::Integer(strips)) if *key == "strips" => json!(strips),
                    Some(_) if *key == "strips" => {
                        return Err(failure(pointer, "A value has the wrong type."))
                    }
                    Some(value) => json_scalar(expect_scalar(value, pointer)?)?,
                };
            }
            records.push(record);
        }
        fibers.insert(list.to_string(), Json::Array(records));
    }
    for key in NUMBERS {
        if let Some(value) = section.get(key) {
            let value = json_scalar(expect_scalar(value, pointer)?)?;
            fibers.insert(key.to_string(), value);
        }
    }
    Ok((!fibers.is_empty()).then_some(Json::Object(fibers)))
}

pub(super) fn write(
    out: &mut Out,
    section: &str,
    fibers: &Json,
    pointer: &str,
) -> Result<(), Failure> {
    let fibers = as_object(fibers, pointer)?;
    reject_json_keys(fibers, &KEYWORDS, pointer)?;
    for key in NUMBERS {
        if let Some(value) = fibers.get(key) {
            out.entry(key, &format_f64(json_f64(value)?)?);
        }
    }
    for (list, keys) in LISTS.into_iter().zip(KEYS) {
        for item in json_items(fibers, list, pointer)? {
            let record = as_object(item, pointer)?;
            reject_json_keys(record, keys, pointer)?;
            let mut header = "[[sections.".to_string();
            push_key(&mut header, section);
            header.push_str(&format!(".{list}]]"));
            out.header(&header);
            out.entry("law", &quoted(&json_text_field(record, "law", pointer)?));
            for key in &keys[1..] {
                let text = match record.get(*key) {
                    None => return Err(failure(pointer, "A required field is missing.")),
                    Some(Json::Array(items)) if list == "patches" && items.len() == 2 => format!(
                        "[{}, {}]",
                        format_f64(json_f64(&items[0])?)?,
                        format_f64(json_f64(&items[1])?)?
                    ),
                    Some(value) if *key == "strips" => value
                        .as_u64()
                        .ok_or_else(|| failure(pointer, "A value has the wrong type."))?
                        .to_string(),
                    Some(value) => format_f64(json_f64(value)?)?,
                };
                out.entry(key, &text);
            }
        }
    }
    Ok(())
}
