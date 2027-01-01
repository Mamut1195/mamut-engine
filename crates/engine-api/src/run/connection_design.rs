//! Loads the connections of a structure with the forces of the finished analysis.
//!
//! Each check turns the forces at a node into the actions of its piece and gives them to the
//! code of `connections`, so both compare the same thing. Stations and end actions belong to the
//! deformable part of a member, so with rigid arms they are already at the face of the joint.
//!
//! With a spectrum, only the axial force and both moments of a section are known to act
//! together. Every shear and torsion between their extremes can come with them, and the
//! extremes are the worst for a piece whose strength is convex.
use super::concrete_members::forces::{forces, number, results, Bar};
use super::semi_rigid::Settled;
use super::*;
use crate::connection_design::{frame, starts, Check, Options, View};
use crate::connections::{action, Pair};
use crate::input::Object;
use serde_json::Map;

type Vector = [f64; 3];

/// What loads a piece in one case: an action, and the forces that make it.
pub(super) struct State {
    /// Place of the case in its list.
    pub from: usize,
    pair: Pair,
    pub action: Value,
}

/// Forces that a piece does not take, the largest of each.
pub(super) type LeftOut = [Vector; 2];

/// Adds `connection_design` and `connections` to a document with the results.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    settled: &[Settled],
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<(), Failure> {
    let mut found = Vec::with_capacity(options.checks.len());
    // Only the actions that govern stay in the results.
    let mut kept: Map<String, Value> = Map::new();
    for Object(check) in &options.checks {
        cancel.check()?;
        let place = |failure| located(failure, &check.id);
        let (states, left_out) =
            states(e, options, check, &check.strength, document).map_err(place)?;
        let mut record = json!({"id": check.id, "piece": check.piece, "node": check.node});
        if let Some(member) = check.member {
            record["member"] = json!(member);
        }
        if let Some(own) = settled.iter().find(|s| s.check == check.id) {
            record["semi_rigid"] = own.record.clone();
            for warning in &own.warnings {
                push_warning(document, "API-W-CONNECTION-STIFFNESS", warning.clone());
            }
        }
        let (worst, unstable, limits) = search(options, check, &states, cancel).map_err(place)?;
        if !limits.is_empty() {
            record["limits"] = json!(limits);
        }
        let mut keep = |state: &State, id: &str| {
            let mut action = state.action.clone();
            action["id"] = json!(id);
            let actions = kept.entry(check.piece.clone()).or_insert_with(|| json!([]));
            if let Some(actions) = actions.as_array_mut() {
                actions.push(action);
            }
        };
        let write = |state: &State, action: &str| {
            json!({"from": check.strength[state.from], "action": action,
                "force": state.pair.force, "moment": state.pair.moment})
        };
        if let Some((index, mut limit)) = worst {
            let state = &states[index];
            let id = format!("{}/{}", check.id, check.strength[state.from]);
            let own = write(state, &id);
            for key in ["from", "action", "force", "moment"] {
                limit[key] = own[key].clone();
            }
            keep(state, &id);
            record["governing"] = limit;
        }
        if let Some(index) = unstable {
            let state = &states[index];
            let id = format!("{}/{}/unstable", check.id, check.strength[state.from]);
            record["unstable"] = write(state, &id);
            keep(state, &id);
        }
        let largest = states.iter().fold([0.0; 2], |m: [f64; 2], s| {
            let size = |v: &Vector| v.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
            [
                m[0].max(size(&s.pair.force)),
                m[1].max(size(&s.pair.moment)),
            ]
        });
        // What rounding leaves is nothing.
        let real = |k: usize| left_out[k].iter().any(|v| *v > 1e-9 * largest[k]);
        if real(0) || real(1) {
            record["left_out"] = json!({"force": left_out[0], "moment": left_out[1]});
        }
        found.push(record);
    }
    let mut pieces = options.pieces.clone();
    let loaded = pieces.iter_mut().filter(|(list, _)| *list != "layouts");
    for piece in loaded.filter_map(|(_, l)| l.as_array_mut()).flatten() {
        let id = piece["id"].as_str().unwrap_or("");
        piece["actions"] = kept.remove(id).unwrap_or_else(|| json!([]));
    }
    let pieces = Options::read(pieces)?;
    document["connections"] = connections::solve(&pieces, cancel)?;
    document["connection_design"] = json!(found);
    Ok(())
}

