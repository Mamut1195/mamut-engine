// SPDX-License-Identifier: AGPL-3.0-only

//! Members between two nodes.

use super::*;

/// Members without a law of their own: those of their section act.
const FIBER_KINDS: [&str; 2] = ["frame2d.fiber", "frame3d.fiber"];

pub(super) struct MemberRec {
    pub(super) id: u64,
    pub(super) body: Json,
}

pub(super) fn parse_members(
    items: Option<&Vec<Toml>>,
    nodes: &[NodeRec],
    sections: &[Named],
    laws: &[Named],
) -> Result<Vec<MemberRec>, Failure> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    if items.len() > MAX_MEMBERS {
        return Err(Failure::validation(
            Some("/members".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let dims: BTreeMap<u64, &str> = nodes
        .iter()
        .map(|node| (node.id, node.dim.as_str()))
        .collect();
    let section_names: BTreeMap<&str, &BTreeSet<String>> = sections
        .iter()
        .map(|section| (section.name.as_str(), &section.names))
        .collect();
    let law_names: BTreeMap<&str, &BTreeSet<String>> = laws
        .iter()
        .map(|law| (law.name.as_str(), &law.names))
        .collect();
    let mut members = Vec::with_capacity(items.len());
    let mut seen = BTreeSet::new();
    let mut names = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/members/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(
            table,
            &[
                "id",
                "name",
                "from",
                "to",
                "section",
                "law",
                "element",
                "orientation",
                "release_i",
                "release_j",
                "winkler",
                "spring_i",
                "spring_j",
                "offset_i",
                "offset_j",
                "hinge_i",
                "hinge_j",
                "load_point",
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
        let from = required_u32(table, "from", &pointer)?;
        let to = required_u32(table, "to", &pointer)?;
        let section = required_text(table, "section", &pointer)?;
        // The laws of a fiber member are in its section.
        let fiber = matches!(table.get("element"), Some(Toml::String(kind)) if FIBER_KINDS.contains(&kind.as_str()));
        let law = if fiber && !table.contains_key("law") {
            String::new()
        } else {
            required_text(table, "law", &pointer)?
        };
        if !dims.contains_key(&from) || !dims.contains_key(&to) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let Some(properties) = section_names.get(section.as_str()) else {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        };
        let parameters = law_names.get(law.as_str());
        if parameters.is_none() && !law.is_empty() {
            return Err(Failure::validation(
                Some(pointer.clone()),
                "A reference does not exist.",
            ));
        }
        if parameters.is_some_and(|p| properties.intersection(p).next().is_some()) {
            return Err(Failure::validation(
                Some("/laws".to_string()),
                "A section property collides with a law parameter.",
            ));
        }
        let element = match table.get("element") {
            None => None,
            Some(Toml::String(value)) => Some(value.clone()),
            Some(_) => {
                return Err(Failure::validation(
                    Some(pointer),
                    "A value has the wrong type.",
                ))
            }
        };
        let orientation = match table.get("orientation") {
            None => None,
            Some(value) => Some(expect_vec3(value, &pointer)?),
        };
        let release_i = match table.get("release_i") {
            None => None,
            Some(value) => Some(expect_release(value, &pointer)?),
        };
        let release_j = match table.get("release_j") {
            None => None,
            Some(value) => Some(expect_release(value, &pointer)?),
        };
        let winkler = match table.get("winkler") {
            None => None,
            Some(value) => {
                let from_dim = dims[&from];
                let to_dim = dims[&to];
                if from_dim != to_dim {
                    return Err(Failure::validation(
                        Some(pointer),
                        "The member nodes do not share a dimension.",
                    ));
                }
                Some(expect_winkler(value, from_dim, &pointer)?)
            }
        };
        let mut body = json!({
            "id": id,
            "nodes": [from, to],
            "section": section,
            "law": law,
        });
        if let Some(element) = element {
            body["element"] = json!(element);
        }
        if let Some(orientation) = orientation {
            body["orientation"] = orientation;
        }
        if let Some(release_i) = release_i {
            body["release_i"] = release_i;
        }
        if let Some(release_j) = release_j {
            body["release_j"] = release_j;
        }
        if let Some(winkler) = winkler {
            body["winkler"] = winkler;
        }
        for key in ["spring_i", "spring_j"] {
            if let Some(value) = table.get(key) {
                body[key] = expect_springs(value, &pointer)?;
            }
        }
        for key in ["offset_i", "offset_j"] {
            if let Some(value) = table.get(key) {
                body[key] = expect_vec3(value, &pointer)?;
            }
        }
        for key in ["hinge_i", "hinge_j"] {
            if table.contains_key(key) {
                body[key] = json!(required_text(table, key, &pointer)?);
            }
        }
        if let Some(value) = table.get("load_point") {
            let items = value.as_array().into_iter().flatten();
            let items = items.map(|v| json_scalar(expect_scalar(v, &pointer)?));
            let point = Json::Array(items.collect::<Result<_, _>>()?);
            json_pair(&point, &pointer)?;
            body["load_point"] = point;
        }
        members.push(MemberRec { id, body });
    }
    members.sort_by_cached_key(|member| order::natural_key(member.id.to_string().as_bytes()));
    Ok(members)
}

fn expect_release(value: &Toml, pointer: &str) -> Result<Json, Failure> {
    match value {
        Toml::Boolean(value) => Ok(json!(value)),
        Toml::Array(items)
            if items.len() == 3 && items.iter().all(|item| matches!(item, Toml::Boolean(_))) =>
        {
            Ok(Json::Array(
                items
                    .iter()
                    .map(|item| json!(matches!(item, Toml::Boolean(true))))
                    .collect(),
            ))
        }
        _ => Err(Failure::validation(
            Some(pointer.to_string()),
            "A release has the wrong shape.",
        )),
    }
}

/// Axes of an end that can have a spring.
const SPRINGS: [&str; 3] = ["t", "my", "mz"];

fn expect_springs(value: &Toml, pointer: &str) -> Result<Json, Failure> {
    let table = as_table(value, pointer)?;
    reject_toml_keys(table, &SPRINGS, pointer)?;
    let mut out = serde_json::Map::new();
    for key in SPRINGS {
        if let Some(value) = table.get(key) {
            out.insert(key.into(), nonnegative(value, pointer)?);
        }
    }
    Ok(Json::Object(out))
}

fn json_springs(value: &Json, pointer: &str) -> Result<String, Failure> {
    let table = as_object(value, pointer)?;
    reject_json_keys(table, &SPRINGS, pointer)?;
    let mut out = Vec::new();
    for key in SPRINGS {
        if let Some(value) = table.get(key) {
            out.push(format!("{key} = {}", format_f64(json_f64(value)?)?));
        }
    }
    Ok(format!("{{ {} }}", out.join(", ")))
}

fn expect_winkler(value: &Toml, dim: &str, pointer: &str) -> Result<Json, Failure> {
    let table = as_table(value, pointer)?;
    let keys: BTreeSet<&str> = table.keys().map(String::as_str).collect();
    let d2 = BTreeSet::from(["k"]);
    let d3 = BTreeSet::from(["ky", "kz"]);
    if dim == "D2" && keys == d2 {
        let k = nonnegative(table.get("k").unwrap(), pointer)?;
        return Ok(json!({"k": k}));
    }
    if dim == "D3" && keys == d3 {
        let ky = nonnegative(table.get("ky").unwrap(), pointer)?;
        let kz = nonnegative(table.get("kz").unwrap(), pointer)?;
        return Ok(json!({"ky": ky, "kz": kz}));
    }
    Err(Failure::validation(
        Some(pointer.to_string()),
        "A winkler value does not match the member dimension.",
    ))
}

pub(super) fn write_members(
    out: &mut Out,
    items: &[Json],
    nodes: &[Json],
    sections: &[Json],
    laws: &[Json],
) -> Result<(), Failure> {
    let dims = node_dims(nodes)?;
    let section_names = name_sets(sections, "properties", "/model/sections")?;
    let law_names = name_sets(laws, "parameters", "/model/laws")?;
    let members = sorted_objects(items, "/model/members", |object, pointer| {
        Ok(order::natural_key(json_u32_id(object, pointer)?.as_bytes()))
    })?;
    if members.len() > MAX_MEMBERS {
        return Err(Failure::validation(
            Some("/model/members".to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let mut seen = BTreeSet::new();
    for (index, member) in members.iter().enumerate() {
        let pointer = format!("/model/members/{index}");
        reject_json_keys(
            member,
            &[
                "id",
                "nodes",
                "section",
                "law",
                "element",
                "orientation",
                "release_i",
                "release_j",
                "winkler",
                "spring_i",
                "spring_j",
                "offset_i",
                "offset_j",
                "hinge_i",
                "hinge_j",
                "load_point",
            ],
            &pointer,
        )?;
        let id = json_u32_field(member, "id", &pointer)?;
        if !seen.insert(id) {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
        let endpoints = member_nodes(member, &pointer)?;
        let section = json_text_field(member, "section", &pointer)?;
        let kind = member.get("element").and_then(Json::as_str);
        let fiber = kind.is_some_and(|kind| FIBER_KINDS.contains(&kind));
        let law = match member.get("law").and_then(Json::as_str) {
            Some("") if fiber => String::new(),
            _ => json_text_field(member, "law", &pointer)?,
        };
        if !dims.contains_key(&endpoints[0]) || !dims.contains_key(&endpoints[1]) {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        let Some(properties) = section_names.get(section.as_str()) else {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        };
        let parameters = law_names.get(law.as_str());
        if parameters.is_none() && !law.is_empty() {
            return Err(Failure::validation(
                Some(pointer),
                "A reference does not exist.",
            ));
        }
        if parameters.is_some_and(|p| properties.intersection(p).next().is_some()) {
            return Err(Failure::validation(
                Some("/model/laws".to_string()),
                "A section property collides with a law parameter.",
            ));
        }
        out.header("[[members]]");
        out.named_id(AliasKind::Member, id);
        out.entry("from", &endpoints[0].to_string());
        out.entry("to", &endpoints[1].to_string());
        out.entry("section", &quoted(&section));
        if !law.is_empty() {
            out.entry("law", &quoted(&law));
        }
        if let Some(element) = member.get("element") {
            let Some(element) = element.as_str() else {
                return Err(Failure::validation(
                    Some(pointer),
                    "A value has the wrong type.",
                ));
            };
            out.entry("element", &quoted(element));
        }
        if let Some(orientation) = member.get("orientation") {
            let orientation = json_vec3(orientation, &pointer)?;
            out.entry(
                "orientation",
                &format!(
                    "[{}, {}, {}]",
                    format_f64(orientation[0])?,
                    format_f64(orientation[1])?,
                    format_f64(orientation[2])?,
                ),
            );
        }
        if let Some(release) = member.get("release_i") {
            out.entry("release_i", &json_release(release, &pointer)?);
        }
        if let Some(release) = member.get("release_j") {
            out.entry("release_j", &json_release(release, &pointer)?);
        }
        if let Some(winkler) = member.get("winkler") {
            let from_dim = &dims[&endpoints[0]];
            let to_dim = &dims[&endpoints[1]];
            if from_dim != to_dim {
                return Err(Failure::validation(
                    Some(pointer),
                    "The member nodes do not share a dimension.",
                ));
            }
            out.entry("winkler", &json_winkler(winkler, from_dim, &pointer)?);
        }
        for key in ["spring_i", "spring_j"] {
            if let Some(value) = member.get(key) {
                out.entry(key, &json_springs(value, &pointer)?);
            }
        }
        for key in ["offset_i", "offset_j"] {
            if let Some(value) = member.get(key) {
                out.entry(key, &format_vec3_text(json_vec3(value, &pointer)?)?);
            }
        }
        for key in ["hinge_i", "hinge_j"] {
            if member.contains_key(key) {
                out.entry(key, &quoted(&json_text_field(member, key, &pointer)?));
            }
        }
        if let Some(value) = member.get("load_point") {
            let [y, z] = json_pair(value, &pointer)?;
            let point = format!("[{}, {}]", format_f64(y)?, format_f64(z)?);
            out.entry("load_point", &point);
        }
    }
    out.aliases.covers(AliasKind::Member, &seen)?;
    Ok(())
}

fn member_nodes(
    member: &serde_json::Map<String, Json>,
    pointer: &str,
) -> Result<[u64; 2], Failure> {
    let Some(nodes) = member.get("nodes").and_then(Json::as_array) else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        ));
    };
    if nodes.len() != 2 {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    }
    Ok([json_u32(&nodes[0], pointer)?, json_u32(&nodes[1], pointer)?])
}

fn json_release(value: &Json, pointer: &str) -> Result<String, Failure> {
    match value {
        Json::Bool(value) => Ok(if *value { "true" } else { "false" }.to_string()),
        Json::Array(items) if items.len() == 3 && items.iter().all(Json::is_boolean) => {
            let text = items
                .iter()
                .map(|item| {
                    if item.as_bool() == Some(true) {
                        "true"
                    } else {
                        "false"
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            Ok(format!("[{text}]"))
        }
        _ => Err(Failure::validation(
            Some(pointer.to_string()),
            "A release has the wrong shape.",
        )),
    }
}

fn json_winkler(value: &Json, dim: &str, pointer: &str) -> Result<String, Failure> {
    let table = as_object(value, pointer)?;
    let keys: BTreeSet<&str> = table.keys().map(String::as_str).collect();
    if dim == "D2" && keys == BTreeSet::from(["k"]) {
        let k = json_f64(table.get("k").unwrap())?;
        if k < 0.0 {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A value is outside the allowed range.",
            ));
        }
        return Ok(format!("{{ k = {} }}", format_f64(k)?));
    }
    if dim == "D3" && keys == BTreeSet::from(["ky", "kz"]) {
        let ky = json_f64(table.get("ky").unwrap())?;
        let kz = json_f64(table.get("kz").unwrap())?;
        if ky < 0.0 || kz < 0.0 {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A value is outside the allowed range.",
            ));
        }
        return Ok(format!(
            "{{ ky = {}, kz = {} }}",
            format_f64(ky)?,
            format_f64(kz)?
        ));
    }
    Err(Failure::validation(
        Some(pointer.to_string()),
        "A winkler value does not match the member dimension.",
    ))
}
