//! What a wall with counterforts gives to its reinforcement: moments of the stem and of the heel
//! between them, forces of a counterfort, and what pulls both slabs from it.
use super::*;
use engine_core::math;
use engine_geo::earth_pressure::Cut;
use engine_geo::retaining::panel::{Moments, Panel};
use engine_geo::retaining::{self, Slab};

/// Part of the length of a slab over which its load is averaged.
const SHORT: f64 = 1e-3;
/// Places of the heel where its load is looked for.
const PLACES: usize = 20;

pub(super) fn execute(
    record: &mut Value,
    wall: &Wall,
    model: &Model,
    states: &[State<'_>],
) -> Result<(), EngineError> {
    let (Some(Object(asked)), Some(built)) = (&wall.counterforts, model.wall.counterforts) else {
        return Ok(());
    };
    let solid = &model.wall;
    // Between them the heel carries the soil alone.
    let between = retaining::Wall {
        counterforts: None,
        ..solid.clone()
    };
    let clear = built.spacing - built.thickness;
    let height = solid.stem.height;
    let panel = |height| Panel {
        width: clear,
        height,
        poisson: asked.poisson,
    };
    let mut stem = <[Worst; 4]>::default();
    let mut heel = <[Worst; 4]>::default();
    let mut pulled = Worst::default();
    let mut cuts: Vec<Worst> = asked.heights.iter().map(|_| Worst::default()).collect();
    for state in states {
        let from = state.from;
        // The horizontal push; the weights stay in the plane of the stem.
        let push = |depth: f64| across_stem(model, state, depth);
        let found = panel(height).moments(push)?;
        add(&mut stem, from, found, ["back", "front"], |depth| {
            ("height", height - depth)
        });
        for (worst, h) in cuts.iter_mut().zip(&asked.heights) {
            let [axial, shear, moment] = in_stem(model, state, *h)?.map(|v| v * built.spacing);
            let step = SHORT * height;
            let (low, high) = ((*h - step).max(0.0), (*h + step).min(height));
            let load = (push(height - low)?.force - push(height - high)?.force) / (high - low);
            worst.add(moment.abs(), || {
                json!({"height": h, "depth": solid.counterfort_depth(*h), "from": from,
                    "moment": moment, "shear": shear, "compression": axial, "pull": load * clear})
            });
        }
        let Some(contact) = &state.contact else {
            continue;
        };
        // Downward on the part of the heel within a distance of its tip.
        let down = |from_tip: f64| -> Result<Cut, EngineError> {
            let away = (solid.heel - from_tip).max(0.0);
            let ground = solid.slab_contact(contact.plane, Slab::Heel, away)?;
            let mut cut = Cut {
                force: -ground.force,
                moment: -ground.moment,
            };
            for a in
                model.with_loading(|loading| between.slab_actions(loading, Slab::Heel, away))?
            {
                let factor = state.factors.of(a.action);
                cut.force -= factor * a.load.force;
                cut.moment -= factor * a.load.moment;
            }
            Ok(cut)
        };
        let found = panel(solid.heel).moments(down)?;
        add(&mut heel, from, found, ["top", "bottom"], |depth| {
            ("from_stem", solid.heel - depth)
        });
        for k in 0..PLACES {
            let middle = (k as f64 + 0.5) / PLACES as f64 * solid.heel;
            let half = SHORT * solid.heel;
            let load = (down(middle + half)?.force - down(middle - half)?.force) / (2.0 * half);
            pulled.add(
                load,
                || json!({"from": from, "pull": load * clear, "from_stem": solid.heel - middle}),
            );
        }
    }
    let list = |worst: &mut dyn Iterator<Item = Worst>| -> Vec<Value> {
        worst.filter_map(|w| Some(w.0?.1)).collect()
    };
    let mut found = json!({
        "stem": list(&mut stem.into_iter()),
        "heel": list(&mut heel.into_iter()),
        "sections": list(&mut cuts.into_iter()),
    });
    pulled.write(&mut found, "heel_pull");
    record["counterforts"] = found;
    Ok(())
}

/// Horizontal force on the stem above a depth from its top, and its moment there, with factors.
fn across_stem(model: &Model, state: &State<'_>, depth: f64) -> Result<Cut, EngineError> {
    let stem = model.wall.stem.height;
    let mut sum = Cut::ZERO;
    model.with_loading(|loading| {
        let buried = (depth - (stem - loading.fill.height)).max(0.0);
        for push in loading.stem {
            let cut = push.thrust.above(buried)?;
            let factor = state.factors.of(Action::Push(push.cause)) * math::cos(push.inclination);
            sum.force += factor * cut.force;
            sum.moment += factor * cut.moment;
        }
        for a in model.wall.stem_actions(loading, depth.min(stem))? {
            if a.action == Action::ConcreteInertia {
                sum.force += state.factors.of(a.action) * a.shear;
                sum.moment += state.factors.of(a.action) * a.moment;
            }
        }
        Ok(sum)
    })
}

/// Keeps the largest moments of a slab. `faces` are the one that a moment on a held edge
/// stretches and the opposite one, and `place` turns a distance from the free end into a field.
fn add(
    worst: &mut [Worst; 4],
    from: &str,
    found: Moments,
    faces: [&str; 2],
    place: impl Fn(f64) -> (&'static str, f64),
) {
    let all = [
        ("counterfort", found.counterfort),
        ("middle", found.middle),
        ("foot", found.foot),
        ("along", found.height),
    ];
    for (worst, (name, largest)) in worst.iter_mut().zip(all) {
        let moment = largest.moment;
        if moment != 0.0 {
            worst.add(moment.abs(), || {
                let (key, at) = place(largest.depth);
                json!({"place": name, "from": from, "moment": moment.abs(),
                    "face": faces[usize::from(moment > 0.0)], key: at})
            });
        }
    }
}