pub(super) fn located(mut failure: Failure, id: &str) -> Failure {
    for diagnostic in &mut failure.1 {
        diagnostic.cause = format!("connection_design: check {id}: {}", diagnostic.cause);
    }
    failure
}

/// The state that governs with its limit, the first one that nothing balances, and with
/// `all_limits` the worst of each limit in each case.
type Search = (Option<(usize, Value)>, Option<usize>, Vec<Value>);

fn search(
    options: &Options,
    check: &Check,
    states: &[State],
    cancel: &CancelToken,
) -> Result<Search, Failure> {
    let (list, piece) = options.find(&check.piece)?;
    let mut piece = piece.clone();
    let actions = states.iter().enumerate().map(|(i, state)| {
        let mut action = state.action.clone();
        action["id"] = json!(i.to_string());
        action
    });
    piece["actions"] = json!(actions.collect::<Vec<_>>());
    // With the pieces that take its forces, and those that take theirs.
    let mut pieces = Map::new();
    let mut names = named(&piece);
    pieces.insert(list.to_owned(), json!([piece]));
    let mut next = 0;
    while next < names.len() {
        let (list, piece) = options.find(&names[next])?;
        for name in named(piece) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        // In the order of the input.
        let all = options.pieces[list].as_array().into_iter().flatten();
        let own = all.filter(|p| names[..=next].iter().any(|n| p["id"] == *n));
        pieces.insert(list.to_owned(), own.cloned().collect());
        next += 1;
    }
    let every = options.pieces.get("all_limits") == Some(&json!(true));
    pieces.insert("all_limits".into(), json!(every));
    let solved = connections::solve(&Options::read(pieces)?, cancel)?;
    let own = &solved[list][0];
    let place = |action: &Value| action.as_str().and_then(|a| a.parse::<usize>().ok());
    let parts = solved.as_object().into_iter().flatten();
    let parts = parts.filter_map(|(_, list)| list.as_array()).flatten();
    // The piece and those that take its forces.
    let broken = parts.filter_map(|part| part["unstable"].as_array()?.iter().find_map(place));
    let unstable = broken.min();
    let governing = own.get("governing").and_then(|limit| {
        let index = place(&limit["action"])?;
        Some((index, limit.clone()))
    });
    let mut limits = Vec::new();
    if every {
        // The groups go first, as always.
        let lists = solved.as_object().into_iter().flatten();
        let (groups, others): (Vec<_>, Vec<_>) = lists.partition(|(list, _)| *list == "groups");
        let sent = groups.into_iter().chain(others);
        let sent = sent.filter_map(|(_, list)| list.as_array()).flatten();
        let sent = sent.filter(|p| p.is_object() && p["id"] != own["id"]);
        for part in std::iter::once(own).chain(sent) {
            for (from, name) in check.strength.iter().enumerate() {
                worst_limits(&mut limits, own, part, name, |action| {
                    place(action).is_some_and(|i| states[i].from == from)
                });
            }
        }
    }
    Ok((governing, unstable, limits))
}

