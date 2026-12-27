//! Runs `connections`: the groups first, then the plates in [`plates`] and the connections in
//! [`joints`], which send forces to the groups.
mod anchorage;
mod forces;
mod groups;
mod hinges;
mod joints;
mod layouts;
mod members;
mod plates;
mod sends;
mod tubes;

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
    options.sent.check()?;
    let mut found = Map::new();
    let mut groups = Groups::new(options, true)?;
    let joints = joints::execute(options, &mut groups, cancel)?;
    plates::execute(options, &mut groups, &mut found, cancel)?;
    found.insert("groups".into(), json!(groups.finish()));
    found.extend(joints);
    forces::execute(options, &mut found, cancel)?;
    members::execute(options, &mut found, cancel)?;
    hinges::execute(options, &mut found, cancel)?;
    layouts::execute(options, &mut found, cancel)?;
    sends::settle(options, &mut found);
    found.retain(|_, list| list.as_array().is_some_and(|list| !list.is_empty()));
    let mut worst: Option<(f64, Value)> = None;
    let mut unstable = Vec::new();
    let mut unmet = Vec::new();
    for piece in found.values().filter_map(Value::as_array).flatten() {
        if let Some(limit) = piece.get("governing") {
            let mut limit = limit.clone();
            // What governs a connection can be in one of its groups.
            if limit.get("piece").is_none() {
                limit["piece"] = piece["id"].clone();
            }
            let used = limit["utilization"].as_f64().unwrap_or(0.0);
            if worst.as_ref().is_none_or(|(most, _)| used > *most) {
                worst = Some((used, limit));
            }
        }
        if piece.get("unstable").is_some() {
            unstable.push(piece["id"].clone());
        }
        if piece.get("unmet").is_some() {
            unmet.push(piece["id"].clone());
        }
    }
    let mut found = Value::Object(found);
    if let Some((_, limit)) = worst {
        found["governing"] = limit;
    }
    if !unstable.is_empty() {
        found["unstable"] = json!(unstable);
    }
    if !unmet.is_empty() {
        found["unmet"] = json!(unmet);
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

/// One strength of a piece, and what an action uses of it.
#[derive(Clone)]
struct Limit {
    action: String,
    name: &'static str,
    /// Place of the connector, side, or section.
    index: Option<usize>,
    /// Place of the plate, when each connector has several.
    plate: Option<usize>,
    /// Another piece that has it.
    piece: Option<String>,
    demand: f64,
    strength: f64,
    unit: &'static str,
    utilization: f64,
    /// Anchors that tear the concrete together, and the body that they tear.
    anchors: Vec<usize>,
    body: Option<Value>,
}

/// A limit by the part of the strength in use, as that of several effects at once.
fn limit(action: &str, name: &'static str, index: Option<usize>, utilization: f64) -> Limit {
    Limit {
        action: action.into(),
        name,
        index,
        plate: None,
        piece: None,
        demand: utilization,
        strength: 1.0,
        unit: "1",
        utilization,
        anchors: vec![],
        body: None,
    }
}

impl Limit {
    /// The same limit as a demand and a strength in some unit.
    fn of(mut self, demand: f64, strength: f64, unit: &'static str) -> Self {
        (self.demand, self.strength, self.unit) = (demand, strength, unit);
        self
    }

    fn on_plate(mut self, plate: usize) -> Self {
        self.plate = Some(plate);
        self
    }

    fn governing(&self) -> Value {
        let mut found = json!({"action": self.action, "limit": self.name,
            "utilization": self.utilization});
        if let Some(index) = self.index {
            found["index"] = json!(index);
        }
        if let Some(piece) = &self.piece {
            found["piece"] = json!(piece);
        }
        found
    }

    fn listed(&self) -> Value {
        let mut found = json!({"limit": self.name, "demand": self.demand,
            "strength": self.strength, "unit": self.unit, "utilization": self.utilization});
        for (key, place) in [("index", self.index), ("plate", self.plate)] {
            if let Some(place) = place {
                found[key] = json!(place);
            }
        }
        if !self.anchors.is_empty() {
            found["anchors"] = json!(self.anchors);
        }
        if let Some(body) = &self.body {
            found["body"] = body.clone();
        }
        found
    }
}

/// The limits of a piece under an action, and the worst of them.
#[derive(Default)]
struct Worst {
    most: Option<Limit>,
    all: Vec<Limit>,
}

impl Worst {
    /// A limit that can govern. Of equal ones, the first does.
    fn add(&mut self, utilization: f64, record: impl FnOnce() -> Limit) {
        let limit = record();
        if self
            .most
            .as_ref()
            .is_none_or(|most| utilization > most.utilization)
        {
            self.most = Some(limit.clone());
        }
        self.all.push(limit);
    }

    /// A demand against its strength.
    fn compare(
        &mut self,
        action: &str,
        name: &'static str,
        index: Option<usize>,
        (demand, strength, unit): (f64, f64, &'static str),
    ) {
        let used = demand / strength;
        self.add(used, || {
            limit(action, name, index, used).of(demand, strength, unit)
        });
    }

    /// A part of a limit that is already there, which governs with it and not alone.
    fn part(
        &mut self,
        action: &str,
        name: &'static str,
        index: Option<usize>,
        (demand, strength, unit): (f64, f64, &'static str),
    ) {
        let used = demand / strength;
        self.all
            .push(limit(action, name, index, used).of(demand, strength, unit));
    }

    /// Keeps the worse of what governs a connection and one of its groups, which lists its own
    /// limits.
    fn merge(&mut self, other: Option<Limit>) {
        let Some(limit) = other else { return };
        if self
            .most
            .as_ref()
            .is_none_or(|most| limit.utilization > most.utilization)
        {
            self.most = Some(limit);
        }
    }
}

/// The rows of the actions of a piece, and the worst of them.
#[derive(Default)]
struct Rows {
    rows: Vec<Value>,
    worst: Option<Limit>,
    unstable: Vec<String>,
    /// Whether the rows list every limit.
    every: bool,
}

impl Rows {
    fn new(every: bool) -> Self {
        Self {
            every,
            ..Self::default()
        }
    }

    /// Adds a row with what governs it.
    fn add(&mut self, mut row: Value, found: Worst) {
        if self.every {
            row["limits"] = found.all.iter().map(Limit::listed).collect();
        }
        if let Some(limit) = found.most {
            row["governing"] = limit.governing();
            if self
                .worst
                .as_ref()
                .is_none_or(|most| limit.utilization > most.utilization)
            {
                self.worst = Some(limit);
            }
        }
        self.rows.push(row);
    }

    /// Adds a row that only has one strength.
    fn compare(&mut self, action: &str, name: &'static str, compared: (f64, f64, &'static str)) {
        let mut worst = Worst::default();
        worst.compare(action, name, None, compared);
        self.add(json!({"action": action}), worst);
    }

    fn write(mut self, piece: &mut Value) {
        if self.every {
            for row in &mut self.rows {
                if self.unstable.iter().any(|a| row["action"] == **a) {
                    row["unstable"] = json!(true);
                }
            }
        }
        piece["actions"] = json!(self.rows);
        if let Some(limit) = self.worst {
            piece["governing"] = limit.governing();
        }
        if !self.unstable.is_empty() {
            piece["unstable"] = json!(self.unstable);
        }
    }
}
