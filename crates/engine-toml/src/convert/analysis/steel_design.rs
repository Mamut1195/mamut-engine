// SPDX-License-Identifier: AGPL-3.0-only

//! `[steel_design]`, beside any analysis of a structure. The engine checks ranges and references.

use super::fields::{read_block, write_block};
use super::schema_fields::STEEL_DESIGN;
use super::*;

pub(in super::super) fn from_toml(table: &toml::Table) -> Result<Json, Failure> {
    read_block(table, STEEL_DESIGN, "steel_design")
}

pub(in super::super) fn write(out: &mut super::super::Out, design: &Json) -> Result<(), Failure> {
    write_block(out, design, STEEL_DESIGN, "steel_design")
}
