// SPDX-License-Identifier: AGPL-3.0-only

//! Springs between two nodes, or from a node to the ground.

use super::*;

pub(super) struct SpringRec {
    pub(super) id: u64,
    pub(super) body: Json,
}

pub(super) fn parse_springs(
    items: Option<&Vec<Toml>>,
    nodes: &[NodeRec],
    members: &[MemberRec],
    nonlinear: bool,
    laws: &BTreeSet<String>,
) -> Result<Vec<SpringRec>, Failure> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    if members.len() + items.len() > MAX_MEMBERS {
        return Err(Failure::validation(
            Some("/springs".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let node_ids = node_id_set(nodes);
    let mut seen: BTreeSet<u64> = members.iter().map(|member| member.id).collect();
    let mut names = BTreeSet::new();
    let mut springs = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/springs/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(
            table,
            &[
                "id",
                "name",
                "nodes",
                "kind",
                "dof",
                "k",
                "law",
                "direction",
                "rotation",
            ],
            &pointer,
        )?;
        let id = required_u32(table, "id", &pointer)?;
        if !seen.insert(id) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        take_alias(table, &pointer, &mut names)?;
        let endpoints = spring_nodes(table, &pointer, &node_ids)?;
        let kind = spring_kind(table, &pointer)?;
        let dof = required_dof(table, "dof", &pointer)?;
        let (direction, rotation) = spring_axes(table, &pointer)?;
        let mut body = json!({
            "id": id,
            "nodes": endpoints,
            "kind": kind,
            "dof": dof,
        });
        if kind == "spring.linear" {
            if table.contains_key("law") {
                return Err(Failure::validation(
                    Some(pointer),
                    "A linear spring forbids a law.",
                ));
            }
            let k = match table.get("k") {
                Some(value) => nonnegative(value, &pointer)?,
                None => {
                    return Err(Failure::validation(
                        Some(pointer),
                        "A required field is missing.",
                    ))
                }
            };
            body["k"] = k;
        } else if !nonlinear {
            return Err(Failure::validation(
                Some(pointer),
                "A nonlinear spring requires nonlinearStatic.",
            ));
        } else if table.contains_key("k") {
            return Err(Failure::validation(
                Some(pointer),
                "A nonlinear spring forbids a stiffness.",
            ));
        } else {
            let law = match table.get("law") {
                Some(value) => expect_text(value, &pointer)?,
                None => {
                    return Err(Failure::validation(
                        Some(pointer),
                        "A required field is missing.",
                    ))
                }
            };
            if !laws.contains(&law) {
                return Err(Failure::validation(
                    Some(pointer),
                    "A reference does not exist.",
                ));
            }
            body["law"] = json!(law);
        }
        if let Some(direction) = direction {
            body["direction"] = direction;
        }
        if let Some(rotation) = rotation {
            body["rotation"] = rotation;
        }
        springs.push(SpringRec { id, body });
    }
    springs.sort_by_cached_key(|spring| order::natural_key(spring.id.to_string().as_bytes()));
    Ok(springs)
}

fn spring_kind(table: &toml::Table, pointer: &str) -> Result<String, Failure> {
    match table.get("kind") {
        Some(Toml::String(value)) if value == "spring.linear" || value == "spring.nonlinear" => {
            Ok(value.clone())
        }
        Some(Toml::String(_)) => Err(Failure::validation(
            Some(pointer.to_string()),
            "A spring kind is not allowed.",
        )),
        Some(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        )),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        )),
    }
}

fn spring_nodes(
    table: &toml::Table,
    pointer: &str,
    node_ids: &BTreeSet<u64>,
) -> Result<Vec<u64>, Failure> {
    let Some(value) = table.get("nodes") else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        ));
    };
    let Toml::Array(items) = value else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    };
    if items.len() != 1 && items.len() != 2 {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A spring needs one or two distinct nodes.",
        ));
    }
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let id = expect_u32(item, pointer)?;
        if !node_ids.contains(&id) {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A reference does not exist.",
            ));
        }
        ids.push(id);
    }
    if ids.len() == 2 && ids[0] == ids[1] {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A spring needs one or two distinct nodes.",
        ));
    }
    Ok(ids)
}

