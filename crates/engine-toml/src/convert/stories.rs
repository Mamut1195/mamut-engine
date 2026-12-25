// SPDX-License-Identifier: AGPL-3.0-only

//! `[[stories]]` and `[[groups]]`, both ways, in document order. The engine checks the
//! heights; here only the fields and the references.

use super::*;

const STORY_KEYS: [&str; 3] = ["id", "bottom", "top"];
const GROUP_KEYS: [&str; 4] = ["id", "members", "shells", "along"];

/// Ids that a group or a strip may name: members with springs, and shells.
pub(super) struct Known {
    pub members: BTreeSet<u64>,
    pub shells: BTreeSet<u64>,
}

pub(super) fn failure(pointer: &str, message: &'static str) -> Failure {
    Failure::validation(Some(pointer.to_string()), message)
}

pub(super) fn unique(seen: &mut BTreeSet<String>, id: &str, pointer: &str) -> Result<(), Failure> {
    if !seen.insert(id.to_string()) {
        return Err(failure(pointer, "An identifier is duplicated."));
    }
    Ok(())
}

pub(super) fn parse(
    stories: Option<&Vec<Toml>>,
    groups: Option<&Vec<Toml>>,
    known: &Known,
) -> Result<[Vec<Json>; 2], Failure> {
    let mut out = [vec![], vec![]];
    let mut seen = BTreeSet::new();
    for (index, item) in stories.into_iter().flatten().enumerate() {
        let pointer = format!("/stories/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &STORY_KEYS, &pointer)?;
        let id = required_text(table, "id", &pointer)?;
        unique(&mut seen, &id, &pointer)?;
        let bottom = json_scalar(required_scalar(table, "bottom", &pointer)?)?;
        let top = json_scalar(required_scalar(table, "top", &pointer)?)?;
        out[0].push(json!({"id": id, "bottom": bottom, "top": top}));
    }
    seen.clear();
    for (index, item) in groups.into_iter().flatten().enumerate() {
        let pointer = format!("/groups/{index}");
        let table = as_table(item, &pointer)?;
        reject_toml_keys(table, &GROUP_KEYS, &pointer)?;
        let id = required_text(table, "id", &pointer)?;
        unique(&mut seen, &id, &pointer)?;
        let mut group = json!({"id": id});
        for (key, known) in [("members", &known.members), ("shells", &known.shells)] {
            if table.contains_key(key) {
                group[key] = json!(id_list(table.get(key), &pointer, known)?);
            }
        }
        if let Some(along) = table.get("along") {
            group["along"] = expect_vec3(along, &pointer)?;
        }
        out[1].push(group);
    }
    Ok(out)
}

pub(super) fn write(
    out: &mut Out,
    stories: &[Json],
    groups: &[Json],
    known: &Known,
) -> Result<(), Failure> {
    let mut seen = BTreeSet::new();
    for (index, item) in stories.iter().enumerate() {
        let pointer = format!("/model/stories/{index}");
        let story = as_object(item, &pointer)?;
        reject_json_keys(story, &STORY_KEYS, &pointer)?;
        let id = json_text_field(story, "id", &pointer)?;
        unique(&mut seen, &id, &pointer)?;
        out.header("[[stories]]");
        out.entry("id", &quoted(&id));
        for key in ["bottom", "top"] {
            let value = story
                .get(key)
                .ok_or_else(|| failure(&pointer, "A required field is missing."))?;
            out.entry(key, &format_f64(json_f64(value)?)?);
        }
    }
    seen.clear();
    for (index, item) in groups.iter().enumerate() {
        let pointer = format!("/model/groups/{index}");
        let group = as_object(item, &pointer)?;
        reject_json_keys(group, &GROUP_KEYS, &pointer)?;
        let id = json_text_field(group, "id", &pointer)?;
        unique(&mut seen, &id, &pointer)?;
        out.header("[[groups]]");
        out.entry("id", &quoted(&id));
        for (key, known) in [("members", &known.members), ("shells", &known.shells)] {
            if let Some(ids) = group.get(key) {
                out.entry(key, &format_id_list(&json_id_list(ids, &pointer, known)?));
            }
        }
        if let Some(along) = group.get("along") {
            out.entry("along", &format_vec3_text(json_vec3(along, &pointer)?)?);
        }
    }
    Ok(())
}
