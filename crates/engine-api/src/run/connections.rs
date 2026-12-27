//! Runs `connections`: the groups first, then the plates in [`plates`] and the connections in
//! [`joints`], which send forces to the groups.
mod anchorage;
mod groups;
mod joints;
mod plates;

use super::concrete_members::Worst;
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::connections::Options;
use crate::input::Object;
use groups::Groups;
use serde_json::Map;

pub(crate) fn budget(_: &input::Execution) -> usize {
    4
}

pub(crate) fn execute(
    e: &input::Execution,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    document: &mut Value,
    total: usize,
) -> Result<(), Failure> {
    let Some(Analysis::Connections {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent connection dispatch.").into());
    };
    document["connections"] = solve(options, cancel)?;
    step(cancel, progress, "connections", total - 1, total)?;
    Ok(())
}

/// Every piece under its actions, and the worst of all.
pub(super) fn solve(options: &Options, cancel: &CancelToken) -> Result<Value, Failure> {
    let mut found = Map::new();
    let mut groups = Groups::new(options, true)?;
    let joints = joints::execute(options, &mut groups, cancel)?;
    plates::execute(options, &mut groups, &mut found, cancel)?;
    found.insert("groups".into(), json!(groups.finish()));
    found.extend(joints);
    found.retain(|_, list| list.as_array().is_some_and(|list| !list.is_empty()));
    let mut worst = Worst::default();
    let mut unstable = Vec::new();
    for piece in found.values().filter_map(Value::as_array).flatten() {
        if let Some(limit) = piece.get("governing") {
            let mut limit = limit.clone();
            // What governs a connection can be in one of its groups.
            if limit.get("piece").is_none() {
                limit["piece"] = piece["id"].clone();
            }
            worst.add(used(&limit), || limit);
        }
        if piece.get("unstable").is_some() {
            unstable.push(piece["id"].clone());
        }
    }
    let mut found = Value::Object(found);
    worst.write(&mut found, "governing");
    if !unstable.is_empty() {
        found["unstable"] = json!(unstable);
    }
    Ok(found)
}

/// Tries the forces that need no search, so that `validate` finds a group that cannot resist its
/// action.
pub(crate) fn rehearse(options: &Options) -> Result<(), Failure> {
    let mut groups = Groups::new(options, false)?;
    joints::send(options, &mut groups, &CancelToken::new())?;
    Ok(())
}

fn used(limit: &Value) -> f64 {
    limit["utilization"].as_f64().unwrap_or(0.0)
}

/// What governs under an action. `index` is the place of the connector, side, or section.
fn limit(action: &str, name: &str, index: Option<usize>, utilization: f64) -> Value {
    let mut limit = json!({"action": action, "limit": name, "utilization": utilization});
    if let Some(index) = index {
        limit["index"] = json!(index);
    }
    limit
}

/// The rows of the actions of a piece, and the worst of them.
#[derive(Default)]
struct Rows {
    rows: Vec<Value>,
    worst: Worst,
    unstable: Vec<String>,
}

impl Rows {
    /// Adds a row with what governs it.
    fn add(&mut self, mut row: Value, governing: Worst) {
        if let Some((value, limit)) = governing.0 {
            self.worst.add(value, || limit.clone());
            row["governing"] = limit;
        }
        self.rows.push(row);
    }

    /// Adds a row that only says how much of one strength its action uses.
    fn compare(&mut self, action: &str, name: &str, utilization: f64) {
        let mut governing = Worst::default();
        governing.add(utilization, || limit(action, name, None, utilization));
        self.add(json!({"action": action}), governing);
    }

    fn write(self, piece: &mut Value) {
        piece["actions"] = json!(self.rows);
        self.worst.write(piece, "governing");
        if !self.unstable.is_empty() {
            piece["unstable"] = json!(self.unstable);
        }
    }
}