fn spring_axes(
    table: &toml::Table,
    pointer: &str,
) -> Result<(Option<Json>, Option<Json>), Failure> {
    let direction = match table.get("direction") {
        None => None,
        Some(value) => Some(expect_vec3(value, pointer)?),
    };
    let rotation = match table.get("rotation") {
        None => None,
        Some(value) => Some(expect_rotation(value, pointer)?),
    };
    if direction.is_some() && rotation.is_some() {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "Direction and rotation are mutually exclusive.",
        ));
    }
    Ok((direction, rotation))
}

fn expect_rotation(value: &Toml, pointer: &str) -> Result<Json, Failure> {
    let Toml::Array(rows) = value else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    };
    if rows.len() != 3 {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    }
    let mut matrix = Vec::with_capacity(3);
    for row in rows {
        matrix.push(expect_vec3(row, pointer)?);
    }
    Ok(Json::Array(matrix))
}

pub(super) fn optional_vec3(
    table: &toml::Table,
    key: &str,
    pointer: &str,
) -> Result<Json, Failure> {
    match table.get(key) {
        None => Ok(json!([0, 0, 0])),
        Some(value) => expect_vec3(value, pointer),
    }
}

pub(super) fn write_springs(
    out: &mut Out,
    items: &[Json],
    nodes: &[Json],
    members: &[Json],
    nonlinear: bool,
    laws: &[Json],
) -> Result<(), Failure> {
    if members.len() + items.len() > MAX_MEMBERS {
        return Err(Failure::validation(
            Some("/model/springs".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let node_ids = node_dims(nodes)?;
    let mut seen = ids_at(members, "/model/members")?;
    let mut spring_ids = BTreeSet::new();
    let law_names = if nonlinear {
        law_records(laws)?
            .into_iter()
            .map(|law| law.name)
            .collect::<BTreeSet<_>>()
    } else {
        BTreeSet::new()
    };
    let springs = sorted_objects(items, "/model/springs", |object, pointer| {
        Ok(order::natural_key(json_u32_id(object, pointer)?.as_bytes()))
    })?;
    for (index, spring) in springs.iter().enumerate() {
        let pointer = format!("/model/springs/{index}");
        reject_json_keys(
            spring,
            &[
                "id",
                "nodes",
                "kind",
                "dof",
                "k",
                "law",
                "direction",
                "rotation",
            ],
            &pointer,
        )?;
        let id = json_u32_field(spring, "id", &pointer)?;
        if !seen.insert(id) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        spring_ids.insert(id);
        let endpoints = json_spring_nodes(spring, &pointer, &node_ids)?;
        let kind = json_spring_kind(spring, &pointer)?;
        let dof = json_one_dof(
            spring.get("dof").ok_or_else(|| {
                Failure::validation(Some(pointer.clone()), "A required field is missing.")
            })?,
            &pointer,
        )?;
        let direction = optional_json_vec3(spring, "direction", &pointer)?;
        let rotation = optional_json_rotation(spring, "rotation", &pointer)?;
        if direction.is_some() && rotation.is_some() {
            return Err(Failure::validation(
                Some(pointer),
                "Direction and rotation are mutually exclusive.",
            ));
        }
        let nonlinear_law = if kind == "spring.nonlinear" {
            if !nonlinear {
                return Err(Failure::validation(
                    Some(pointer.clone()),
                    "A nonlinear spring requires nonlinearStatic.",
                ));
            }
            if spring.contains_key("k") {
                return Err(Failure::validation(
                    Some(pointer.clone()),
                    "A nonlinear spring forbids a stiffness.",
                ));
            }
            let law = json_text_field(spring, "law", &pointer)?;
            if !law_names.contains(&law) {
                return Err(Failure::validation(
                    Some(pointer.clone()),
                    "A reference does not exist.",
                ));
            }
            Some(law)
        } else {
            if spring.contains_key("law") {
                return Err(Failure::validation(
                    Some(pointer.clone()),
                    "A linear spring forbids a law.",
                ));
            }
            None
        };
        let k = if nonlinear_law.is_none() {
            Some(match spring.get("k") {
                Some(value) => json_nonnegative(value, &pointer)?,
                None => {
                    return Err(Failure::validation(
                        Some(pointer),
                        "A required field is missing.",
                    ))
                }
            })
        } else {
            None
        };
        out.header("[[springs]]");
        out.named_id(AliasKind::Spring, id);
        out.entry("nodes", &format_id_list(&endpoints));
        out.entry("kind", &quoted(&kind));
        out.entry("dof", &quoted(&dof));
        if let Some(k) = k {
            out.entry("k", &format_f64(k)?);
        }
        if let Some(law) = nonlinear_law {
            out.entry("law", &quoted(&law));
        }
        if let Some(direction) = direction {
            out.entry("direction", &format_vec3_text(direction)?);
        }
        if let Some(rotation) = rotation {
            out.entry("rotation", &format_rotation(rotation)?);
        }
    }
    out.aliases.covers(AliasKind::Spring, &spring_ids)?;
    Ok(())
}

pub(super) fn json_one_dof(value: &Json, pointer: &str) -> Result<String, Failure> {
    match value.as_str() {
        Some(name) if DOFS.contains(&name) => Ok(name.to_string()),
        _ => Err(Failure::validation(
            Some(pointer.to_string()),
            "A degree of freedom is not recognized.",
        )),
    }
}

fn json_spring_kind(
    object: &serde_json::Map<String, Json>,
    pointer: &str,
) -> Result<String, Failure> {
    match object.get("kind") {
        Some(Json::String(value)) if value == "spring.linear" || value == "spring.nonlinear" => {
            Ok(value.clone())
        }
        Some(Json::String(_)) => Err(Failure::validation(
            Some(pointer.to_string()),
            "A spring kind is not allowed.",
        )),
        Some(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        )),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        )),
    }
}

fn json_spring_nodes(
    object: &serde_json::Map<String, Json>,
    pointer: &str,
    node_ids: &BTreeMap<u64, String>,
) -> Result<Vec<u64>, Failure> {
    let Some(value) = object.get("nodes") else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        ));
    };
    let ids = json_id_list(value, pointer, &node_ids.keys().copied().collect())?;
    if (ids.len() != 1 && ids.len() != 2) || (ids.len() == 2 && ids[0] == ids[1]) {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A spring needs one or two distinct nodes.",
        ));
    }
    Ok(ids)
}