/// Pieces that take forces of another one.
fn named(piece: &Value) -> Vec<String> {
    let mut names: Vec<&Value> = Vec::new();
    for key in [
        "beam_group",
        "column_group",
        "end_group",
        "web_group",
        "support_group",
    ] {
        names.push(&piece[key]);
    }
    fn list(value: &Value) -> &[Value] {
        value.as_array().map_or(&[], Vec::as_slice)
    }
    names.extend(list(&piece["groups"]));
    names.extend(list(&piece["through"]["groups"]));
    names.extend(list(&piece["lugs"]).iter().map(|l| &l["group"]));
    let anchors = list(&piece["anchors"]).iter();
    names.extend(anchors.map(|a| &a["shear"]["washer_group"]));
    names.extend(list(&piece["sends"]).iter().flat_map(|s| list(&s["to"])));
    let names = names.into_iter().filter_map(Value::as_str);
    names.map(str::to_owned).collect()
}

/// Adds the worst of each limit of a piece, or of a group that it loads, among the states of a
/// case.
fn worst_limits(
    limits: &mut Vec<Value>,
    own: &Value,
    part: &Value,
    from: &str,
    mine: impl Fn(&Value) -> bool,
) {
    let start = limits.len();
    let rows = part["actions"].as_array().into_iter().flatten();
    for row in rows.filter(|row| mine(&row["action"])) {
        for limit in row["limits"].as_array().into_iter().flatten() {
            let used = number(&limit["utilization"]);
            let mut limit = limit.clone();
            limit["from"] = json!(from);
            if part["id"] != own["id"] {
                limit["piece"] = part["id"].clone();
            }
            let same = limits[start..]
                .iter_mut()
                .find(|l| l["limit"] == limit["limit"]);
            match same {
                Some(old) if used > number(&old["utilization"]) => *old = limit,
                Some(_) => {}
                None => limits.push(limit),
            }
        }
    }
}

/// Every state of some cases of a check, in their order.
pub(super) fn states(
    e: &input::Execution,
    options: &Options,
    check: &Check,
    names: &[String],
    document: &Value,
) -> Result<(Vec<State>, LeftOut), Failure> {
    let (list, piece) = options.find(&check.piece)?;
    let mut found: Vec<State> = Vec::new();
    let mut left_out = [[0.0; 3]; 2];
    for (from, name) in names.iter().enumerate() {
        if list == "panels" {
            for (moments, shear, pair) in panel(e, check, name, document)? {
                let action = json!({"moments": moments, "column_shear": shear});
                found.push(State { from, pair, action });
            }
            continue;
        }
        let [x, y, z] = axes(check, list, e)?;
        let others = opposite(e, check, name, document)?;
        for state in pairs(e, check, name, document)? {
            let turned = |v: Vector| [x, y, z].map(|axis| crate::concrete_line::dot(axis, v));
            let share = check.share.unwrap_or(1.0);
            let force = turned(state.force).map(|v| v * share);
            let moment = turned(state.moment).map(|v| v * share);
            // About the origin of the piece.
            let arm = crate::concrete_line::cross(check.offset, force);
            let pair = Pair {
                force,
                moment: [0, 1, 2].map(|k| moment[k] - arm[k]),
            };
            let (action, taken) = action(list, piece, &pair);
            for (k, own) in [pair.force, pair.moment].iter().enumerate() {
                for i in 0..3 {
                    if !taken[k][i] {
                        left_out[k][i] = own[i].abs().max(left_out[k][i]);
                    }
                }
            }
            if others.is_empty() {
                found.push(State { from, pair, action });
                continue;
            }
            // What this beam has of the shear of the panel, by the moments that pull the top.
            let own = number(&action["moment"]);
            for other in &others {
                let mut action = action.clone();
                let none = own.abs() <= 1e-9 * other.abs();
                action["shear_ratio"] = json!(if none { 0.0 } else { 1.0 - other / own });
                found.push(State { from, pair, action });
            }
        }
    }
    Ok((found, left_out))
}

/// Least and largest moment of the beam at the other side, positive when it pulls the same
/// flange as a positive one of the member; empty without that beam.
fn opposite(
    e: &input::Execution,
    check: &Check,
    name: &str,
    document: &Value,
) -> Result<Vec<f64>, Failure> {
    let (Some(other), Some(member)) = (check.opposite, check.member) else {
        return Ok(vec![]);
    };
    let (own, inward) = local(e, member, check.node)?;
    let across = own[2].map(|v| v * inward);
    about(e, (other, check.node), across, name, document)
}

