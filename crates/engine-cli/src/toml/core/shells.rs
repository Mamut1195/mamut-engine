// SPDX-License-Identifier: AGPL-3.0-only

//! `[[shells]]` and `[[cases.surface_loads]]`, both ways. Shells have no `name`:
//! idmap/1 only covers nodes, members, and springs.

use super::*;

const KEYS: [&str; 5] = ["id", "nodes", "thickness", "law", "axis"];
const LOAD_KEYS: [&str; 2] = ["shell", "force_per_area"];

fn failure(pointer: &str, message: &'static str) -> Failure {
    Failure::validation(Some(pointer.to_string()), message)
}

/// Checks shared by both directions. `used` has the ids of members and springs.
struct Checks {
    nodes: BTreeSet<u64>,
    laws: BTreeSet<String>,
    used: BTreeSet<u64>,
}

impl Checks {
    fn shell(
        &mut self,
        id: u64,
        nodes: &[u64],
        thickness: f64,
        law: &str,
        pointer: &str,
    ) -> Result<(), Failure> {
        if !self.used.insert(id) {
            return Err(failure(pointer, "An identifier is duplicated."));
        }
        if !(3..=4).contains(&nodes.len())
            || nodes.iter().collect::<BTreeSet<_>>().len() != nodes.len()
        {
            return Err(failure(
                pointer,
                "A shell requires three or four distinct nodes.",
            ));
        }
        if nodes.iter().any(|node| !self.nodes.contains(node)) || !self.laws.contains(law) {
            return Err(failure(pointer, "A reference does not exist."));
        }
        if thickness <= 0.0 {
            return Err(failure(pointer, "A value is outside the allowed range."));
        }
        Ok(())
    }
}

fn check_count(total: usize, pointer: &str) -> Result<(), Failure> {
    if total > MAX_MEMBERS {
        return Err(failure(pointer, "A schema limit was exceeded."));
    }
    Ok(())
}

pub(super) struct ShellRec {
    pub id: u64,
    pub body: Json,
}

pub(super) fn parse(
    items: Option<&Vec<Toml>>,
    nodes: &[NodeRec],
    laws: &[Named],
    used: BTreeSet<u64>,
) -> Result<Vec<ShellRec>, Failure> {
    let items = items.map(Vec::as_slice).unwrap_or_default();
    check_count(used.len() + items.len(), "/shells")?;
    let mut checks = Checks {
        nodes: node_id_set(nodes),
        laws: laws.iter().map(|law| law.name.clone()).collect(),
        used,
    };
    let mut shells = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/shells/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &KEYS, &pointer)?;
        let id = required_u32(table, "id", &pointer)?;
        let nodes = id_list(table.get("nodes"), &pointer, &checks.nodes)?;
        let thickness = required_scalar(table, "thickness", &pointer)?;
        let law = required_text(table, "law", &pointer)?;
        checks.shell(id, &nodes, scalar_f64(thickness), &law, &pointer)?;
        let mut body =
            json!({"id": id, "nodes": nodes, "thickness": json_scalar(thickness)?, "law": law});
        if table.contains_key("axis") {
            body["axis"] = optional_vec3(table, "axis", &pointer)?;
        }
        shells.push(ShellRec { id, body });
    }
    shells.sort_by_key(|shell| shell.id);
    Ok(shells)
}

pub(super) fn write(
    out: &mut Out,
    items: &[Json],
    nodes: &[Json],
    laws: &[Json],
    used: BTreeSet<u64>,
) -> Result<(), Failure> {
    if items.is_empty() {
        return Ok(());
    }
    check_count(used.len() + items.len(), "/model/shells")?;
    let mut checks = Checks {
        nodes: node_dims(nodes)?.into_keys().collect(),
        laws: law_records(laws)?.into_iter().map(|law| law.name).collect(),
        used,
    };
    let shells = sorted_objects(items, "/model/shells", |object, pointer| {
        Ok(order::natural_key(json_u32_id(object, pointer)?.as_bytes()))
    })?;
    for (index, shell) in shells.iter().enumerate() {
        let pointer = format!("/model/shells/{index}");
        reject_json_keys(shell, &KEYS, &pointer)?;
        let field = |key: &str| {
            shell
                .get(key)
                .ok_or_else(|| failure(&pointer, "A required field is missing."))
        };
        let id = json_u32_field(shell, "id", &pointer)?;
        let nodes = field("nodes")?
            .as_array()
            .ok_or_else(|| failure(&pointer, "A value has the wrong type."))?
            .iter()
            .map(|node| {
                node.as_u64()
                    .ok_or_else(|| failure(&pointer, "A value has the wrong type."))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let thickness = json_f64(field("thickness")?)?;
        let law = json_text_field(shell, "law", &pointer)?;
        checks.shell(id, &nodes, thickness, &law, &pointer)?;
        out.header("[[shells]]");
        out.entry("id", &id.to_string());
        out.entry("nodes", &format_id_list(&nodes));
        out.entry("thickness", &format_f64(thickness)?);
        out.entry("law", &quoted(&law));
        if let Some(axis) = optional_json_vec3(shell, "axis", &pointer)? {
            out.entry("axis", &format_vec3_text(axis)?);
        }
    }
    Ok(())
}

pub(super) fn parse_loads(
    items: Option<&Vec<Toml>>,
    parent: &str,
    shells: &BTreeSet<u64>,
) -> Result<Vec<Json>, Failure> {
    let items = items.map(Vec::as_slice).unwrap_or_default();
    let mut loads = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("{parent}/surface_loads/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &LOAD_KEYS, &pointer)?;
        let shell = required_u32(table, "shell", &pointer)?;
        if !shells.contains(&shell) {
            return Err(failure(&pointer, "A reference does not exist."));
        }
        let Some(force) = table.get("force_per_area") else {
            return Err(failure(&pointer, "A required field is missing."));
        };
        loads.push(json!({"shell": shell, "force_per_area": expect_vec3(force, &pointer)?}));
    }
    Ok(loads)
}

pub(super) fn write_loads(
    out: &mut Out,
    items: &[Json],
    parent: &str,
    shells: &BTreeSet<u64>,
) -> Result<(), Failure> {
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("{parent}/surface_loads/{index}");
        let load = as_object(item, &pointer)?;
        reject_json_keys(load, &LOAD_KEYS, &pointer)?;
        let shell = json_u32_field(load, "shell", &pointer)?;
        if !shells.contains(&shell) {
            return Err(failure(&pointer, "A reference does not exist."));
        }
        let force = load
            .get("force_per_area")
            .ok_or_else(|| failure(&pointer, "A required field is missing."))?;
        out.header("[[cases.surface_loads]]");
        out.entry("shell", &shell.to_string());
        out.entry(
            "force_per_area",
            &format_vec3_text(json_vec3(force, &pointer)?)?,
        );
    }
    Ok(())
}
