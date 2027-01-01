//! Sections of the concrete of a wall, or of a pile cap, per metre: bending with its axial force, shear, and
//! service. Forces are those of [`crate::concrete_sections`]: a tension is positive.
use super::*;
use crate::concrete_sections::{Built, Input};
use crate::retaining_walls::{Concrete, Part, Place};
use crate::run::concrete_choice::{choose, cracks_fit, widest_crack, within_limit, Chosen};
use crate::run::concrete_members::slabs::{pull, resists_shear, shear_strength, width};
use engine_geo::retaining::Slab;
use std::f64::consts::FRAC_PI_2;

/// Moments smaller than this part of the largest one are what rounding leaves.
const LEAST: f64 = 1e-6;

/// Forces on a section in one case.
#[derive(Clone, Copy)]
pub(in crate::run) struct Cut<'a> {
    pub from: &'a str,
    pub axial: f64,
    /// Positive when it stretches the face on the −z side.
    pub moment: f64,
    pub shear: f64,
}

/// Bending to compare, with the shear that pulls the bars there, if any.
#[derive(Clone, Copy)]
struct Bending<'a> {
    cut: Cut<'a>,
    pulls: bool,
}

pub(in crate::run) struct Demands<'a> {
    bending: Vec<Bending<'a>>,
    /// Where the shear is compared.
    shear: Vec<Cut<'a>>,
    service: Vec<Cut<'a>>,
}

impl Cut<'_> {
    /// Side that the moment stretches: −z is 0, and +z, 1.
    fn face(&self) -> usize {
        usize::from(self.moment < 0.0)
    }

    /// `[N, My, Mz]` on a section of this width, with a tension per metre more.
    fn force(&self, width: f64, tension: f64) -> [f64; 3] {
        [(self.axial + tension) * width, -self.moment * width, 0.0]
    }

    fn record(&self, faces: [&str; 2]) -> Value {
        let mut record = json!({"face": faces[self.face()], "from": self.from,
            "moment": self.moment.abs()});
        if self.axial != 0.0 {
            record["axial"] = json!(self.axial);
        }
        record
    }
}

impl Bending<'_> {
    /// What the struts of the shear give to the bars, per metre.
    fn tension(&self, parts: &Built) -> Result<f64, EngineError> {
        if self.pulls {
            pull(parts, self.cut.shear.abs())
        } else {
            Ok(0.0)
        }
    }

    fn share(&self, parts: &Built) -> Result<f64, EngineError> {
        let force = self.cut.force(width(parts), self.tension(parts)?);
        strength(parts)?.utilization(force)
    }

    /// Moment that the section resists on the face with this axial force and tension.
    fn resisted(&self, parts: &Built) -> Result<f64, EngineError> {
        let width = width(parts);
        let [axial, ..] = self.cut.force(width, self.tension(parts)?);
        let toward = [FRAC_PI_2, -FRAC_PI_2][self.cut.face()];
        let point = strength(parts)?.strength_toward(axial, toward)?;
        Ok(point.map_or(0.0, |p| (-toward.signum() * p.force[1] / width).max(0.0)))
    }
}

fn strength(parts: &Built) -> Result<&engine_design::section::SectionStrength, EngineError> {
    let strength = parts.strength.as_ref();
    strength.ok_or_else(|| EngineError::new("ENG-E-0012", "A wall section has no strength."))
}

/// One record per section, and the cases that the ground does not balance.
pub(super) fn execute<'a>(
    options: &'a Options,
    asked: &Concrete,
    model: &Model,
    place: &dyn Fn(EngineError) -> EngineError,
    cancel: &CancelToken,
) -> Result<(Vec<Value>, Vec<&'a str>), Failure> {
    let strength = states(options, model, &asked.strength).map_err(place)?;
    let service = states(options, model, &asked.service).map_err(place)?;
    let mut parts = Vec::new();
    for part in asked.parts() {
        cancel.check()?;
        let demands = demands(model, &part, asked.shear_tension, &strength, &service);
        let demands = demands.map_err(place)?;
        let mut record = json!({"part": part.place.name()});
        if let Place::Stem(height) = part.place {
            record["height"] = json!(height);
        }
        // Nothing says what bars the base needs when the ground holds none of the cases.
        let falls = matches!(part.place, Place::Toe | Place::Heel)
            && !strength.is_empty()
            && strength.iter().all(|s| s.contact.is_none());
        let section = part.section(options).map_err(place)?;
        let compared = Compared {
            name: part.place.name(),
            section: section.filter(|_| !falls),
            faces: part.place.faces(),
        };
        compare(&mut record, compared, &demands, place, cancel)?;
        parts.push(record);
    }
    let all = strength.iter().chain(&service);
    let fallen = all.filter(|s| s.contact.is_none()).map(|s| s.from);
    Ok((parts, fallen.collect()))
}