/// Axes of a piece in the local ones of the member, or in the global ones for a reaction.
fn axes(check: &Check, list: &str, e: &input::Execution) -> Result<[Vector; 3], EngineError> {
    if let Some(Object(axes)) = &check.axes {
        return frame(axes);
    }
    let view = check.view(list);
    let Some(member) = check.member else {
        let flat = e.model.nodes.iter().all(|n| n.dim == engine_core::Dim::D2);
        // z goes up from the ground, and x along the global X.
        return Ok(if flat {
            [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]]
        } else {
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        });
    };
    let (_, start) = starts(e, member, check.node)?;
    let inward = if start { 1.0 } else { -1.0 };
    // The height of a profile goes along local y.
    Ok(match view {
        Some(View::Face) => [[0.0, 0.0, -inward], [0.0, 1.0, 0.0], [inward, 0.0, 0.0]],
        _ => [[inward, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, inward]],
    })
}

/// Actions of the member on the node, in its local axes, or of the structure on the ground.
fn pairs(
    e: &input::Execution,
    check: &Check,
    name: &str,
    document: &Value,
) -> Result<Vec<Pair>, Failure> {
    match check.member {
        Some(member) => at_end(e, member, check.node, name, document),
        None => reaction(check.node, name, document),
    }
}

fn unknown(what: String) -> Failure {
    EngineError::new("ENG-E-0010", what).into()
}

fn at_end(
    e: &input::Execution,
    member: u32,
    node: u32,
    name: &str,
    document: &Value,
) -> Result<Vec<Pair>, Failure> {
    let (index, start) = starts(e, member, node)?;
    let mut all = forces(document, name, Bar::Member(member, index))?;
    // Each extreme of a spectrum has its own stations.
    let place = if start { 0.0 } else { 1.0 };
    all.retain(|f| f.position == place);
    if all.is_empty() {
        return Err(unknown(format!("{name} has no forces of member {member}.")));
    }
    // The section at the start is that of the member on its node; at the end, the opposite.
    let sign = if start { 1.0 } else { -1.0 };
    let shears = |k: usize| {
        let of = all.iter().map(|f| [f.shear[0], f.shear[1], f.torsion][k]);
        let mut of: Vec<_> = of.collect();
        of.dedup();
        of
    };
    let mut found = Vec::new();
    for [n, my, mz] in all.iter().flat_map(|f| &f.bending) {
        for vy in shears(0) {
            for vz in shears(1) {
                for t in shears(2) {
                    let pair = Pair {
                        force: [*n, vy, vz].map(|v| sign * v),
                        moment: [t, *my, *mz].map(|v| sign * v),
                    };
                    if !found.contains(&pair) {
                        found.push(pair);
                    }
                }
            }
        }
    }
    Ok(found)
}

/// With a spectrum nothing is known to act together, and every corner between the extremes
/// counts.
fn reaction(node: u32, name: &str, document: &Value) -> Result<Vec<Pair>, Failure> {
    let mut sides = Vec::new();
    for (case, _) in results(document, name)? {
        let mut nodes = case["nodes"].as_array().into_iter().flatten();
        let own = nodes.find(|n| n["id"] == node);
        let own = own.ok_or_else(|| unknown(format!("{name} has no reaction of node {node}.")))?;
        sides.push([0, 1, 2, 3, 4, 5].map(|i| -number(&own["reactions"][i])));
    }
    let mut found = Vec::new();
    for corner in 0..1usize << (6 * (sides.len() - 1)) {
        let [fx, fy, fz, mx, my, mz] = [0, 1, 2, 3, 4, 5].map(|i| sides[corner >> i & 1][i]);
        let pair = Pair {
            force: [fx, fy, fz],
            moment: [mx, my, mz],
        };
        if !found.contains(&pair) {
            found.push(pair);
        }
    }
    Ok(found)
}

