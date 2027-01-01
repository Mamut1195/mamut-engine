// SPDX-License-Identifier: AGPL-3.0-only

//! Lists of the model that have the same fields in TOML and JSON, both ways, in document order.
//! The engine checks values and references.

use super::fields::{check_table, plain, write_table, Field};
use super::schema_fields::{
    BASE_SPRINGS as BASE_SPRINGS_FIELDS, BAY_STRUT, EDGE_LOAD, EDGE_PANEL, HINGE, ISOLATOR,
    LOAD_ENVELOPE, MEMBER_BED, PRESCRIBED, RIGID_LINK, SHELL_BED, SHELL_MATERIAL, SHELL_SECTION,
    SHELL_TEMPERATURE, VARYING_LOAD,
};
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

pub(in super::super) const MEMBER_BEDS: List = List {
    key: "member_beds",
    path: "member_beds",
    fields: MEMBER_BED,
};

pub(in super::super) const SHELL_MATERIALS: List = List {
    key: "shell_materials",
    path: "shell_materials",
    fields: SHELL_MATERIAL,
};
pub(in super::super) const SHELL_SECTIONS: List = List {
    key: "shell_sections",
    path: "shell_sections",
    fields: SHELL_SECTION,
};
/// Beside the analysis, in the root.
pub(in super::super) const LOAD_ENVELOPES: List = List {
    key: "load_envelopes",
    path: "load_envelopes",
    fields: LOAD_ENVELOPE,
};
pub(in super::super) const HINGES: List = List {
    key: "hinges",
    path: "hinges",
    fields: HINGE,
};
pub(in super::super) const ISOLATORS: List = List {
    key: "isolators",
    path: "isolators",
    fields: ISOLATOR,
};
pub(in super::super) const RIGID_LINKS: List = List {
    key: "rigid_links",
    path: "rigid_links",
    fields: RIGID_LINK,
};
/// Each one takes six ids from its own on.
pub(in super::super) const BASE_SPRINGS: List = List {
    key: "base_springs",
    path: "base_springs",
    fields: BASE_SPRINGS_FIELDS,
};
pub(in super::super) const EDGE_MOMENTS: List = List {
    key: "edge_moments",
    path: "edge_moments",
    fields: EDGE_PANEL,
};
pub(in super::super) const STRUTS: List = List {
    key: "struts",
    path: "struts",
    fields: BAY_STRUT,
};
/// Loads of a case on walls and slabs, and what its supports move.
pub(in super::super) const CASE_LISTS: [List; 4] = [
    List {
        key: "shell_temperatures",
        path: "cases.shell_temperatures",
        fields: SHELL_TEMPERATURE,
    },
    List {
        key: "varying_loads",
        path: "cases.varying_loads",
        fields: VARYING_LOAD,
    },
    List {
        key: "edge_loads",
        path: "cases.edge_loads",
        fields: EDGE_LOAD,
    },
    List {
        key: "prescribed",
        path: "cases.prescribed",
        fields: PRESCRIBED,
    },
];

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