/// Forces on the section of a part, or at this distance from it; `None` for the base in a
/// case that the ground does not balance.
fn cut<'a>(
    model: &Model,
    state: &State<'a>,
    place: Place,
    away: f64,
) -> Result<Option<Cut<'a>>, EngineError> {
    let wall = &model.wall;
    let factor = |action| state.factors.of(action);
    let mut cut = Cut {
        from: state.from,
        axial: 0.0,
        moment: 0.0,
        shear: 0.0,
    };
    let slab = match place {
        Place::Stem(height) => {
            let depth = (wall.stem.height - height - away).max(0.0);
            for a in model.with_loading(|loading| wall.stem_actions(loading, depth))? {
                let factor = factor(a.action);
                cut.axial -= factor * a.axial;
                cut.moment -= factor * a.moment;
                cut.shear += factor * a.shear;
            }
            return Ok(Some(cut));
        }
        Place::Key => {
            let load = model.on_key(away, state.factors.shaken())?;
            cut.moment = state.factors.passive() * load.moment;
            cut.shear = state.factors.passive() * load.force;
            return Ok(Some(cut));
        }
        Place::Propped(_) => return Ok(None),
        Place::Toe => Slab::Toe,
        Place::Heel => Slab::Heel,
    };
    let Some(contact) = &state.contact else {
        return Ok(None);
    };
    let length = if slab == Slab::Toe {
        wall.toe
    } else {
        wall.heel
    };
    if away >= length {
        return Ok(Some(cut));
    }
    for a in model.with_loading(|loading| wall.slab_actions(loading, slab, away))? {
        cut.moment += factor(a.action) * a.load.moment;
        cut.shear += factor(a.action) * a.load.force;
    }
    let ground = wall.slab_contact(contact.plane, slab, away)?;
    let key = state.factors.passive() * model.on_key(0.0, state.factors.shaken())?.moment;
    cut.moment += ground.moment + wall.slab_key_moment(slab, away, key)?;
    cut.shear += ground.force;
    Ok(Some(cut))
}

fn demands<'a>(
    model: &Model,
    part: &Part<'_>,
    shear_tension: bool,
    strength: &[State<'a>],
    service: &[State<'a>],
) -> Result<Demands<'a>, EngineError> {
    let cuts = |states: &[State<'a>], away| {
        let all = states.iter().map(|s| cut(model, s, part.place, away));
        all.filter_map(Result::transpose)
            .collect::<Result<Vec<_>, _>>()
    };
    let shear = cuts(strength, part.shear_distance)?;
    let bending = cuts(strength, 0.0)?;
    Ok(gather(bending, shear, cuts(service, 0.0)?, shear_tension))
}

/// `shear` has the forces where the shear is compared.
pub(in crate::run) fn gather<'a>(
    bending: Vec<Cut<'a>>,
    shear: Vec<Cut<'a>>,
    mut service: Vec<Cut<'a>>,
    shear_tension: bool,
) -> Demands<'a> {
    let still = |cut| Bending { cut, pulls: false };
    let mut bending: Vec<_> = bending.into_iter().map(still).collect();
    if shear_tension {
        let pulled = shear.iter().filter(|cut| cut.shear != 0.0);
        bending.extend(pulled.map(|&cut| Bending { cut, pulls: true }));
    }
    let most = |cuts: &mut dyn Iterator<Item = &Cut<'_>>| {
        LEAST * cuts.fold(0.0, |most: f64, cut| most.max(cut.moment.abs()))
    };
    let (least, in_service) = (
        most(&mut bending.iter().map(|b| &b.cut)),
        most(&mut service.iter()),
    );
    bending.retain(|b| b.pulls || b.cut.moment.abs() > least);
    service.retain(|cut| cut.moment.abs() > in_service);
    Demands {
        bending,
        shear,
        service,
    }
}

/// A section, called `name`, and its faces on the −z and the +z side.
#[derive(Clone, Copy)]
pub(in crate::run) struct Compared<'a> {
    pub name: &'a str,
    pub section: Option<(&'a Input, &'a crate::concrete_sections::Options)>,
    pub faces: [&'a str; 2],
}

