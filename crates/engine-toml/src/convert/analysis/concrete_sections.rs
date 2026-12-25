// SPDX-License-Identifier: AGPL-3.0-only

//! `[concrete_design]`. The engine checks ranges, references, and the fields of each `kind`.

use super::fields::{read_block, write_block};
use super::schema_fields::CONCRETE_DESIGN;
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
