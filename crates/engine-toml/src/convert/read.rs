// SPDX-License-Identifier: AGPL-3.0-only

//! Typed values of a TOML table.

use super::*;

#[derive(Clone, Copy)]
pub(super) enum Scalar {
    Int(i64),
    Float(f64),
}

pub(super) fn scalar_f64(scalar: Scalar) -> f64 {
    match scalar {
        Scalar::Int(value) => value as f64,
        Scalar::Float(value) => value,
    }
}

pub(super) fn json_scalar(scalar: Scalar) -> Result<Json, Failure> {
    match scalar {
        Scalar::Int(value) => Ok(json!(value)),
        Scalar::Float(value) => {
            if !value.is_finite() {
                return Err(Failure::nonfinite());
            }
            if value == 0.0 {
                return Ok(json!(0));
            }
            if value.abs() <= MAX_SAFE as f64 && value.fract() == 0.0 {
                return Ok(json!(value as i64));
            }
            Number::from_f64(value)
                .map(Json::Number)
                .ok_or_else(Failure::nonfinite)
        }
    }
}

pub(super) fn expect_scalar(value: &Toml, pointer: &str) -> Result<Scalar, Failure> {
    match value {
        Toml::Integer(number) => Ok(Scalar::Int(*number)),
        Toml::Float(number) if number.is_finite() => Ok(Scalar::Float(*number)),
        Toml::Float(_) => Err(Failure::nonfinite()),
        _ => Err(Failure::validation(
            Some(pointer.to_string()),
            "A value must be a number.",
        )),
    }
}

pub(super) fn required_scalar(
    table: &toml::Table,
    key: &str,
    pointer: &str,
) -> Result<Scalar, Failure> {
    match table.get(key) {
        Some(value) => expect_scalar(value, pointer),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        )),
    }
}

pub(super) fn required_u32(table: &toml::Table, key: &str, pointer: &str) -> Result<u64, Failure> {
    match table.get(key) {
        Some(value) => expect_u32(value, pointer),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        )),
    }
}

pub(super) fn expect_u32(value: &Toml, pointer: &str) -> Result<u64, Failure> {
    match value {
        Toml::Integer(number) if (0..=4_294_967_295).contains(number) => Ok(*number as u64),
        Toml::Integer(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "An identifier is outside the integer range.",
        )),
        _ => Err(Failure::validation(
            Some(pointer.to_string()),
            "An identifier must be an integer.",
        )),
    }
}

pub(super) fn toml_components(
    table: &toml::Table,
    pairs: &[(&str, &str)],
    pointer: &str,
) -> Result<Vec<Json>, Failure> {
    let mut values = Vec::new();
    for (key, dof) in pairs {
        if let Some(value) = table.get(*key) {
            let number = json_scalar(expect_scalar(value, pointer)?)?;
            values.push(json!({"dof": *dof, "value": number}));
        }
    }
    Ok(values)
}

pub(super) fn array_at<'a>(
    table: &'a toml::Table,
    key: &str,
    pointer: &str,
) -> Result<Option<&'a Vec<Toml>>, Failure> {
    match table.get(key) {
        None => Ok(None),
        Some(Toml::Array(items)) => Ok(Some(items)),
        Some(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "A collection has the wrong shape.",
        )),
    }
}

pub(super) fn required_dof(
    table: &toml::Table,
    key: &str,
    pointer: &str,
) -> Result<String, Failure> {
    match table.get(key) {
        Some(Toml::String(name)) if DOFS.contains(&name.as_str()) => Ok(name.clone()),
        Some(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "A degree of freedom is not recognized.",
        )),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        )),
    }
}

