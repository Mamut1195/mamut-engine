//! Sections of the stem without bars: how far the force is from the middle, stresses, and shear.
use super::*;
use engine_geo::retaining::joint;

/// Adds `joints`, and returns the cases that a section cannot balance.
pub(super) fn execute<'a>(
    record: &mut Value,
    wall: &Wall,
    model: &Model,
    states: &[State<'a>],
) -> Result<Vec<&'a str>, EngineError> {
    let (mut found, mut fallen) = (Vec::with_capacity(wall.joints.len()), Vec::new());
    for Object(asked) in &wall.joints {
        let thickness = model.wall.stem_thickness(asked.height);
        let mut one = json!({"height": asked.height, "thickness": thickness});
        let (mut away, mut pressed, mut pulled, mut sheared) =
            <(Worst, Worst, Worst, Worst)>::default();
        for state in states {
            let from = state.from;
            let [axial, shear, moment] = in_stem(model, state, asked.height)?;
            let place = within(format!("joint at {} m, case {from}", asked.height));
            let section = joint(thickness, axial, moment).map_err(place)?;
            let e = section.eccentricity;
            let mut stands = true;
            let (most, length) = match (asked.tension, section.opened) {
                (Some(_), _) => (section.whole[0].max(section.whole[1]), thickness),
                (None, Some(opened)) => opened,
                (None, None) => {
                    fallen.push(from);
                    continue;
                }
            };
            away.add(
                e.abs(),
                || json!({"from": from, "eccentricity": e, "length": length}),
            );
            let stress = |stress: f64, resisted: Option<f64>| {
                let mut entry = json!({"from": from, "stress": stress});
                if let Some(resisted) = resisted {
                    entry["resisted"] = json!(resisted);
                    entry["utilization"] = json!(stress / resisted);
                }
                entry
            };
            if most > 0.0 {
                pressed.add(most, || stress(most, asked.compression));
            }
            let pull = -section.whole[0].min(section.whole[1]);
            if let (Some(resisted), true) = (asked.tension, pull > 0.0) {
                if resisted > 0.0 {
                    pulled.add(pull, || stress(pull, asked.tension));
                } else {
                    stands = false;
                }
            }
            let resisted = asked.friction * axial.max(0.0) + asked.cohesion * length;
            stands &= compare(&mut sheared, from, shear.abs(), resisted);
            if !stands {
                fallen.push(from);
            }
        }
        away.write(&mut one, "eccentricity");
        pressed.write(&mut one, "compression");
        pulled.write(&mut one, "tension");
        sheared.write(&mut one, "shear");
        found.push(one);
    }
    if !found.is_empty() {
        record["joints"] = json!(found);
    }
    Ok(fallen)
}
