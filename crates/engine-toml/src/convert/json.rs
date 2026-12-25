// SPDX-License-Identifier: AGPL-3.0-only

//! Typed values of a JSON object.

use super::*;

pub(super) fn json_items<'a>(
    object: &'a serde_json::Map<String, Json>,
    key: &str,
    pointer: &str,
) -> Result<&'a [Json], Failure> {
    match object.get(key) {
        None => Ok(&[]),
        Some(Json::Array(items)) => Ok(items),
        Some(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "A collection has the wrong shape.",
        )),
    }
}

pub(super) fn sorted_objects<T: Ord>(
    items: &[Json],
    pointer: &str,
    key_of: impl Fn(&serde_json::Map<String, Json>, &str) -> Result<T, Failure>,
) -> Result<Vec<serde_json::Map<String, Json>>, Failure> {
    let mut objects = Vec::new();
    for (index, item) in items.iter().enumerate() {
        objects.push(as_object(item, &format!("{pointer}/{index}"))?.clone());
    }
    let mut keyed = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        let key = key_of(object, &format!("{pointer}/{index}"))?;
        keyed.push((key, index));
    }
    keyed.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(keyed
        .into_iter()
        .map(|(_, index)| objects[index].clone())
        .collect())
}

pub(super) fn json_u32_id(
    object: &serde_json::Map<String, Json>,
    pointer: &str,
) -> Result<String, Failure> {
    Ok(json_u32_field(object, "id", pointer)?.to_string())
}

pub(super) fn json_u32_field(
    object: &serde_json::Map<String, Json>,
    key: &str,
    pointer: &str,
) -> Result<u64, Failure> {
    match object.get(key) {
        Some(value) => json_u32(value, pointer),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        )),
    }
}

pub(super) fn json_u32(value: &Json, pointer: &str) -> Result<u64, Failure> {
    let Some(number) = value.as_number() else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "An identifier must be an integer.",
        ));
    };
    if number.is_f64() {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "An identifier must be an integer.",
        ));
    }
    match number.as_u64() {
        Some(value) if value <= u32::MAX as u64 => Ok(value),
        Some(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "An identifier is outside the integer range.",
        )),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "An identifier must be an integer.",
        )),
    }
}

pub(super) fn json_text_field(
    object: &serde_json::Map<String, Json>,
    key: &str,
    pointer: &str,
) -> Result<String, Failure> {
    match object.get(key) {
        Some(Json::String(value)) => {
            check_text_len(value, pointer)?;
            Ok(value.clone())
        }
        Some(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "An identifier must be text.",
        )),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        )),
    }
}

pub(super) fn json_dim(
    object: &serde_json::Map<String, Json>,
    pointer: &str,
) -> Result<String, Failure> {
    match object.get("dim").and_then(Json::as_str) {
        Some(value) if value == "D2" || value == "D3" => Ok(value.to_string()),
        Some(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "A dimension is not allowed.",
        )),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        )),
    }
}

pub(super) fn json_vec3(value: &Json, pointer: &str) -> Result<[f64; 3], Failure> {
    let Some(items) = value.as_array() else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    };
    if items.len() != 3 {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    }
    Ok([
        json_f64(&items[0])?,
        json_f64(&items[1])?,
        json_f64(&items[2])?,
    ])
}

pub(super) fn json_components(value: &Json, pointer: &str) -> Result<Vec<(String, f64)>, Failure> {
    let Some(items) = value.as_array() else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A collection has the wrong shape.",
        ));
    };
    let mut present = [None; 6];
    for item in items {
        let object = as_object(item, pointer)?;
        reject_json_keys(object, &["dof", "value"], pointer)?;
        let dof = match object.get("dof") {
            Some(value) => json_one_dof(value, pointer)?,
            None => {
                return Err(Failure::validation(
                    Some(pointer.to_string()),
                    "A required field is missing.",
                ))
            }
        };
        let Some(index) = DOFS.iter().position(|name| *name == dof) else {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A degree of freedom is not recognized.",
            ));
        };
        if present[index].is_some() {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A degree of freedom is repeated.",
            ));
        }
        let number = match object.get("value") {
            Some(value) => json_f64(value)?,
            None => {
                return Err(Failure::validation(
                    Some(pointer.to_string()),
                    "A required field is missing.",
                ))
            }
        };
        present[index] = Some(number);
    }
    Ok(DOFS
        .iter()
        .enumerate()
        .filter_map(|(index, dof)| present[index].map(|number| ((*dof).to_string(), number)))
        .collect())
}

