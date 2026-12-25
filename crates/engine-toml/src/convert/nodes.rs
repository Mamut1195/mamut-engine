// SPDX-License-Identifier: AGPL-3.0-only

//! Nodes and what stands on them: supports, masses, prescribed displacements, and diaphragms.

use super::*;

pub(super) struct Defaults {
    pub(super) dim: Option<String>,
    pub(super) dofs: Option<Vec<String>>,
}

pub(super) fn parse_defaults(table: &toml::Table) -> Result<Defaults, Failure> {
    let Some(value) = table.get("defaults") else {
        return Ok(Defaults {
            dim: None,
            dofs: None,
        });
    };
    let defaults = as_table(value, "/defaults")?;
    reject_toml_keys(defaults, &["dim", "dofs"], "/defaults")?;
    let dim = match defaults.get("dim") {
        None => None,
        Some(value) => Some(expect_dim(value, "/defaults")?),
    };
    let dofs = match defaults.get("dofs") {
        None => None,
        Some(value) => Some(expect_dofs(value, "/defaults")?),
    };
    Ok(Defaults { dim, dofs })
}

pub(super) struct NodeRec {
    pub(super) id: u64,
    pub(super) dim: String,
    pub(super) body: Json,
}

pub(super) fn parse_nodes(
    items: Option<&Vec<Toml>>,
    defaults: &Defaults,
) -> Result<Vec<NodeRec>, Failure> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    if items.len() > MAX_NODES {
        return Err(Failure::validation(
            Some("/nodes".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let mut nodes = Vec::with_capacity(items.len());
    let mut seen = BTreeMap::new();
    let mut names = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/nodes/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(
            table,
            &["id", "name", "x", "y", "z", "dim", "dofs"],
            &pointer,
        )?;
        let id = required_u32(table, "id", &pointer)?;
        if seen.insert(id, index).is_some() {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        take_alias(table, &pointer, &mut names)?;
        let x = json_scalar(required_scalar(table, "x", &pointer)?)?;
        let y = json_scalar(required_scalar(table, "y", &pointer)?)?;
        let z_scalar = match table.get("z") {
            Some(value) => expect_scalar(value, &pointer)?,
            None => Scalar::Int(0),
        };
        let dim = match table.get("dim") {
            Some(value) => expect_dim(value, &pointer)?,
            None => defaults.dim.clone().ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
        };
        if dim == "D2" && scalar_f64(z_scalar) != 0.0 {
            return Err(Failure::validation(
                Some(pointer),
                "A D2 node requires z = 0.",
            ));
        }
        let dofs = match table.get("dofs") {
            Some(value) => expect_dofs(value, &pointer)?,
            None => defaults.dofs.clone().ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
        };
        let z = json_scalar(z_scalar)?;
        let body = json!({
            "id": id,
            "dim": &dim,
            "coordinates": [x, y, z],
            "dofs": dofs,
        });
        nodes.push(NodeRec { id, dim, body });
    }
    nodes.sort_by_cached_key(|node| order::natural_key(node.id.to_string().as_bytes()));
    Ok(nodes)
}

pub(super) struct SupportRec {
    pub(super) id: String,
    pub(super) body: Json,
}

pub(super) fn parse_supports(
    items: Option<&Vec<Toml>>,
    nodes: &[NodeRec],
) -> Result<Vec<SupportRec>, Failure> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    let node_ids: BTreeSet<u64> = nodes.iter().map(|node| node.id).collect();
    let mut supports = Vec::with_capacity(items.len());
    let mut seen: BTreeMap<String, (usize, bool)> = BTreeMap::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/supports/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &["id", "node", "restrained", "type"], &pointer)?;
        let node = required_u32(table, "node", &pointer)?;
        if !node_ids.contains(&node) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let restrained = match (table.get("restrained"), table.get("type")) {
            (Some(value), None) => expect_dofs(value, &pointer)?,
            (None, Some(_)) => {
                return Err(Failure::validation(
                    Some(pointer),
                    "Support type expansion is not decided.",
                ))
            }
            _ => {
                return Err(Failure::validation(
                    Some(pointer),
                    "A support needs exactly one restraint form.",
                ))
            }
        };
        let (id, written) = match table.get("id") {
            None => (format!("N{node}"), false),
            Some(value) => (expect_text(value, &pointer)?, true),
        };
        if let Some((previous, previous_written)) = seen.get(&id) {
            let at = if *previous_written { *previous } else { index };
            let cause = if written && *previous_written {
                "An identifier is duplicated."
            } else {
                "Support identifiers collide."
            };
            return Err(Failure::validation(Some(format!("/supports/{at}")), cause));
        }
        seen.insert(id.clone(), (index, written));
        let body = json!({"id": &id, "node": node, "restrained": restrained});
        supports.push(SupportRec { id, body });
    }
    supports.sort_by_cached_key(|support| order::natural_key(support.id.as_bytes()));
    Ok(supports)
}

