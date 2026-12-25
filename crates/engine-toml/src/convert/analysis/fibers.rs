// SPDX-License-Identifier: AGPL-3.0-only

//! Fibers of a section, written flat in `[sections.NAME]`. The engine checks their values.

use super::fields::{check_table, plain, write_table};
use super::schema_fields::FIBERS;
use super::*;

/// Whether a key of a section describes its fibers, and is not one of its properties.
pub(in super::super) fn has(key: &str) -> bool {
    FIBERS.iter().any(|field| field.key == key)
}

/// The `fibers` of a section, if it has any of their keys.
pub(in super::super) fn parse(
    section: &toml::Table,
    pointer: &str,
) -> Result<Option<Json>, Failure> {
    let mut fibers = Map::new();
    for (key, value) in section.iter().filter(|(key, _)| has(key)) {
        fibers.insert(key.clone(), plain(value, pointer)?);
    }
    if fibers.is_empty() {
        return Ok(None);
    }
    check_table(&fibers, FIBERS, pointer)?;
    Ok(Some(Json::Object(fibers)))
}

pub(in super::super) fn write(
    out: &mut super::super::Out,
    section: &str,
    fibers: &Json,
    pointer: &str,
) -> Result<(), Failure> {
    let fibers = super::super::as_object(fibers, pointer)?;
    check_table(fibers, FIBERS, pointer)?;
    let mut path = "sections.".to_string();
    super::super::push_key(&mut path, section);
    write_table(out, fibers, FIBERS, &path)
}
