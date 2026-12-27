// SPDX-License-Identifier: AGPL-3.0-only

//! Sections and laws, each with a name and its values.

use super::analysis::{fibers, profile};
use super::*;

const KINDS: [&str; 6] = [
    "elastic",
    "steel.bilinear_kinematic",
    "concrete.parabolic",
    "multilinear_elastic",
    "elastic.cubic",
    "elastic_plastic",
];

const MODES: [&str; 3] = ["both", "compression_only", "tension_only"];

pub(super) struct Named {
    pub(super) name: String,
    pub(super) names: BTreeSet<String>,
    pub(super) body: Json,
}

pub(super) fn parse_sections(table: Option<&toml::Table>) -> Result<Vec<Named>, Failure> {
    let Some(table) = table else {
        return Ok(Vec::new());
    };
    let mut sections = Vec::new();
    for (index, (name, value)) in table.iter().enumerate() {
        let pointer = format!("/sections/{index}");
        check_text_len(name, &pointer)?;
        let properties = as_table(value, &pointer)?;
        let mut names = BTreeSet::new();
        let mut pairs = Vec::new();
        let fibers = fibers::parse(properties, &pointer)?;
        let shape = profile::parse(properties, &pointer)?;
        for (key, property) in properties {
            if fibers::has(key) || key == profile::KEY {
                continue;
            }
            check_text_len(key, &pointer)?;
            if !names.insert(key.clone()) {
                return Err(Failure::validation(
                    Some(pointer),
                    "An identifier is duplicated.",
                ));
            }
            let scalar = expect_scalar(property, &pointer)?;
            pairs.push((key.clone(), json_scalar(scalar)?));
        }
        pairs.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
        let properties = pairs
            .into_iter()
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect::<Vec<_>>();
        let mut body = json!({"id": name, "properties": properties});
        if let Some(fibers) = fibers {
            body["fibers"] = fibers;
        }
        if let Some(shape) = shape {
            body[profile::KEY] = shape;
        }
        sections.push(Named {
            name: name.clone(),
            names,
            body,
        });
    }
    sections.sort_by(|left, right| left.name.as_bytes().cmp(right.name.as_bytes()));
    Ok(sections)
}

pub(super) fn parse_laws(table: Option<&toml::Table>) -> Result<Vec<Named>, Failure> {
    let Some(table) = table else {
        return Ok(Vec::new());
    };
    let mut laws = Vec::new();
    for (index, (name, value)) in table.iter().enumerate() {
        let pointer = format!("/laws/{index}");
        check_text_len(name, &pointer)?;
        let law = as_table(value, &pointer)?;
        let kind = match law.get("kind") {
            None => None,
            Some(Toml::String(value)) if KINDS.contains(&value.as_str()) => Some(value.clone()),
            Some(Toml::String(_)) => {
                return Err(Failure::validation(
                    Some(pointer),
                    "A law field is not an allowed value.",
                ))
            }
            Some(_) => {
                return Err(Failure::validation(
                    Some(pointer),
                    "A value has the wrong type.",
                ))
            }
        };
        let mode = match law.get("mode") {
            None => None,
            Some(Toml::String(value)) if MODES.contains(&value.as_str()) => Some(value.clone()),
            Some(Toml::String(_)) => {
                return Err(Failure::validation(
                    Some(pointer),
                    "A law field is not an allowed value.",
                ))
            }
            Some(_) => {
                return Err(Failure::validation(
                    Some(pointer),
                    "A value has the wrong type.",
                ))
            }
        };
        let points = match law.get("points") {
            None => None,
            Some(value) => Some(expect_points(value, &pointer)?),
        };
        let mut names = BTreeSet::new();
        let mut pairs = Vec::new();
        for (key, parameter) in law {
            if matches!(key.as_str(), "kind" | "mode" | "points") {
                continue;
            }
            check_text_len(key, &pointer)?;
            let scalar = expect_scalar(parameter, &pointer)?;
            names.insert(key.clone());
            pairs.push((key.clone(), json_scalar(scalar)?));
        }
        pairs.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
        let parameters = pairs
            .into_iter()
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect::<Vec<_>>();
        let mut body = json!({"name": name, "parameters": parameters});
        if let Some(kind) = kind {
            body["kind"] = json!(kind);
        }
        if let Some(mode) = mode {
            body["mode"] = json!(mode);
        }
        if let Some(points) = points {
            body["points"] = points;
        }
        laws.push(Named {
            name: name.clone(),
            names,
            body,
        });
    }
    laws.sort_by(|left, right| left.name.as_bytes().cmp(right.name.as_bytes()));
    Ok(laws)
}

pub(super) fn write_sections(out: &mut Out, items: &[Json]) -> Result<(), Failure> {
    let mut sections = section_records(items)?;
    sections.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
    for (name, properties, fibers, shape) in sections {
        out.header_named("sections", &name);
        for (key, value) in properties {
            out.entry(&key, &format_f64(value)?);
        }
        if let Some(fibers) = fibers {
            fibers::write(out, &name, fibers, "/model/sections")?;
        }
        if let Some(shape) = shape {
            profile::write(out, &name, shape, "/model/sections")?;
        }
    }
    Ok(())
}