pub(super) struct MassRec {
    pub(super) id: String,
    pub(super) body: Json,
}

pub(super) fn parse_masses(
    items: Option<&Vec<Toml>>,
    nodes: &[NodeRec],
) -> Result<Vec<MassRec>, Failure> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    let node_ids = node_id_set(nodes);
    let mut masses = Vec::with_capacity(items.len());
    let mut seen = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/masses/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(
            table,
            &["id", "node", "Ux", "Uy", "Uz", "Rx", "Ry", "Rz"],
            &pointer,
        )?;
        let id = required_text(table, "id", &pointer)?;
        if !seen.insert(id.clone()) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let node = required_u32(table, "node", &pointer)?;
        if !node_ids.contains(&node) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let values = toml_components(table, &MASS_PAIRS, &pointer)?;
        let body = json!({"id": id.clone(), "node": node, "values": values});
        masses.push(MassRec { id, body });
    }
    masses.sort_by_cached_key(|mass| order::natural_key(mass.id.as_bytes()));
    Ok(masses)
}

const MASS_PAIRS: [(&str, &str); 6] = [
    ("Ux", "Ux"),
    ("Uy", "Uy"),
    ("Uz", "Uz"),
    ("Rx", "Rx"),
    ("Ry", "Ry"),
    ("Rz", "Rz"),
];

pub(super) fn parse_prescribed(
    items: Option<&Vec<Toml>>,
    nodes: &[NodeRec],
) -> Result<Vec<Json>, Failure> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    let node_ids = node_id_set(nodes);
    let mut prescribed = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/prescribed/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &["node", "dof", "value"], &pointer)?;
        let node = required_u32(table, "node", &pointer)?;
        if !node_ids.contains(&node) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let dof = required_dof(table, "dof", &pointer)?;
        let value = json_scalar(required_scalar(table, "value", &pointer)?)?;
        prescribed.push(json!({"node": node, "dof": dof, "value": value}));
    }
    Ok(prescribed)
}

pub(super) fn parse_diaphragms(
    items: Option<&Vec<Toml>>,
    nodes: &[NodeRec],
) -> Result<Vec<Json>, Failure> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    let node_ids = node_id_set(nodes);
    let mut diaphragms = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/diaphragms/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &["master", "slaves"], &pointer)?;
        let master = required_u32(table, "master", &pointer)?;
        if !node_ids.contains(&master) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let slaves = id_list(table.get("slaves"), &pointer, &node_ids)?;
        diaphragms.push(json!({"master": master, "slaves": slaves}));
    }
    Ok(diaphragms)
}

pub(super) fn node_id_set(nodes: &[NodeRec]) -> BTreeSet<u64> {
    nodes.iter().map(|node| node.id).collect()
}

