// SPDX-License-Identifier: AGPL-3.0-only

//! Steel shape of a section, in `[sections.NAME.profile]`. The engine checks its values.

use super::fields::{check_table, may, plain, write_table, Field, Kind};
use super::schema_fields::STEEL_SHAPE;
use super::*;

/// Its key in a section, in TOML and in JSON.
pub(in super::super) const KEY: &str = "profile";
const FIELDS: &[Field] = &[may(KEY, Kind::Table(STEEL_SHAPE))];

fn only(shape: Json, pointer: &str) -> Result<Map<String, Json>, Failure> {
    let table = Map::from_iter([(KEY.to_string(), shape)]);
    check_table(&table, FIELDS, pointer)?;
    Ok(table)
}

pub(in super::super) fn parse(
    section: &toml::Table,
    pointer: &str,
) -> Result<Option<Json>, Failure> {
    let Some(shape) = section.get(KEY) else {
        return Ok(None);
    };
    Ok(only(plain(shape, pointer)?, pointer)?.remove(KEY))
}

pub(in super::super) fn write(
    out: &mut super::super::Out,
    section: &str,
    shape: &Json,
    pointer: &str,
) -> Result<(), Failure> {
    let table = only(shape.clone(), pointer)?;
    let mut path = "sections.".to_string();
    super::super::push_key(&mut path, section);
    write_table(out, &table, FIELDS, &path)
}
