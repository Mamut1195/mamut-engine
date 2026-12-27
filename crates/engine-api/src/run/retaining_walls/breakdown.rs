//! What `breakdown` asks for: each action on a wall without its factor, its pressures along both
//! faces, and what they add up to in each case.
use super::*;
use crate::retaining_walls::action_name;
use engine_geo::retaining::{BaseAction, Slab, StemAction};

const SLABS: [(&str, Slab); 2] = [("toe", Slab::Toe), ("heel", Slab::Heel)];

pub(super) fn execute(options: &Options, wall: &Wall, model: &Model) -> Result<Value, EngineError> {
    let solid = &model.wall;
    let base = model.with_loading(|loading| solid.base_actions(loading))?;
    let foot = model.with_loading(|loading| solid.stem_actions(loading, solid.stem.height))?;
    let mut found = json!({
        "base": base.iter().map(|a: &BaseAction| json!({"action": action_name(a.action),
            "vertical": a.vertical, "restoring": a.restoring, "horizontal": a.horizontal,
            "overturning": a.overturning})).collect::<Vec<_>>(),
        "stem": foot.iter().map(|a: &StemAction| json!({"action": action_name(a.action),
            "compression": a.axial, "shear": a.shear, "moment": a.moment})).collect::<Vec<_>>(),
        "pressures": model.pressures(),
    });
    let slabs = SLABS.into_iter().filter(|(_, slab)| {
        let length = match slab {
            Slab::Toe => solid.toe,
            Slab::Heel => solid.heel,
        };
        length > 0.0
    });
    let mut loads = Vec::with_capacity(2);
    for (name, slab) in slabs {
        let actions = model.with_loading(|loading| solid.slab_actions(loading, slab, 0.0))?;
        found[name] = actions
            .iter()
            .map(|a| {
                json!({"action": action_name(a.action), "force": a.load.force,
                    "moment": a.load.moment})
            })
            .collect();
        loads.push((name, slab, actions));
    }
    // Along each part, from its foot at the stem to its free end.
    let count = wall.stations.unwrap_or(0);
    let even = |length: f64| (0..count).map(move |i| length * i as f64 / (count - 1) as f64);
    let height = solid.stem.height;
    let mut up = Vec::with_capacity(count);
    for from in even(height) {
        let depth = height - from;
        let own = model.with_loading(|loading| solid.stem_actions(loading, depth))?;
        up.push((from, own));
    }
    let mut out = Vec::with_capacity(2 * count);
    for (name, slab, _) in &loads {
        let length = match slab {
            Slab::Toe => solid.toe,
            Slab::Heel => solid.heel,
        };
        for from in even(length) {
            let own = model.with_loading(|loading| solid.slab_actions(loading, *slab, from))?;
            out.push((*name, *slab, from, own));
        }
    }
    let mut cases = Vec::new();
    for state in states(options, model, &wall.cases())? {
        let factor = |action| state.factors.of(action);
        let mut stem = [0.0; 3];
        for a in &foot {
            let f = factor(a.action);
            for (sum, own) in stem.iter_mut().zip([a.axial, a.shear, a.moment]) {
                *sum += f * own;
            }
        }
        let mut case = json!({"case": state.from, "vertical": state.total.n,
            "moment": state.total.my, "horizontal": state.horizontal,
            "stem": {"compression": stem[0], "shear": stem[1], "moment": stem[2]}});
        // The ends of the metre of wall are not edges; the one with the least x is the toe.
        let edges = solid.plan()?.overturning(&state.loads)?;
        for edge in edges.iter().filter(|edge| edge.from[0] == edge.to[0]) {
            let tip = if edge.from[0] == 0.0 { "toe" } else { "heel" };
            case["overturning"][tip] =
                json!({"demand": edge.overturning, "resisting": edge.resisting});
        }
        if count > 0 {
            let rows = up.iter().map(|(from, actions)| {
                let mut sum = [0.0; 3];
                for a in actions {
                    let f = factor(a.action);
                    for (sum, own) in sum.iter_mut().zip([a.axial, a.shear, a.moment]) {
                        *sum += f * own;
                    }
                }
                json!({"height": from, "compression": sum[0], "shear": sum[1], "moment": sum[2]})
            });
            case["stem_stations"] = rows.collect();
        }
        if let Some(contact) = &state.contact {
            let shaken = state.factors.shaken();
            let key = state.factors.passive() * model.on_key(0.0, shaken)?.moment;
            case["plane"] = json!([contact.plane.a, contact.plane.b]);
            for (name, slab, actions) in &loads {
                let ground = solid.slab_contact(contact.plane, *slab, 0.0)?;
                let bend = solid.slab_key_moment(*slab, 0.0, key)?;
                let (mut force, mut moment) = (ground.force, ground.moment + bend);
                for a in actions {
                    force += factor(a.action) * a.load.force;
                    moment += factor(a.action) * a.load.moment;
                }
                case[*name] = json!({
                    "contact": {"force": ground.force, "moment": ground.moment},
                    "key_moment": bend,
                    "total": {"force": force, "moment": moment}});
            }
            let mut rows: [Vec<Value>; 2] = Default::default();
            for (name, slab, from, actions) in &out {
                let ground = solid.slab_contact(contact.plane, *slab, *from)?;
                let bend = solid.slab_key_moment(*slab, *from, key)?;
                let (mut force, mut moment) = (ground.force, ground.moment + bend);
                for a in actions {
                    force += factor(a.action) * a.load.force;
                    moment += factor(a.action) * a.load.moment;
                }
                rows[usize::from(*name == "heel")]
                    .push(json!({"from_face": from, "force": force, "moment": moment}));
            }
            for (name, rows) in ["toe_stations", "heel_stations"].into_iter().zip(rows) {
                if !rows.is_empty() {
                    case[name] = json!(rows);
                }
            }
        }
        cases.push(case);
    }
    found["cases"] = json!(cases);
    Ok(found)
}
