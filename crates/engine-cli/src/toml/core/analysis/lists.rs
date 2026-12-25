// SPDX-License-Identifier: AGPL-3.0-only

//! Lists of the model that have the same fields in TOML and JSON, both ways, in document order.
//! The engine checks values and references.

use super::fields::{check_table, plain, write_table, Field};
use super::schema_fields::SHELL_BED;
use super::*;

/// A list and the fields of its items.
pub(in super::super) struct List {
    pub key: &'static str,
    /// Path of its headers.
    path: &'static str,
    fields: &'static [Field],
}

pub(in super::super) const SHELL_BEDS: List = List {
    key: "shell_beds",
    path: "shell_beds",
    fields: SHELL_BED,
};

impl List {
    /// The items of a table that may have the list; `parent` is the pointer of the table.
    pub fn parse(&self, table: &toml::Table, parent: &str) -> Result<Vec<Json>, Failure> {
        let items = super::super::optional_array(table, self.key)?;
        let mut out = Vec::new();
        for (index, item) in items.into_iter().flatten().enumerate() {
            let pointer = format!("{parent}/{}/{index}", self.key);
            let item = plain(item, &pointer)?;
            check_table(
                super::super::as_object(&item, &pointer)?,
                self.fields,
                &pointer,
            )?;
            out.push(item);
        }
        Ok(out)
    }

    pub fn write(
        &self,
        out: &mut super::super::Out,
        items: &[Json],
        parent: &str,
    ) -> Result<(), Failure> {
        for (index, item) in items.iter().enumerate() {
            let pointer = format!("{parent}/{}/{index}", self.key);
            let item = super::super::as_object(item, &pointer)?;
            check_table(item, self.fields, &pointer)?;
            out.header(&format!("[[{}]]", self.path));
            write_table(out, item, self.fields, self.path)?;
        }
        Ok(())
    }
}