pub(super) fn optional_json_vec3(
    object: &serde_json::Map<String, Json>,
    key: &str,
    pointer: &str,
) -> Result<Option<[f64; 3]>, Failure> {
    match object.get(key) {
        None => Ok(None),
        Some(value) => Ok(Some(json_vec3(value, pointer)?)),
    }
}

fn optional_json_rotation(
    object: &serde_json::Map<String, Json>,
    key: &str,
    pointer: &str,
) -> Result<Option<[[f64; 3]; 3]>, Failure> {
    let Some(value) = object.get(key) else {
        return Ok(None);
    };
    let Some(rows) = value.as_array() else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    };
    if rows.len() != 3 {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    }
    Ok(Some([
        json_vec3(&rows[0], pointer)?,
        json_vec3(&rows[1], pointer)?,
        json_vec3(&rows[2], pointer)?,
    ]))
}

pub(super) fn is_zero_vec(vector: [f64; 3]) -> bool {
    vector.iter().all(|item| *item == 0.0)
}

fn format_rotation(matrix: [[f64; 3]; 3]) -> Result<String, Failure> {
    Ok(format!(
        "[{}, {}, {}]",
        format_vec3_text(matrix[0])?,
        format_vec3_text(matrix[1])?,
        format_vec3_text(matrix[2])?,
    ))
}