pub(super) fn id_list(
    value: Option<&Toml>,
    pointer: &str,
    node_ids: &BTreeSet<u64>,
) -> Result<Vec<u64>, Failure> {
    let Some(value) = value else {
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
    Ok(ids)
}

pub(super) fn required_text(
    table: &toml::Table,
    key: &str,
    pointer: &str,
) -> Result<String, Failure> {
    match table.get(key) {
        Some(value) => expect_text(value, pointer),
        None => Err(Failure::validation(
            Some(pointer.to_string()),
            "A required field is missing.",
        )),
    }
}

pub(super) fn expect_text(value: &Toml, pointer: &str) -> Result<String, Failure> {
    match value {
        Toml::String(text) => {
            check_text_len(text, pointer)?;
            Ok(text.clone())
        }
        _ => Err(Failure::validation(
            Some(pointer.to_string()),
            "An identifier must be text.",
        )),
    }
}

pub(super) fn check_text_len(text: &str, pointer: &str) -> Result<(), Failure> {
    if text.len() > MAX_ID_BYTES {
        Err(Failure::validation(
            Some(pointer.to_string()),
            "An identifier exceeds the length limit.",
        ))
    } else {
        Ok(())
    }
}

pub(super) fn expect_dim(value: &Toml, pointer: &str) -> Result<String, Failure> {
    match value {
        Toml::String(value) if value == "D2" || value == "D3" => Ok(value.clone()),
        Toml::String(_) => Err(Failure::validation(
            Some(pointer.to_string()),
            "A dimension is not allowed.",
        )),
        _ => Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        )),
    }
}

pub(super) fn expect_dofs(value: &Toml, pointer: &str) -> Result<Vec<String>, Failure> {
    let Toml::Array(items) = value else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A degree of freedom is not recognized.",
        ));
    };
    let mut seen = [false; 6];
    for item in items {
        let Toml::String(name) = item else {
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

pub(super) fn expect_points(value: &Toml, pointer: &str) -> Result<Json, Failure> {
    let Toml::Array(items) = value else {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value has the wrong type.",
        ));
    };
    if !(2..=16384).contains(&items.len()) {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A schema limit was exceeded.",
        ));
    }
    let mut points = Vec::with_capacity(items.len());
    for item in items {
        let Toml::Array(pair) = item else {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A value has the wrong type.",
            ));
        };
        if pair.len() != 2 {
            return Err(Failure::validation(
                Some(pointer.to_string()),
                "A value has the wrong type.",
            ));
        }
        points.push(json!([
            json_scalar(expect_scalar(&pair[0], pointer)?)?,
            json_scalar(expect_scalar(&pair[1], pointer)?)?,
        ]));
    }
    Ok(Json::Array(points))
}

pub(super) fn expect_vec3(value: &Toml, pointer: &str) -> Result<Json, Failure> {
    let Toml::Array(items) = value else {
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
    Ok(json!([
        json_scalar(expect_scalar(&items[0], pointer)?)?,
        json_scalar(expect_scalar(&items[1], pointer)?)?,
        json_scalar(expect_scalar(&items[2], pointer)?)?,
    ]))
}

pub(super) fn nonnegative(value: &Toml, pointer: &str) -> Result<Json, Failure> {
    let scalar = expect_scalar(value, pointer)?;
    if scalar_f64(scalar) < 0.0 {
        return Err(Failure::validation(
            Some(pointer.to_string()),
            "A value is outside the allowed range.",
        ));
    }
    json_scalar(scalar)
}

pub(super) fn optional_array<'a>(
    table: &'a toml::Table,
    key: &str,
) -> Result<Option<&'a Vec<Toml>>, Failure> {
    match table.get(key) {
        None => Ok(None),
        Some(Toml::Array(items)) => Ok(Some(items)),
        Some(_) => Err(Failure::validation(
            Some(format!("/{key}")),
            "A collection has the wrong shape.",
        )),
    }
}

pub(super) fn optional_table<'a>(
    table: &'a toml::Table,
    key: &str,
) -> Result<Option<&'a toml::Table>, Failure> {
    match table.get(key) {
        None => Ok(None),
        Some(Toml::Table(nested)) => Ok(Some(nested)),
        Some(_) => Err(Failure::validation(
            Some(format!("/{key}")),
            "A collection has the wrong shape.",
        )),
    }
}

pub(super) fn as_table<'a>(value: &'a Toml, pointer: &str) -> Result<&'a toml::Table, Failure> {
    match value {
        Toml::Table(table) => Ok(table),
        _ => Err(Failure::validation(
            Some(pointer.to_string()),
            "A value must be a table.",
        )),
    }
}

pub(super) fn reject_toml_keys(
    table: &toml::Table,
    allowed: &[&str],
    pointer: &str,
) -> Result<(), Failure> {
    if table.keys().any(|key| !allowed.contains(&key.as_str())) {
        Err(Failure::validation(
            Some(pointer.to_string()),
            "The document contains an unknown key.",
        ))
    } else {
        Ok(())
    }
}