/// Local axes of a member, and whether it goes along x from a node, 1, or toward it, −1.
fn local(e: &input::Execution, member: u32, node: u32) -> Result<([Vector; 3], f64), Failure> {
    let (index, start) = starts(e, member, node)?;
    let axes = crate::concrete_line::axes(e, index)?;
    if axes.iter().flatten().any(|v| !v.is_finite()) {
        return Err(unknown(format!(
            "member {member} needs an `orientation` that is not along it."
        )));
    }
    Ok((axes, if start { 1.0 } else { -1.0 }))
}

fn global(axes: &[Vector; 3], v: Vector) -> Vector {
    [0, 1, 2].map(|k| axes[0][k] * v[0] + axes[1][k] * v[1] + axes[2][k] * v[2])
}

/// Largest and least value of what the end of a member does to its node, one if they are equal.
fn extremes(
    e: &input::Execution,
    (member, node): (u32, u32),
    name: &str,
    document: &Value,
    read: &dyn Fn(&Pair) -> f64,
) -> Result<Vec<f64>, Failure> {
    let mut values = Vec::new();
    for pair in at_end(e, member, node, name, document)? {
        let value = read(&pair);
        if !values.contains(&value) {
            values.push(value);
        }
    }
    // Only the extremes matter, because the shear of a panel is linear.
    let extreme = |pick: fn(f64, f64) -> f64| values.iter().copied().reduce(pick);
    let mut both: Vec<_> = [extreme(f64::max), extreme(f64::min)]
        .into_iter()
        .flatten()
        .collect();
    both.dedup();
    Ok(both)
}

/// Extremes of the moment of an end on its node about a global direction.
fn about(
    e: &input::Execution,
    end: (u32, u32),
    direction: Vector,
    name: &str,
    document: &Value,
) -> Result<Vec<f64>, Failure> {
    let (axes, _) = local(e, end.0, end.1)?;
    extremes(e, end, name, document, &|p| {
        crate::concrete_line::dot(global(&axes, p.moment), direction)
    })
}

type PanelState = ([f64; 2], f64, Pair);

/// Moments of the beams on a joint, both about the same axis, and the shear of the columns
/// against that of the flanges.
fn panel(
    e: &input::Execution,
    check: &Check,
    name: &str,
    document: &Value,
) -> Result<Vec<PanelState>, Failure> {
    // Axes of the panel: along the first beam, up its height, and across both.
    let (own, inward) = local(e, check.beams[0], check.node)?;
    let along = own[0].map(|v| v * inward);
    let up = own[1];
    let across = crate::concrete_line::cross(along, up);
    let dot = crate::concrete_line::dot;
    // Values of each part that can come at once with any of the others.
    let mut parts: Vec<Vec<f64>> = Vec::new();
    for &beam in &check.beams {
        parts.push(about(e, (beam, check.node), across, name, document)?);
    }
    parts.resize(2, vec![0.0]);
    for &column in &check.columns {
        let (axes, inward) = local(e, column, check.node)?;
        let above = if dot(axes[0], up) * inward > 0.0 {
            1.0
        } else {
            -1.0
        };
        let part = above / check.columns.len() as f64;
        parts.push(extremes(e, (column, check.node), name, document, &|p| {
            part * dot(global(&axes, p.force), along)
        })?);
    }
    parts.resize(4, vec![0.0]);
    let mut found = Vec::new();
    for a in &parts[0] {
        for b in &parts[1] {
            for c in &parts[2] {
                for d in &parts[3] {
                    let shear = c + d;
                    let pair = Pair {
                        force: [shear, 0.0, 0.0],
                        moment: [0.0, 0.0, a + b],
                    };
                    found.push(([*a, *b], shear, pair));
                }
            }
        }
    }
    Ok(found)
}
