// SPDX-License-Identifier: AGPL-3.0-only

//! `[[cases.pressure_loads]]` and `[[cases.area_loads]]`, both ways, in document order.
//! The engine checks the geometry; here only the fields and the references.

use super::*;

/// Fields of a kind of load: a list of ids, and then numbers and vectors.
pub(super) struct Kind {
    key: &'static str,
    ids: &'static str,
    numbers: &'static [(&'static str, bool)],
    vectors: &'static [(&'static str, bool)],
}

/// Names go with whether they are required.
pub(super) const PRESSURE: Kind = Kind {
    key: "pressure_loads",
    ids: "shells",
    numbers: &[("level", true), ("unit_weight", false), ("pressure", false)],
    vectors: &[],
};
pub(super) const AREA: Kind = Kind {
    key: "area_loads",
    ids: "nodes",
    numbers: &[],
    vectors: &[("force_per_area", true), ("span", false)],
};

impl Kind {
    fn keys(&self) -> Vec<&'static str> {
        let fields = self.numbers.iter().chain(self.vectors).map(|f| f.0);
        std::iter::once(self.ids).chain(fields).collect()
    }
}

fn missing(pointer: &str) -> Failure {
    Failure::validation(Some(pointer.to_string()), "A required field is missing.")
}

pub(super) fn parse(
    kind: &Kind,
    items: Option<&Vec<Toml>>,
    parent: &str,
    known: &BTreeSet<u64>,
) -> Result<Vec<Json>, Failure> {
    let mut loads = Vec::new();
    for (index, item) in items.into_iter().flatten().enumerate() {
        let pointer = format!("{parent}/{}/{index}", kind.key);
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &kind.keys(), &pointer)?;
        let mut load = json!({kind.ids: id_list(table.get(kind.ids), &pointer, known)?});
        for &(key, required) in kind.numbers {
            if required || table.contains_key(key) {
                load[key] = json_scalar(required_scalar(table, key, &pointer)?)?;
            }
        }
        for &(key, required) in kind.vectors {
            match table.get(key) {
                Some(value) => load[key] = expect_vec3(value, &pointer)?,
                None if required => return Err(missing(&pointer)),
                None => {}
            }
        }
        loads.push(load);
    }
    Ok(loads)
}

pub(super) fn write(
    out: &mut Out,
    kind: &Kind,
    items: &[Json],
    parent: &str,
    known: &BTreeSet<u64>,
) -> Result<(), Failure> {
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("{parent}/{}/{index}", kind.key);
        let load = as_object(item, &pointer)?;
        reject_json_keys(load, &kind.keys(), &pointer)?;
        let ids = load.get(kind.ids).ok_or_else(|| missing(&pointer))?;
        out.header(&format!("[[cases.{}]]", kind.key));
        out.entry(
            kind.ids,
            &format_id_list(&json_id_list(ids, &pointer, known)?),
        );
        for &(key, required) in kind.numbers {
            match load.get(key) {
                Some(value) => out.entry(key, &format_f64(json_f64(value)?)?),
                None if required => return Err(missing(&pointer)),
                None => {}
            }
        }
        for &(key, required) in kind.vectors {
            match load.get(key) {
                Some(value) => out.entry(key, &format_vec3_text(json_vec3(value, &pointer)?)?),
                None if required => return Err(missing(&pointer)),
                None => {}
            }
        }
    }
    Ok(())
}
