// SPDX-License-Identifier: AGPL-3.0-only

//! `[steel_design]`, `[connection_design]`, and `[masonry_design]`, beside any analysis of a
//! structure. The engine checks ranges and references.

use super::fields::{read_block, write_block};
use super::schema_fields::{CONNECTION_DESIGN, MASONRY_DESIGN, STEEL_DESIGN};
use super::*;

pub(in super::super) fn from_toml(table: &toml::Table) -> Result<Json, Failure> {
    read_block(table, STEEL_DESIGN, "steel_design")
}

pub(in super::super) fn write(out: &mut super::super::Out, design: &Json) -> Result<(), Failure> {
    write_block(out, design, STEEL_DESIGN, "steel_design")
}

pub(in super::super) fn connections_from_toml(table: &toml::Table) -> Result<Json, Failure> {
    read_block(table, CONNECTION_DESIGN, "connection_design")
}

pub(in super::super) fn write_connections(
    out: &mut super::super::Out,
    design: &Json,
) -> Result<(), Failure> {
    write_block(out, design, CONNECTION_DESIGN, "connection_design")
}

pub(in super::super) fn masonry_from_toml(table: &toml::Table) -> Result<Json, Failure> {
    read_block(table, MASONRY_DESIGN, "masonry_design")
}

pub(in super::super) fn write_masonry(
    out: &mut super::super::Out,
    design: &Json,
) -> Result<(), Failure> {
    write_block(out, design, MASONRY_DESIGN, "masonry_design")
}