/// Adds to a record what the section resists of each demand.
pub(in crate::run) fn compare(
    record: &mut Value,
    part: Compared<'_>,
    demands: &Demands<'_>,
    place: &dyn Fn(EngineError) -> EngineError,
    cancel: &CancelToken,
) -> Result<(), Failure> {
    let sheared = demands.shear.iter().max_by(|a, b| {
        // The first of two equal ones, as in the other checks.
        let order = a.shear.abs().total_cmp(&b.shear.abs());
        order.then(std::cmp::Ordering::Greater)
    });
    let chosen = match part.section {
        Some((input, design)) => {
            record["section"] = json!(input.id);
            let shear = sheared.map_or(0.0, |cut| cut.shear.abs());
            Some((input, reinforce(design, input, demands, shear, cancel)?))
        }
        None => None,
    };
    if let Some((
        _,
        Chosen {
            record: Some(options),
            ..
        },
    )) = &chosen
    {
        record["chosen"] = options.clone();
    }
    let parts = chosen.as_ref().map(|(_, chosen)| &chosen.parts);
    let faces = part.faces;
    let mut bent = <[Worst; 2]>::default();
    for bending in &demands.bending {
        let cut = &bending.cut;
        let entry = |more: Option<(f64, f64, f64)>| {
            let mut entry = cut.record(faces);
            if let Some((share, tension, resisted)) = more {
                if tension > 0.0 {
                    entry["tension"] = json!(tension);
                }
                entry["resisted"] = json!(resisted);
                entry["utilization"] = json!(share);
            }
            entry
        };
        let worst = &mut bent[cut.face()];
        let Some(parts) = parts else {
            if !bending.pulls {
                worst.add(cut.moment.abs(), || entry(None));
            }
            continue;
        };
        let resisted = bending.resisted(parts).map_err(place)?;
        if resisted <= 0.0 && cut.moment != 0.0 && !bending.pulls {
            let text = format!(
                "{}: its section resists nothing with its {} face stretched.",
                part.name,
                faces[cut.face()]
            );
            return Err(place(EngineError::new("ENG-E-0010", text)).into());
        }
        let share = bending.share(parts).map_err(place)?;
        let tension = bending.tension(parts).map_err(place)?;
        worst.add(share, || entry(Some((share, tension, resisted))));
    }
    let bent = bent.into_iter().filter_map(|w| Some(w.0?.1));
    record["bending"] = json!(bent.collect::<Vec<_>>());
    if let Some(cut) = sheared {
        let force = cut.shear.abs();
        record["shear"] = json!({"from": cut.from, "force": force});
        let resisted = parts.map(shear_strength).transpose().map_err(place)?;
        if let Some(resisted) = resisted.flatten() {
            record["shear"]["resisted"] = json!(resisted);
            record["shear"]["utilization"] = json!(force / resisted);
        }
    }
    if let Some((input, chosen)) = &chosen {
        service(record, input, &chosen.parts, demands, faces).map_err(place)?;
    }
    Ok(())
}

fn service(
    record: &mut Value,
    input: &Input,
    parts: &Built,
    demands: &Demands<'_>,
    faces: [&str; 2],
) -> Result<(), EngineError> {
    let (Some(section), Some(Object(limits))) = (&parts.service, &input.service) else {
        return Ok(());
    };
    let (mut concrete, mut steel, mut cracks) = <(Worst, Worst, Worst)>::default();
    for cut in &demands.service {
        let state = section.service_state(cut.force(width(parts), 0.0))?;
        let entry = |key: &str, value: f64| {
            let mut entry = cut.record(faces);
            entry[key] = json!(value);
            entry
        };
        let stresses = state.concrete_stress.iter();
        let most = stresses.fold(0.0, |m: f64, s| m.max(*s));
        concrete.add(most, || entry("stress", most));
        let most = state.bars.iter().fold(0.0, |m: f64, b| m.max(b[1]));
        steel.add(most, || entry("stress", most));
        if let Some(width) = widest_crack(limits, section, &state)? {
            cracks.add(width, || entry("width", width));
        }
    }
    concrete.write(record, "concrete_stress");
    steel.write(record, "steel_stress");
    cracks.write(record, "crack_width");
    Ok(())
}

/// The section, with the least stirrups and bars that resist if it has options.
fn reinforce(
    design: &crate::concrete_sections::Options,
    input: &Input,
    demands: &Demands<'_>,
    shear: f64,
    cancel: &CancelToken,
) -> Result<Chosen, Failure> {
    let asked = input.service.as_ref().map(|s| &s.0);
    choose(
        design,
        input,
        cancel,
        |parts| resists_shear(parts, shear),
        |parts| {
            for bending in &demands.bending {
                if !within_limit(bending.share(parts), 1.0)? {
                    return Ok(false);
                }
            }
            for cut in &demands.service {
                if !cracks_fit(asked, parts, cut.force(width(parts), 0.0))? {
                    return Ok(false);
                }
            }
            Ok(true)
        },
    )
}
