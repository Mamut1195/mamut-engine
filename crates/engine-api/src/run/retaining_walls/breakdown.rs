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
        }
        cases.push(case);
    }
    found["cases"] = json!(cases);
    Ok(found)
}