pub(super) fn write_nodes(out: &mut Out, items: &[Json]) -> Result<(), Failure> {
    let nodes = sorted_objects(items, "/model/nodes", |object, pointer| {
        Ok(order::natural_key(json_u32_id(object, pointer)?.as_bytes()))
    })?;
    if nodes.len() > MAX_NODES {
        return Err(Failure::validation(
            Some("/model/nodes".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let mut seen = BTreeSet::new();
    for (index, node) in nodes.iter().enumerate() {
        let pointer = format!("/model/nodes/{index}");
        reject_json_keys(node, &["id", "dim", "coordinates", "dofs"], &pointer)?;
        let id = json_u32_field(node, "id", &pointer)?;
        if !seen.insert(id) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let dim = json_dim(node, &pointer)?;
        let coordinates = json_vec3(
            node.get("coordinates").ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
            &pointer,
        )?;
        if dim == "D2" && coordinates[2] != 0.0 {
            return Err(Failure::validation(
                Some(pointer),
                "A D2 node requires z = 0.",
            ));
        }
        let dofs = json_dofs(
            node.get("dofs").ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
            &pointer,
        )?;
        out.header("[[nodes]]");
        out.named_id(AliasKind::Node, id);
        out.entry("x", &format_f64(coordinates[0])?);
        out.entry("y", &format_f64(coordinates[1])?);
        out.entry("z", &format_f64(coordinates[2])?);
        out.entry("dim", &quoted(&dim));
        out.entry("dofs", &quoted_array(&dofs));
    }
    out.aliases.covers(AliasKind::Node, &seen)?;
    Ok(())
}

pub(super) fn write_supports(out: &mut Out, items: &[Json], nodes: &[Json]) -> Result<(), Failure> {
    let node_ids = node_dims(nodes)?;
    let supports = sorted_objects(items, "/model/supports", |object, pointer| {
        Ok(order::natural_key(
            json_text_field(object, "id", pointer)?.as_bytes(),
        ))
    })?;
    let mut seen = BTreeSet::new();
    for (index, support) in supports.iter().enumerate() {
        let pointer = format!("/model/supports/{index}");
        reject_json_keys(support, &["id", "node", "restrained"], &pointer)?;
        let id = json_text_field(support, "id", &pointer)?;
        if !seen.insert(id.clone()) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let node = json_u32_field(support, "node", &pointer)?;
        if !node_ids.contains_key(&node) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let dofs = json_dofs(
            support.get("restrained").ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
            &pointer,
        )?;
        out.header("[[supports]]");
        out.entry("id", &quoted(&id));
        out.entry("node", &node.to_string());
        out.entry("restrained", &quoted_array(&dofs));
    }
    Ok(())
}

pub(super) fn write_masses(out: &mut Out, items: &[Json], nodes: &[Json]) -> Result<(), Failure> {
    let node_ids = node_dims(nodes)?;
    let masses = sorted_objects(items, "/model/masses", |object, pointer| {
        Ok(order::natural_key(
            json_text_field(object, "id", pointer)?.as_bytes(),
        ))
    })?;
    let mut seen = BTreeSet::new();
    for (index, mass) in masses.iter().enumerate() {
        let pointer = format!("/model/masses/{index}");
        reject_json_keys(mass, &["id", "node", "values"], &pointer)?;
        let id = json_text_field(mass, "id", &pointer)?;
        if !seen.insert(id.clone()) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let node = json_u32_field(mass, "node", &pointer)?;
        if !node_ids.contains_key(&node) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let values = json_components(
            mass.get("values").ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
            &pointer,
        )?;
        out.header("[[masses]]");
        out.entry("id", &quoted(&id));
        out.entry("node", &node.to_string());
        for (dof, value) in values {
            out.entry(&dof, &format_f64(value)?);
        }
    }
    Ok(())
}

pub(super) fn write_prescribed(
    out: &mut Out,
    items: &[Json],
    nodes: &[Json],
) -> Result<(), Failure> {
    let node_ids = node_dims(nodes)?;
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/model/prescribed/{index}");
        let record = as_object(item, &pointer)?;
        reject_json_keys(record, &["node", "dof", "value"], &pointer)?;
        let node = json_u32_field(record, "node", &pointer)?;
        if !node_ids.contains_key(&node) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let dof = json_one_dof(
            record.get("dof").ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
            &pointer,
        )?;
        let value = json_f64(record.get("value").ok_or_else(|| {
            Failure::validation(Some(pointer.clone()), "A required field is missing.")
        })?)?;
        out.header("[[prescribed]]");
        out.entry("node", &node.to_string());
        out.entry("dof", &quoted(&dof));
        out.entry("value", &format_f64(value)?);
    }
    Ok(())
}

pub(super) fn write_diaphragms(
    out: &mut Out,
    items: &[Json],
    nodes: &[Json],
) -> Result<(), Failure> {
    let node_ids: BTreeSet<_> = node_dims(nodes)?.into_keys().collect();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/model/diaphragms/{index}");
        let record = as_object(item, &pointer)?;
        reject_json_keys(record, &["master", "slaves"], &pointer)?;
        let master = json_u32_field(record, "master", &pointer)?;
        if !node_ids.contains(&master) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let slaves = json_id_list(
            record.get("slaves").ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
            &pointer,
            &node_ids,
        )?;
        out.header("[[diaphragms]]");
        out.entry("master", &master.to_string());
        out.entry("slaves", &format_id_list(&slaves));
    }
    Ok(())
}

pub(super) fn node_dims(nodes: &[Json]) -> Result<BTreeMap<u64, String>, Failure> {
    let mut dims = BTreeMap::new();
    for (index, node) in nodes.iter().enumerate() {
        let pointer = format!("/model/nodes/{index}");
        let node = as_object(node, &pointer)?;
        let id = json_u32_field(node, "id", &pointer)?;
        let dim = json_dim(node, &pointer)?;
        if dims.insert(id, dim).is_some() {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
    }
    Ok(dims)
}