pub(super) fn json_id_list(
    value: &Json,
    pointer: &str,
    known: &BTreeSet<u64>,
) -> Result<Vec<u64>, Failure> {
    let Some(items) = value.as_array() else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    };
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let id = json_u32(item, pointer)?;
        if !known.contains(&id) {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A reference does not exist.",
            ));
        }
        ids.push(id);
    }
    Ok(ids)
}

pub(super) fn json_nonnegative(value: &Json, pointer: &str) -> Result<f64, Failure> {
    let number = json_f64(value)?;
    if number < 0.0 {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value is outside the allowed range.",
        ));
    }
    Ok(number)
}

pub(super) fn ids_at(items: &[Json], parent: &str) -> Result<BTreeSet<u64>, Failure> {
    let mut ids = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let pointer = format!("{parent}/{index}");
        let object = as_object(item, &pointer)?;
        ids.insert(json_u32_field(object, "id", &pointer)?);
    }
    Ok(ids)
}

pub(super) fn json_f64(value: &Json) -> Result<f64, Failure> {
    let Some(number) = value.as_number() else {
        return Err(Failure::validation(None, "A value must be a number."));
    };
    if let Some(value) = number.as_i64() {
        return Ok(value as f64);
    }
    if let Some(value) = number.as_u64() {
        if value > MAX_SAFE as u64 {
            return Err(Failure::validation(
                None,
                "An integer is outside the safe range.",
            ));
        }
        return Ok(value as f64);
    }
    match number.as_f64() {
        Some(value) if value.is_finite() => Ok(value),
        _ => Err(Failure::nonfinite()),
    }
}

pub(super) fn json_dofs(value: &Json, pointer: &str) -> Result<Vec<String>, Failure> {
    let Some(items) = value.as_array() else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A degree of freedom is not recognized.",
        ));
    };
    let mut seen = [false; 6];
    for item in items {
        let Some(name) = item.as_str() else {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A degree of freedom is not recognized.",
            ));
        };
        let Some(index) = DOFS.iter().position(|dof| *dof == name) else {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A degree of freedom is not recognized.",
            ));
        };
        if seen[index] {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A degree of freedom is repeated.",
            ));
        }
        seen[index] = true;
    }
    Ok(DOFS
        .iter()
        .enumerate()
        .filter(|(index, _)| seen[*index])
        .map(|(_, dof)| (*dof).to_string())
        .collect())
}

pub(super) fn json_pair(value: &Json, pointer: &str) -> Result<[f64; 2], Failure> {
    let Some(items) = value.as_array() else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    };
    if items.len() != 2 {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    }
    Ok([json_f64(&items[0])?, json_f64(&items[1])?])
}

pub(super) fn as_object<'a>(
    value: &'a Json,
    pointer: &str,
) -> Result<&'a serde_json::Map<String, Json>, Failure> {
    value
        .as_object()
        .ok_or_else(|| Failure::validation(Some(pointer.to_string()), "A value must be a table."))
}

pub(super) fn required_array<'a>(
    object: &'a serde_json::Map<String, Json>,
    key: &str,
    pointer: &str,
) -> Result<&'a [Json], Failure> {
    match object.get(key) {
        Some(Json::Array(items)) => Ok(items),
        Some(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "A collection has the wrong shape.",
        )),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        )),
    }
}

pub(super) fn reject_json_keys(
    object: &serde_json::Map<String, Json>,
    allowed: &[&str],
    pointer: &str,
) -> Result<(), Failure> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        Err(Failure::validation(
            Some(pointer.to_string()),
            "The document contains an unknown key.",
        ))
    } else {
        Ok(())
    }
}
