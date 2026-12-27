// SPDX-License-Identifier: AGPL-3.0-only

//! Blocks whose fields have the same names and nesting in TOML and JSON: one list of [`Field`]
//! serves for reading, checking, and writing them.

use super::*;

/// What a field holds.
pub(super) enum Kind {
    Number,
    Integer,
    Flag,
    Text,
    Texts,
    Integers,
    /// List of lists of integers.
    IntegerRows,
    Numbers,
    /// List of lists of numbers.
    Rows,
    /// List of `[a, b]`.
    Pairs,
    /// List of lists of `[a, b]`.
    PairLists,
    Table(&'static [Field]),
    Tables(&'static [Field]),
}
use Kind::{
    Flag, Integer, IntegerRows, Integers, Number, Numbers, PairLists, Pairs, Rows, Table, Tables,
    Text, Texts,
};

pub(super) struct Field {
    pub key: &'static str,
    kind: Kind,
    required: bool,
}

pub(super) const fn need(key: &'static str, kind: Kind) -> Field {
    Field {
        key,
        kind,
        required: true,
    }
}

pub(super) const fn may(key: &'static str, kind: Kind) -> Field {
    Field {
        key,
        kind,
        required: false,
    }
}

/// A block of the root, such as `[foundations]`.
pub(super) fn read_block(
    table: &toml::Table,
    fields: &[Field],
    name: &str,
) -> Result<Json, Failure> {
    let pointer = format!("/{name}");
    let block = plain(&Toml::Table(table.clone()), &pointer)?;
    check_table(super::super::as_object(&block, &pointer)?, fields, &pointer)?;
    Ok(block)
}

pub(super) fn write_block(
    out: &mut super::super::Out,
    block: &Json,
    fields: &[Field],
    name: &str,
) -> Result<(), Failure> {
    let pointer = format!("/{name}");
    let block = super::super::as_object(block, &pointer)?;
    check_table(block, fields, &pointer)?;
    out.header(&format!("[{name}]"));
    write_table(out, block, fields, name)
}

/// The options of an analysis, flat in `[analysis]`.
pub(super) fn read_options(
    table: &toml::Table,
    method: &str,
    fields: &[Field],
) -> Result<Json, Failure> {
    let mut options = Map::new();
    for (key, value) in table {
        if key != "method" {
            options.insert(key.clone(), plain(value, "/analysis")?);
        }
    }
    check_table(&options, fields, "/analysis")?;
    Ok(json!({"method": method, "options": options}))
}

pub(super) fn check_options(analysis: &Map<String, Json>, fields: &[Field]) -> Result<(), Failure> {
    super::super::reject_json_keys(analysis, &["method", "options"], "/analyses/0")?;
    let pointer = "/analyses/0/options";
    let options = require_json(analysis, "options", "/analyses/0")?;
    check_table(super::super::as_object(options, pointer)?, fields, pointer)
}

pub(super) fn write_options(
    out: &mut super::super::Out,
    analysis: &Map<String, Json>,
    fields: &[Field],
) -> Result<(), Failure> {
    let pointer = "/analyses/0/options";
    let options = require_json(analysis, "options", "/analyses/0")?;
    let options = super::super::as_object(options, pointer)?;
    write_table(out, options, fields, "analysis")
}

/// The same value in JSON.
pub(super) fn plain(value: &Toml, pointer: &str) -> Result<Json, Failure> {
    Ok(match value {
        Toml::String(text) => json!(text),
        Toml::Boolean(flag) => json!(flag),
        Toml::Array(items) => {
            let items = items.iter().map(|item| plain(item, pointer));
            Json::Array(items.collect::<Result<_, _>>()?)
        }
        Toml::Table(table) => {
            let fields = table
                .iter()
                .map(|(key, value)| Ok((key.clone(), plain(value, pointer)?)));
            Json::Object(fields.collect::<Result<_, Failure>>()?)
        }
        _ => super::super::json_scalar(super::super::expect_scalar(value, pointer)?)?,
    })
}

pub(super) fn check_table(
    table: &Map<String, Json>,
    fields: &[Field],
    pointer: &str,
) -> Result<(), Failure> {
    let keys: Vec<_> = fields.iter().map(|field| field.key).collect();
    super::super::reject_json_keys(table, &keys, pointer)?;
    for field in fields {
        match table.get(field.key) {
            Some(value) => check_value(value, &field.kind, &format!("{pointer}/{}", field.key))?,
            None if field.required => {
                return Err(invalid(pointer, "A required field is missing."));
            }
            None => {}
        }
    }
    Ok(())
}

fn check_value(value: &Json, kind: &Kind, pointer: &str) -> Result<(), Failure> {
    let wrong = || invalid(pointer, "A value has the wrong type.");
    let items = || {
        value
            .as_array()
            .ok_or_else(|| invalid(pointer, "A collection has the wrong shape."))
    };
    match kind {
        Number => super::super::json_f64(value).map(|_| ()),
        Integer => json_int(value, 0, i64::from(u32::MAX), pointer),
        Integers => items()?
            .iter()
            .try_for_each(|item| check_value(item, &Integer, pointer)),
        IntegerRows => items()?
            .iter()
            .try_for_each(|row| check_value(row, &Integers, pointer)),
        Texts => items()?
            .iter()
            .try_for_each(|item| check_value(item, &Text, pointer)),
        Flag => value.as_bool().map(|_| ()).ok_or_else(wrong),
        Text => {
            let text = value.as_str().ok_or_else(wrong)?;
            super::super::check_text_len(text, pointer)
        }
        Numbers => json_number_list(value, 0, None, |_| true, pointer),
        Rows => items()?
            .iter()
            .try_for_each(|row| check_value(row, &Numbers, pointer)),
        Pairs => items()?
            .iter()
            .try_for_each(|pair| super::super::json_pair(pair, pointer).map(|_| ())),
        PairLists => items()?
            .iter()
            .try_for_each(|list| check_value(list, &Pairs, pointer)),
        Table(fields) => check_table(super::super::as_object(value, pointer)?, fields, pointer),
        Tables(fields) => {
            for (index, item) in items()?.iter().enumerate() {
                let child = format!("{pointer}/{index}");
                check_table(super::super::as_object(item, &child)?, fields, &child)?;
            }
            Ok(())
        }
    }
}

/// Whether a table has lists of tables, itself or in a table inside it, which need a header of
/// their own.
fn deep(fields: &[Field]) -> bool {
    let nested = |field: &Field| match field.kind {
        Tables(_) => true,
        Table(fields) => deep(fields),
        _ => false,
    };
    fields.iter().any(nested)
}

/// Fields of one line first, because a header ends the table that is open.
pub(super) fn write_table(
    out: &mut super::super::Out,
    table: &Map<String, Json>,
    fields: &[Field],
    path: &str,
) -> Result<(), Failure> {
    let present = || {
        fields
            .iter()
            .filter_map(|field| Some((field, table.get(field.key)?)))
    };
    for (field, value) in present() {
        if let Some(text) = inline(value, &field.kind)? {
            out.entry(field.key, &text);
        }
    }
    for (field, value) in present() {
        let path = format!("{path}.{}", field.key);
        match field.kind {
            Table(fields) if deep(fields) => {
                out.header(&format!("[{path}]"));
                write_table(out, super::super::as_object(value, &path)?, fields, &path)?;
            }
            Tables(fields) => {
                for item in json_items(table, field.key, &path)? {
                    out.header(&format!("[[{path}]]"));
                    write_table(out, super::super::as_object(item, &path)?, fields, &path)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Text of a value that fits in its own line; `None` for one that needs headers.
fn inline(value: &Json, kind: &Kind) -> Result<Option<String>, Failure> {
    Ok(Some(match kind {
        Number => super::super::format_f64(super::super::json_f64(value)?)?,
        Integer | Flag => value.to_string(),
        Text => super::super::quoted(value.as_str().unwrap_or_default()),
        Texts | Integers | IntegerRows => {
            let kind = match kind {
                Texts => Text,
                Integers => Integer,
                _ => Integers,
            };
            let items = value.as_array().into_iter().flatten();
            let items = items.map(|item| Ok(inline(item, &kind)?.unwrap_or_default()));
            format!(
                "[{}]",
                items.collect::<Result<Vec<_>, Failure>>()?.join(", ")
            )
        }
        Numbers => format_number_list(value)?,
        Rows => {
            let rows = value
                .as_array()
                .into_iter()
                .flatten()
                .map(format_number_list);
            format!("[{}]", rows.collect::<Result<Vec<_>, _>>()?.join(", "))
        }
        Pairs => format_pairs(value)?,
        PairLists => {
            let lists = value.as_array().into_iter().flatten().map(format_pairs);
            format!("[{}]", lists.collect::<Result<Vec<_>, _>>()?.join(", "))
        }
        Table(fields) if !deep(fields) => {
            let mut parts = Vec::new();
            for field in *fields {
                if let Some(value) = value.get(field.key) {
                    if let Some(text) = inline(value, &field.kind)? {
                        parts.push(format!("{} = {text}", field.key));
                    }
                }
            }
            format!("{{ {} }}", parts.join(", "))
        }
        // An empty list has no header to show it.
        Tables(_) if value.as_array().is_some_and(Vec::is_empty) => "[]".to_owned(),
        Table(_) | Tables(_) => return Ok(None),
    }))
}
