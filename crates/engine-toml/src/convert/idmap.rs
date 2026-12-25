// SPDX-License-Identifier: AGPL-3.0-only

//! Names of nodes, members, and springs, which engine JSON does not carry.

use super::*;

pub(super) fn take_alias(
    table: &toml::Table,
    pointer: &str,
    seen: &mut BTreeSet<String>,
) -> Result<(), Failure> {
    let Some(value) = table.get("name") else {
        return Ok(());
    };
    let name = expect_text(value, pointer)?;
    if seen.insert(name) {
        Ok(())
    } else {
        Err(Failure::validation(
            Some(pointer.to_string()),
            "An identifier is duplicated.",
        ))
    }
}

#[derive(Clone, Copy)]
pub(super) enum AliasKind {
    Node,
    Member,
    Spring,
}

#[derive(Default)]
pub(super) struct AliasMap {
    pub(super) nodes: BTreeMap<u64, String>,
    pub(super) members: BTreeMap<u64, String>,
    pub(super) springs: BTreeMap<u64, String>,
}

impl AliasMap {
    pub(super) fn of(&self, kind: AliasKind) -> &BTreeMap<u64, String> {
        match kind {
            AliasKind::Node => &self.nodes,
            AliasKind::Member => &self.members,
            AliasKind::Spring => &self.springs,
        }
    }

    pub(super) fn get(&self, kind: AliasKind, id: u64) -> Option<&str> {
        self.of(kind).get(&id).map(String::as_str)
    }

    pub(super) fn covers(&self, kind: AliasKind, ids: &BTreeSet<u64>) -> Result<(), Failure> {
        let pointer = match kind {
            AliasKind::Node => "/model/nodes",
            AliasKind::Member => "/model/members",
            AliasKind::Spring => "/model/springs",
        };
        if self.of(kind).keys().any(|id| !ids.contains(id)) {
            Err(Failure::validation(
                Some(pointer.to_string()),
                "A reference does not exist.",
            ))
        } else {
            Ok(())
        }
    }
}

pub(super) fn parse_idmap(text: &str) -> Result<AliasMap, Failure> {
    ensure_len(text.len())?;
    let value = match parse_json(text) {
        Ok(value) => value,
        Err(failure) if failure.code == "CLI-E-DOCUMENT" => {
            return Err(Failure::document("The identity map is invalid."));
        }
        Err(failure) => return Err(failure),
    };
    reject_null(&value)?;
    let root = as_object(&value, "")?;
    reject_json_keys(root, &["format", "nodes", "members", "springs"], "")?;
    match root.get("format").and_then(Json::as_str) {
        Some("idmap/1") => {}
        Some(_) => return Err(Failure::unsupported("The format version is not supported.")),
        None => {
            return Err(Failure::validation(
                Some(String::new()),
                "The format field is missing.",
            ))
        }
    }
    Ok(AliasMap {
        nodes: idmap_entries(root, "nodes")?,
        members: idmap_entries(root, "members")?,
        springs: idmap_entries(root, "springs")?,
    })
}

fn idmap_entries(
    root: &serde_json::Map<String, Json>,
    key: &str,
) -> Result<BTreeMap<u64, String>, Failure> {
    let pointer = format!("/{key}");
    let items = match root.get(key) {
        Some(Json::Array(items)) => items,
        Some(_) => {
            return Err(Failure::validation(
                Some(pointer),
                "A collection has the wrong shape.",
            ))
        }
        None => {
            return Err(Failure::validation(
                Some(pointer),
                "A required field is missing.",
            ))
        }
    };
    let mut by_id = BTreeMap::new();
    let mut names = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("/{key}/{index}");
        let object = as_object(item, &pointer)?;
        reject_json_keys(object, &["name", "id"], &pointer)?;
        let name = json_text_field(object, "name", &pointer)?;
        let id = json_u32_field(object, "id", &pointer)?;
        if !names.insert(name.clone()) || by_id.insert(id, name).is_some() {
            return Err(Failure::validation(
                Some(pointer),
                "An identifier is duplicated.",
            ));
        }
    }
    Ok(by_id)
}
