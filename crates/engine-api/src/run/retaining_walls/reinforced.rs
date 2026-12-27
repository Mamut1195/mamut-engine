//! Layers of reinforced soil: what each one pulls in each case, and what holds it.
use super::*;
use crate::retaining_walls::reinforced::Reinforcement;
use engine_geo::retaining::reinforced::tilted;

/// The layers, and the cases in which one is not held.
pub(super) fn execute<'a>(
    options: &'a Options,
    wall: &Wall,
    own: &Reinforcement,
    model: &Model,
) -> Result<(Value, Vec<&'a str>), EngineError> {
    let mass = own.mass(wall)?;
    let built = own.built(wall)?;
    let inertia = model.inertia() * mass.active_weight()? / built.len() as f64;
    let states = states(options, model, &own.strength)?;
    let (mut layers, mut fallen) = (Vec::with_capacity(built.len()), Vec::new());
    for (Object(sheet), layer) in own.layers.iter().zip(&built) {
        let coefficient = own.coefficient(&mass, layer.depth);
        let (mut broken, mut torn, mut pulled) = <(Worst, Worst, Worst)>::default();
        for state in &states {
            let factor = |action| state.factors.of(action);
            let load = factor(Action::SurchargeWeight) * wall.backfill.0.surcharge;
            let mut stress = factor(Action::HeelSoil) * layer.pulling + load;
            if own.tilts() {
                let moment = model.behind(layer.depth, factor)?.moment;
                let place = within(format!("case {}, layer at {} m", state.from, layer.depth));
                stress = tilted(stress, wall.heel, moment).map_err(place)?;
            }
            let pull =
                coefficient * stress * layer.spacing + factor(Action::SoilInertia).abs() * inertia;
            let friction = own.pullout(sheet, layer.depth, state.factors.shaken());
            let mut holds = compare(&mut broken, state.from, pull, sheet.strength);
            if let Some(connection) = sheet.connection {
                holds &= compare(&mut torn, state.from, pull, connection);
            }
            let held = friction * layer.holding * layer.embedded;
            holds &= compare(&mut pulled, state.from, pull, held);
            if !holds && !fallen.contains(&state.from) {
                fallen.push(state.from);
            }
        }
        let mut one = json!({"depth": layer.depth, "spacing": layer.spacing,
            "coefficient": coefficient, "active_length": layer.active,
            "embedded_length": layer.embedded});
        broken.write(&mut one, "tension");
        torn.write(&mut one, "connection");
        pulled.write(&mut one, "pullout");
        layers.push(one);
    }
    let mut found = json!({"layers": layers});
    // The mass bends: its force spreads evenly on the part of the base centred on it.
    let mut pressed = Worst::default();
    for state in &states {
        if let Some(contact) = &state.contact {
            let near = contact.resultant[0].min(model.wall.width() - contact.resultant[0]);
            let pressure = state.total.n / (2.0 * near);
            pressed.add(
                pressure,
                || json!({"from": state.from, "pressure": pressure, "width": 2.0 * near}),
            );
        }
    }
    pressed.write(&mut found, "base");
    Ok((found, fallen))
}
