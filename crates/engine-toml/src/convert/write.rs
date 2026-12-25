// SPDX-License-Identifier: AGPL-3.0-only

//! Text of the TOML document: headers, entries, and numbers.

use super::*;

pub(super) fn format_vec3_text(vector: [f64; 3]) -> Result<String, Failure> {
    Ok(format!(
        "[{}, {}, {}]",
        format_f64(vector[0])?,
        format_f64(vector[1])?,
        format_f64(vector[2])?,
    ))
}

pub(super) fn format_id_list(ids: &[u64]) -> String {
    let text = ids
        .iter()
        .map(|id| id.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{text}]")
}

pub(super) fn format_points(value: &Json, pointer: &str) -> Result<String, Failure> {
    let Some(items) = value.as_array() else {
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
    let mut parts = Vec::new();
    for item in items {
        let pair = json_pair(item, pointer)?;
        parts.push(format!(
            "[{}, {}]",
            format_f64(pair[0])?,
            format_f64(pair[1])?
        ));
    }
    Ok(format!("[{}]", parts.join(", ")))
}

pub(super) fn format_f64(value: f64) -> Result<String, Failure> {
    if !value.is_finite() {
        return Err(Failure::nonfinite());
    }
    if value == 0.0 {
        return Ok("0".to_string());
    }
    if value.abs() <= MAX_SAFE as f64 && value.fract() == 0.0 {
        return Ok(format!("{}", value as i64));
    }
    let mut text = format!("{value}");
    if !text.contains(['.', 'e', 'E']) {
        text.push_str(".0");
    }
    Ok(text)
}

pub(super) fn quoted(value: &str) -> String {
    let mut out = String::new();
    push_basic(&mut out, value);
    out
}

pub(super) fn quoted_array(items: &[String]) -> String {
    let mut out = String::from("[");
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        push_basic(&mut out, item);
    }
    out.push(']');
    out
}

fn push_basic(out: &mut String, value: &str) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{000c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            other if (other as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04X}", other as u32));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

pub(super) fn push_key(out: &mut String, value: &str) {
    let bare = !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if bare {
        out.push_str(value);
    } else {
        push_basic(out, value);
    }
}

pub(super) struct Out {
    pub(super) body: String,
    /// Keys under a header are indented by two spaces. Root keys stay flush.
    pub(super) in_table: bool,
    pub(super) aliases: AliasMap,
}

impl Out {
    pub(super) fn new(aliases: AliasMap) -> Self {
        Self {
            body: String::new(),
            in_table: false,
            aliases,
        }
    }

    pub(super) fn line(&mut self, text: &str) {
        self.body.push_str(text);
        self.body.push('\n');
    }

    pub(super) fn entry(&mut self, key: &str, value: &str) {
        let mut line = String::new();
        if self.in_table {
            line.push_str("  ");
        }
        push_key(&mut line, key);
        line.push_str(" = ");
        line.push_str(value);
        self.line(&line);
    }

    pub(super) fn named_id(&mut self, kind: AliasKind, id: u64) {
        self.entry("id", &id.to_string());
        if let Some(name) = self.aliases.get(kind, id) {
            self.entry("name", &quoted(name));
        }
    }

    pub(super) fn header(&mut self, text: &str) {
        self.in_table = true;
        if self.body.ends_with('\n') && !self.body.ends_with("\n\n") {
            self.body.push('\n');
        }
        self.line(text);
    }

    pub(super) fn header_named(&mut self, family: &str, name: &str) {
        let mut text = format!("[{family}.");
        push_key(&mut text, name);
        text.push(']');
        self.header(&text);
    }

    pub(super) fn finish(self) -> String {
        if self.body.ends_with('\n') {
            self.body
        } else {
            let mut text = self.body;
            text.push('\n');
            text
        }
    }
}
