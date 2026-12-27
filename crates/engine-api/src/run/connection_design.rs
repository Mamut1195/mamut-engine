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
use crate::input::Object;
use serde_json::Map;

type Vector = [f64; 3];

/// Force and moment that act at the same time.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Pair {
    force: Vector,
    moment: Vector,
}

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
    for piece in pieces
        .values_mut()
        .filter_map(Value::as_array_mut)
        .flatten()
    {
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
    // The piece and the groups that it names.
    let mut piece = piece.clone();
    let mut names: Vec<String> = Vec::new();
    for key in [
        "beam_group",
        "column_group",
        "end_group",
        "web_group",
        "support_group",
    ] {
        names.extend(piece[key].as_str().map(str::to_owned));
    }
    let groups = piece["groups"].as_array().into_iter().flatten();
    names.extend(groups.filter_map(Value::as_str).map(str::to_owned));
    let lugs = piece["lugs"].as_array().into_iter().flatten();
    names.extend(lugs.filter_map(|l| l["group"].as_str()).map(str::to_owned));
    let anchors = piece["anchors"].as_array().into_iter().flatten();
    let washers = anchors.filter_map(|a| a["shear"]["washer_group"].as_str());
    names.extend(washers.map(str::to_owned));
    let actions = states.iter().enumerate().map(|(i, state)| {
        let mut action = state.action.clone();
        action["id"] = json!(i.to_string());
        action
    });
    piece["actions"] = json!(actions.collect::<Vec<_>>());
    let mut pieces = Map::new();
    let groups = options.pieces.get("groups").and_then(Value::as_array);
    let groups = groups.into_iter().flatten();
    let groups: Vec<_> = groups
        .filter(|g| names.iter().any(|n| g["id"] == *n))
        .cloned()
        .collect();
    pieces.insert("groups".into(), json!(groups));
    pieces.insert(list.to_owned(), json!([piece]));
    let every = options.pieces.get("all_limits") == Some(&json!(true));
    pieces.insert("all_limits".into(), json!(every));
    let solved = connections::solve(&Options::read(pieces)?, cancel)?;
    let own = &solved[list][0];
    let place = |action: &Value| action.as_str().and_then(|a| a.parse::<usize>().ok());
    let unstable = own["unstable"]
        .as_array()
        .and_then(|all| place(all.first()?));
    let governing = own.get("governing").and_then(|limit| {
        let index = place(&limit["action"])?;
        Some((index, limit.clone()))
    });
    let mut limits = Vec::new();
    if every {
        let sent = solved["groups"].as_array().into_iter().flatten();
        let sent = sent.filter(|g| g["id"] != own["id"]);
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
            found.push(State { from, pair, action });
        }
    }
    Ok((found, left_out))
}

/// Direction in its plane in which a plate is pulled.
fn direction(piece: &Value) -> [f64; 2] {
    let [x, y] = [0, 1].map(|i| number(&piece["direction"][i]));
    let size = engine_core::math::hypot(x, y);
    [x / size, y / size]
}

/// The action of a list for some forces of the member on the piece, and which of `[force,
/// moment]` it takes.
fn action(list: &str, piece: &Value, pair: &Pair) -> (Value, [[bool; 3]; 2]) {
    let ([fx, fy, fz], [mx, my, mz]) = (pair.force, pair.moment);
    let (yes, no) = (true, false);
    let none = [no; 3];
    match list {
        "groups" => (
            json!({"force": pair.force, "moment": pair.moment}),
            [[yes; 3]; 2],
        ),
        "base_plates" => {
            // As in `connections`: only what the plate has takes shear and torsion.
            let sets = piece["anchors"].as_array().into_iter().flatten();
            let turns = sets.into_iter().any(|set| !set["shear"].is_null());
            let lugs = piece["lugs"].as_array().is_some_and(|l| !l.is_empty());
            let slides = turns || lugs || !piece["friction"].is_null();
            let own = |taken: bool, value: f64| if taken { value } else { 0.0 };
            (
                json!({"force": [own(slides, fx), own(slides, fy), fz],
                    "moment": [mx, my, own(turns, mz)]}),
                [[slides, slides, yes], [yes, yes, turns]],
            )
        }
        // The height of the member goes along y, and the flange under the force across it.
        "web_forces" => (json!({"force": fz}), [[no, no, yes], none]),
        "tube_faces" => (
            json!({"force": fz, "moments": [mx, my]}),
            [[no, no, yes], [yes, yes, no]],
        ),
        // Tension of the member, shear down, and a moment that pulls the top.
        "splices" | "sections" => (
            json!({"axial": fx, "shear": -fy, "moment": -mz}),
            [[yes, yes, no], [no, no, yes]],
        ),
        "joints" => (
            json!({"axial": fx, "moment": -mz}),
            [[yes, no, no], [no, no, yes]],
        ),
        "end_plates" | "column_flanges" => {
            (json!({"moment": (-mz).max(0.0)}), [none, [no, no, yes]])
        }
        "shear_plates" | "double_angles" => (json!({"force": [fx, fy]}), [[yes, yes, no], none]),
        "gussets" | "ties" => (json!({"force": fx}), [[yes, no, no], none]),
        "block_shears" | "whitmore_sections" => {
            let pull = direction(piece);
            let along = fx * pull[0] + fy * pull[1];
            // A force across the pull stays out.
            let taken = [pull[1] == 0.0, pull[0] == 0.0, no];
            // Only a section with its buckling takes a push.
            let pushed = list == "whitmore_sections" && !piece["buckling"].is_null();
            let force = if pushed { along } else { along.max(0.0) };
            (json!({"force": force}), [taken, none])
        }
        // Tees, held bolts, and yield lines: what separates the parts.
        _ => (json!({"force": fz.max(0.0)}), [[no, no, yes], none]),
    }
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
    let local = |member: u32| -> Result<([Vector; 3], f64), Failure> {
        let (index, start) = starts(e, member, check.node)?;
        let axes = crate::concrete_line::axes(e, index)?;
        if axes.iter().flatten().any(|v| !v.is_finite()) {
            return Err(unknown(format!(
                "member {member} needs an `orientation` that is not along it."
            )));
        }
        Ok((axes, if start { 1.0 } else { -1.0 }))
    };
    let (own, inward) = local(check.beams[0])?;
    let along = own[0].map(|v| v * inward);
    let up = own[1];
    let across = crate::concrete_line::cross(along, up);
    let dot = crate::concrete_line::dot;
    let global = |axes: &[Vector; 3], v: Vector| {
        [0, 1, 2].map(|k| axes[0][k] * v[0] + axes[1][k] * v[1] + axes[2][k] * v[2])
    };
    // Values of each part that can come at once with any of the others.
    let ends = |member: u32, read: &dyn Fn(&Pair) -> f64| -> Result<Vec<f64>, Failure> {
        let mut values = Vec::new();
        for pair in at_end(e, member, check.node, name, document)? {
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
    };
    let mut parts: Vec<Vec<f64>> = Vec::new();
    for &beam in &check.beams {
        let (axes, _) = local(beam)?;
        parts.push(ends(beam, &|p| dot(global(&axes, p.moment), across))?);
    }
    parts.resize(2, vec![0.0]);
    for &column in &check.columns {
        let (axes, inward) = local(column)?;
        let above = if dot(axes[0], up) * inward > 0.0 {
            1.0
        } else {
            -1.0
        };
        let part = above / check.columns.len() as f64;
        parts.push(ends(column, &|p| {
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