pub(super) fn write_laws(out: &mut Out, items: &[Json]) -> Result<(), Failure> {
    let mut laws = law_records(items)?;
    laws.sort_by(|left, right| left.name.as_bytes().cmp(right.name.as_bytes()));
    for law in laws {
        out.header_named("laws", &law.name);
        if let Some(kind) = law.kind {
            out.entry("kind", &quoted(&kind));
        }
        if let Some(mode) = law.mode {
            out.entry("mode", &quoted(&mode));
        }
        if let Some(points) = law.points {
            out.entry("points", &points);
        }
        for (key, value) in law.parameters {
            out.entry(&key, &format_f64(value)?);
        }
    }
    Ok(())
}

type SectionProperty = (String, f64);

/// Name, properties, fibers, and profile.
type SectionRecord<'a> = (
    String,
    Vec<SectionProperty>,
    Option<&'a Json>,
    Option<&'a Json>,
);

fn section_records(items: &[Json]) -> Result<Vec<SectionRecord<'_>>, Failure> {
    let mut records = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/model/sections/{index}");
        let section = as_object(item, &pointer)?;
        reject_json_keys(
            section,
            &["id", "properties", "fibers", profile::KEY],
            &pointer,
        )?;
        let id = json_text_field(section, "id", &pointer)?;
        if !seen.insert(id.clone()) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let pairs = property_pairs(
            section.get("properties").ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
            &pointer,
        )?;
        // Those names describe the fibers and the profile in TOML.
        let taken = |name: &str| fibers::has(name) || name == profile::KEY;
        if pairs.iter().any(|(name, _)| taken(name)) {
            return Err(Failure::validation(
                Some(pointer),
                "A value is not an allowed choice.",
            ));
        }
        records.push((id, pairs, section.get("fibers"), section.get(profile::KEY)));
    }
    Ok(records)
}

pub(super) struct LawOut {
    pub(super) name: String,
    pub(super) kind: Option<String>,
    pub(super) mode: Option<String>,
    pub(super) points: Option<String>,
    pub(super) parameters: Vec<(String, f64)>,
}

pub(super) fn law_records(items: &[Json]) -> Result<Vec<LawOut>, Failure> {
    let mut records = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/model/laws/{index}");
        let law = as_object(item, &pointer)?;
        reject_json_keys(
            law,
            &["name", "parameters", "kind", "points", "mode"],
            &pointer,
        )?;
        let name = json_text_field(law, "name", &pointer)?;
        if !seen.insert(name.clone()) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let kind = match law.get("kind") {
            None => None,
            Some(Json::String(value)) if KINDS.contains(&value.as_str()) => Some(value.clone()),
            Some(Json::String(_)) => {
                return Err(Failure::validation(
                    Some(pointer),
                    "A law field is not an allowed value.",
                ))
            }
            Some(_) => {
                return Err(Failure::validation(
                    Some(pointer),
                    "A value has the wrong type.",
                ))
            }
        };
        let mode = match law.get("mode") {
            None => None,
            Some(Json::String(value)) if MODES.contains(&value.as_str()) => Some(value.clone()),
            Some(Json::String(_)) => {
                return Err(Failure::validation(
                    Some(pointer),
                    "A law field is not an allowed value.",
                ))
            }
            Some(_) => {
                return Err(Failure::validation(
                    Some(pointer),
                    "A value has the wrong type.",
                ))
            }
        };
        let points = match law.get("points") {
            None => None,
            Some(value) => Some(format_points(value, &pointer)?),
        };
        let parameters = property_pairs(
            law.get("parameters").ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
            &pointer,
        )?;
        // P1: kind, points and mode are metadata, never parameter names.
        if parameters
            .iter()
            .any(|(name, _)| matches!(name.as_str(), "kind" | "mode" | "points"))
        {
            return Err(Failure::validation(
                Some(pointer),
                "A law field is not an allowed value.",
            ));
        }
        records.push(LawOut {
            name,
            kind,
            mode,
            points,
            parameters,
        });
    }
    Ok(records)
}

fn property_pairs(value: &Json, pointer: &str) -> Result<Vec<(String, f64)>, Failure> {
    let Some(items) = value.as_array() else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    };
    let mut pairs = Vec::new();
    let mut seen = BTreeSet::new();
    for item in items {
        let pair = as_object(item, pointer)?;
        reject_json_keys(pair, &["name", "value"], pointer)?;
        let name = json_text_field(pair, "name", pointer)?;
        if !seen.insert(name.clone()) {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "An identifier is duplicated.",
            ));
        }
        let number = json_f64(pair.get("value").ok_or_else(|| {
            Failure::validation(Some(pointer.to_string()), "A required field is missing.")
        })?)?;
        pairs.push((name, number));
    }
    pairs.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
    Ok(pairs)
}

pub(super) fn name_sets(
    items: &[Json],
    field: &str,
    pointer: &str,
) -> Result<BTreeMap<String, BTreeSet<String>>, Failure> {
    let mut sets = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        let object = as_object(item, &format!("{pointer}/{index}"))?;
        let id_key = if field == "properties" { "id" } else { "name" };
        let Some(id) = object.get(id_key).and_then(Json::as_str) else {
            continue;
        };
        let names = object
            .get(field)
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("name").and_then(Json::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        sets.insert(id.to_string(), names);
    }
    Ok(sets)
}
