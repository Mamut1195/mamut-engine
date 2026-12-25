// SPDX-License-Identifier: AGPL-3.0-only

//! `[foundations]`, beside any analysis of a structure. The engine checks ranges and references.

use super::fields::{read_block, write_block};
use super::schema_fields::FOUNDATIONS;
use super::*;

pub(in super::super) fn from_toml(table: &toml::Table) -> Result<Json, Failure> {
    read_block(table, FOUNDATIONS, "foundations")
}

pub(in super::super) fn write(
    out: &mut super::super::Out,
    foundations: &Json,
) -> Result<(), Failure> {
    write_block(out, foundations, FOUNDATIONS, "foundations")
}
