// SPDX-License-Identifier: AGPL-3.0-only

//! `concreteSections` and `[concrete_design]`. The engine checks ranges, references, and the
//! fields of each `kind`.

use super::fields::{check_table, plain, read_block, write_block, write_table};
use super::schema_fields::{CONCRETE_DESIGN, CONCRETE_SECTIONS_OPTIONS as OPTIONS};
use super::*;

/// `[concrete_design]`, beside any analysis of a structure.
pub(in super::super) fn design_from_toml(table: &toml::Table) -> Result<Json, Failure> {
    read_block(table, CONCRETE_DESIGN, "concrete_design")
}

pub(in super::super) fn write_design(
    out: &mut super::super::Out,
    design: &Json,
) -> Result<(), Failure> {
    write_block(out, design, CONCRETE_DESIGN, "concrete_design")
}

pub(super) fn parse(table: &toml::Table) -> Result<Json, Failure> {
    let mut options = Map::new();
    for (key, value) in table {
        if key != "method" {
            options.insert(key.clone(), plain(value, "/analysis")?);
        }
    }
    check_table(&options, OPTIONS, "/analysis")?;
    Ok(json!({"method": "concreteSections", "options": options}))
}

pub(super) fn check(analysis: &Map<String, Json>) -> Result<(), Failure> {
    super::super::reject_json_keys(analysis, &["method", "options"], "/analyses/0")?;
    let pointer = "/analyses/0/options";
    let options = require_json(analysis, "options", "/analyses/0")?;
    check_table(super::super::as_object(options, pointer)?, OPTIONS, pointer)
}

pub(super) fn write(
    out: &mut super::super::Out,
    analysis: &Map<String, Json>,
) -> Result<(), Failure> {
    let pointer = "/analyses/0/options";
    let options = require_json(analysis, "options", "/analyses/0")?;
    write_table(
        out,
        super::super::as_object(options, pointer)?,
        OPTIONS,
        "analysis",
    )
}
