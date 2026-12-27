//! `retainingWalls`: cantilever walls, their cases, and the sections of their concrete.
//!
//! Here are the input and its checks, and in [`ground`] the pressures of the soil.
//! [`crate::run`] compares each wall. The method needs no structure.
mod ground;

use crate::analysis_input::Analysis;
use crate::concrete_members::named;
use crate::concrete_sections::{self, unique, within, Input};
use crate::concrete_slabs::{not_turned, strip_section};
use crate::extensions::{nonempty, optional};
use crate::foundations::{not_negative, positive, ResistanceFactors, Soil};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_geo::retaining::{self, Action, Cause};
use serde::Deserialize;
use std::f64::consts::FRAC_PI_2;

pub(crate) use ground::Model;

/// Thickness that a section may have over that of the wall, as rounded data.
const THICKER: f64 = 1.01;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub walls: Vec<Object<Wall>>,
    pub cases: Vec<Object<Case>>,
    #[serde(default)]
    pub soils: Vec<Object<Soil>>,
    #[serde(default, deserialize_with = "optional")]
    resistance_factors: Option<Object<ResistanceFactors>>,
    /// Only its materials and sections.
    #[serde(default, deserialize_with = "optional")]
    pub concrete_design: Option<Object<concrete_sections::Options>>,
}

/// One factor per action.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Case {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub factors: Object<Factors>,
}

/// An action of a wall without its factor is an error, so that none is forgotten.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Factors {
    #[serde(deserialize_with = "optional")]
    concrete: Option<f64>,
    #[serde(deserialize_with = "optional")]
    heel_soil: Option<f64>,
    #[serde(deserialize_with = "optional")]
    toe_soil: Option<f64>,
    /// Weight of the surcharge on the heel.
    #[serde(deserialize_with = "optional")]
    surcharge_weight: Option<f64>,
    /// Push of the soil.
    #[serde(deserialize_with = "optional")]
    earth: Option<f64>,
    /// Push that the surcharge adds.
    #[serde(deserialize_with = "optional")]
    surcharge: Option<f64>,
    /// Push of the water of both sides.
    #[serde(deserialize_with = "optional")]
    water: Option<f64>,
    /// Push that the earthquake adds.
    #[serde(deserialize_with = "optional")]
    seismic: Option<f64>,
    /// Inertia of the concrete and of the soil above the heel.
    #[serde(deserialize_with = "optional")]
    inertia: Option<f64>,
    #[serde(deserialize_with = "optional")]
    uplift: Option<f64>,
    /// Passive pressure on the key, as a load that bends it.
    #[serde(deserialize_with = "optional")]
    passive: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wall {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub toe: f64,
    pub heel: f64,
    base_thickness: f64,
    stem: Object<Stem>,
    #[serde(default, deserialize_with = "optional")]
    key: Option<Object<Key>>,
    /// Of the concrete, N/m³.
    unit_weight: f64,
    backfill: Object<ground::Backfill>,
    #[serde(default, deserialize_with = "optional")]
    front: Option<Object<ground::Front>>,
    #[serde(default, deserialize_with = "optional")]
    water_unit_weight: Option<f64>,
    /// Pressure of the water under the tips of the toe and of the heel, Pa.
    #[serde(default, deserialize_with = "optional")]
    uplift: Option<[f64; 2]>,
    /// On the vertical plane through the tip of the heel.
    plane_pressure: Object<ground::Theory>,
    /// On the back of the stem; without it, as `plane_pressure`.
    #[serde(default, deserialize_with = "optional")]
    stem_pressure: Option<Object<ground::Theory>>,
    #[serde(default, deserialize_with = "optional")]
    seismic: Option<Object<ground::Seismic>>,
    #[serde(default, deserialize_with = "optional")]
    soil: Option<String>,
    /// Of the base below the ground surface in front, m.
    #[serde(default, deserialize_with = "optional")]
    pub depth: Option<f64>,
    /// Effective vertical stress of the ground in front at the base, Pa.
    #[serde(default, deserialize_with = "optional")]
    pub overburden: Option<f64>,
    /// Cases compared with the ground.
    #[serde(default)]
    pub strength: Vec<String>,
    #[serde(default, deserialize_with = "optional")]
    pub concrete: Option<Object<Concrete>>,
    /// Asks for each action apart, with its pressures.
    #[serde(default)]
    pub breakdown: bool,
    /// Even places along the stem, the toe, and the heel for the forces of each case.
    #[serde(default, deserialize_with = "optional")]
    pub stations: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stem {
    height: f64,
    /// Thickness at the top, m.
    top: f64,
    /// What each face adds to the thickness at the foot, m.
    #[serde(default)]
    front_batter: f64,
    #[serde(default)]
    back_batter: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    from_toe: f64,
    width: f64,
    depth: f64,
}

/// Where the concrete of a wall is compared, and with what.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Concrete {
    pub strength: Vec<String>,
    #[serde(default)]
    pub service: Vec<String>,
    /// Adds the tension of the struts of shear to the bars, there where it is compared.
    #[serde(default)]
    pub shear_tension: bool,
    #[serde(default)]
    stem: Vec<Object<StemCut>>,
    #[serde(default, deserialize_with = "optional")]
    toe: Option<Object<Cut>>,
    #[serde(default, deserialize_with = "optional")]
    heel: Option<Object<Cut>>,
    #[serde(default, deserialize_with = "optional")]
    key: Option<Object<Cut>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StemCut {
    /// Above the base, m.
    #[serde(default)]
    height: f64,
    #[serde(default, deserialize_with = "optional")]
    section: Option<String>,
    #[serde(default)]
    shear_distance: f64,
}

/// At the face of the stem, or at the root of the key.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cut {
    #[serde(default, deserialize_with = "optional")]
    section: Option<String>,
    #[serde(default)]
    shear_distance: f64,
}

/// Section of the concrete of a wall.
#[derive(Clone, Copy)]
pub(crate) struct Part<'a> {
    pub place: Place,
    section: Option<&'a str>,
    /// From the section to where the shear is compared, m.
    pub shear_distance: f64,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Place {
    /// At this height above the base, m.
    Stem(f64),
    Toe,
    Heel,
    Key,
}

impl Place {
    pub fn name(self) -> &'static str {
        match self {
            Self::Stem(_) => "stem",
            Self::Toe => "toe",
            Self::Heel => "heel",
            Self::Key => "key",
        }
    }

    /// Faces of the concrete on the −z and the +z side of its section.
    pub fn faces(self) -> [&'static str; 2] {
        match self {
            Self::Stem(_) | Self::Key => ["front", "back"],
            Self::Toe | Self::Heel => ["bottom", "top"],
        }
    }

    fn describe(self) -> String {
        match self {
            Self::Stem(height) => format!("stem at {height} m"),
            _ => self.name().into(),
        }
    }
}

pub(crate) fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

pub(crate) fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// Checks several fields with one rule, naming the one that breaks it.
fn check(fields: &[(&str, f64)], fits: fn(f64) -> bool, rule: &str) -> EResult<()> {
    match fields.iter().find(|(_, value)| !fits(*value)) {
        Some((name, _)) => Err(invalid(format!("`{name}` {rule}."))),
        None => Ok(()),
    }
}

pub(crate) fn check_positive(fields: &[(&str, f64)]) -> EResult<()> {
    check(fields, positive, "must be strictly positive")
}

pub(crate) fn check_not_negative(fields: &[(&str, f64)]) -> EResult<()> {
    check(fields, not_negative, "cannot be negative")
}

/// As its factor, except that the inertias of the concrete and of the soil share theirs.
pub(crate) fn action_name(action: Action) -> &'static str {
    match action {
        Action::ConcreteInertia => "concrete_inertia",
        Action::SoilInertia => "soil_inertia",
        _ => Factors::default().find(action).0,
    }
}

impl Factors {
    fn find(&self, action: Action) -> (&'static str, Option<f64>) {
        match action {
            Action::Concrete => ("concrete", self.concrete),
            Action::HeelSoil => ("heel_soil", self.heel_soil),
            Action::ToeSoil => ("toe_soil", self.toe_soil),
            Action::SurchargeWeight => ("surcharge_weight", self.surcharge_weight),
            Action::Uplift => ("uplift", self.uplift),
            Action::Push(Cause::Earth) => ("earth", self.earth),
            Action::Push(Cause::Surcharge) => ("surcharge", self.surcharge),
            Action::Push(Cause::Water) => ("water", self.water),
            Action::Push(Cause::Seismic) => ("seismic", self.seismic),
            Action::ConcreteInertia | Action::SoilInertia => ("inertia", self.inertia),
        }
    }

    /// Validation asked for those of every action of the wall.
    pub fn of(&self, action: Action) -> f64 {
        self.find(action).1.unwrap_or(0.0)
    }

    pub fn passive(&self) -> f64 {
        self.passive.unwrap_or(0.0)
    }

    /// Whether the earthquake acts.
    pub fn shaken(&self) -> bool {
        [self.seismic, self.inertia]
            .iter()
            .flatten()
            .any(|f| *f != 0.0)
    }
}

impl Concrete {
    /// Sections to compare: those of the stem in their order, the toe, the heel, and the key.
    pub fn parts(&self) -> Vec<Part<'_>> {
        let stem = self.stem.iter().map(|Object(cut)| Part {
            place: Place::Stem(cut.height),
            section: cut.section.as_deref(),
            shear_distance: cut.shear_distance,
        });
        let others = [
            (Place::Toe, &self.toe),
            (Place::Heel, &self.heel),
            (Place::Key, &self.key),
        ];
        let others = others.into_iter().filter_map(|(place, cut)| {
            cut.as_ref().map(|Object(cut)| Part {
                place,
                section: cut.section.as_deref(),
                shear_distance: cut.shear_distance,
            })
        });
        stem.chain(others).collect()
    }
}

impl<'a> Part<'a> {
    pub fn section<'o>(&self, options: &'o Options) -> EResult<Option<(&'o Input, Design<'o>)>> {
        let Some(id) = self.section else {
            return Ok(None);
        };
        let Some(Object(design)) = &options.concrete_design else {
            return Err(missing("its `section` needs `concrete_design`."));
        };
        Ok(Some((design.section(id)?, design)))
    }

    fn check(&self, options: &Options, wall: &Wall, model: &Model) -> EResult<()> {
        check_not_negative(&[("shear_distance", self.shear_distance)])?;
        let solid = &model.wall;
        let thickness = match self.place {
            Place::Stem(height) => {
                if height > 0.0 && self.shear_distance > 0.0 {
                    return Err(invalid(
                        "`shear_distance` is only for the foot of the stem, which its struts reach; here the shear is that of the section.",
                    ));
                }
                if !(0.0..solid.stem.height).contains(&height) {
                    return Err(invalid("`height` must be in the stem, below its top."));
                }
                solid.stem_thickness(height)
            }
            Place::Toe | Place::Heel => {
                let toe = self.place == Place::Toe;
                if if toe { solid.toe } else { solid.heel } == 0.0 {
                    return Err(invalid("the wall has none."));
                }
                solid.base_thickness
            }
            Place::Key => match (&solid.key, &model.passive) {
                (Some(key), Some(_)) => key.width,
                _ => {
                    return Err(invalid(
                        "it needs the `key` of the wall and `passive` in its `front`.",
                    ))
                }
            },
        };
        let concrete = wall.concrete.as_ref().map(|c| &c.0);
        let (serves, pulls) =
            concrete.map_or((false, false), |c| (!c.service.is_empty(), c.shear_tension));
        let Some((section, design)) = self.section(options)? else {
            if serves || pulls {
                return Err(invalid("`service` and `shear_tension` need its `section`."));
            }
            return Ok(());
        };
        if pulls && !section.resists_shear(1) {
            return Err(invalid(format!(
                "`shear_tension` needs `shear` along z in section {}.",
                section.id
            )));
        }
        let strength = strip_section(design, section, serves)?;
        not_turned(section, &strength, thickness)?;
        let own = strength.height(FRAC_PI_2);
        if own > THICKER * thickness {
            return Err(invalid(format!(
                "section {} is {own:.3} m thick along z, and the wall there, {thickness:.3} m.",
                section.id
            )));
        }
        Ok(())
    }
}

type Design<'o> = &'o concrete_sections::Options;

impl Wall {
    /// The concrete alone.
    fn solid(&self) -> EResult<retaining::Wall> {
        let Object(stem) = &self.stem;
        check_positive(&[
            ("base_thickness", self.base_thickness),
            ("unit_weight", self.unit_weight),
            ("stem.height", stem.height),
            ("stem.top", stem.top),
        ])?;
        check_not_negative(&[
            ("toe", self.toe),
            ("heel", self.heel),
            ("stem.front_batter", stem.front_batter),
            ("stem.back_batter", stem.back_batter),
        ])?;
        if let Some(Object(key)) = &self.key {
            check_positive(&[("key.width", key.width), ("key.depth", key.depth)])?;
            check_not_negative(&[("key.from_toe", key.from_toe)])?;
        }
        let wall = retaining::Wall {
            toe: self.toe,
            heel: self.heel,
            base_thickness: self.base_thickness,
            stem: retaining::Stem {
                height: stem.height,
                top: stem.top,
                front_batter: stem.front_batter,
                back_batter: stem.back_batter,
            },
            key: self.key.as_ref().map(|Object(key)| retaining::Key {
                from_toe: key.from_toe,
                width: key.width,
                depth: key.depth,
            }),
            unit_weight: self.unit_weight,
        };
        wall.plan()?;
        Ok(wall)
    }

    /// Every case that it names, once.
    pub fn cases(&self) -> Vec<String> {
        let concrete = self.concrete.iter();
        let more = concrete.flat_map(|Object(c)| c.strength.iter().chain(&c.service));
        let mut all: Vec<String> = Vec::new();
        for name in self.strength.iter().chain(more) {
            if !all.contains(name) {
                all.push(name.clone());
            }
        }
        all
    }

    pub fn soil<'o>(&self, options: &'o Options) -> EResult<Option<&'o Soil>> {
        let Some(id) = &self.soil else {
            return Ok(None);
        };
        let soil = options.soils.iter().find(|s| s.0.id == *id);
        let soil = soil.ok_or_else(|| missing(format!("soil {id} is missing.")))?;
        Ok(Some(&soil.0))
    }

    fn check(&self, options: &Options, known: &[&str]) -> EResult<()> {
        if self.strength.is_empty() && self.concrete.is_none() {
            return Err(invalid("it needs `strength`, `concrete`, or both."));
        }
        if self
            .stations
            .is_some_and(|n| !self.breakdown || !(2..=101).contains(&n))
        {
            return Err(invalid(
                "`stations` are for `breakdown`, and go from 2 to 101.",
            ));
        }
        let model = self.model()?;
        let mut used = vec![&self.strength];
        if let Some(Object(concrete)) = &self.concrete {
            if concrete.strength.is_empty() {
                return Err(invalid("`concrete` needs `strength`."));
            }
            used.extend([&concrete.strength, &concrete.service]);
        }
        let actions = model.with_loading(|loading| model.wall.base_actions(loading))?;
        let bends = model.wall.key.is_some() && model.passive.is_some();
        for name in used.into_iter().flatten() {
            named(Some(known), std::slice::from_ref(name)).map_err(missing)?;
            let factors = &options.case(name)?.factors.0;
            let mut needed: Vec<_> = actions.iter().map(|a| factors.find(a.action)).collect();
            if bends {
                needed.push(("passive", factors.passive));
            }
            if let Some((action, _)) = needed.iter().find(|(_, factor)| factor.is_none()) {
                return Err(missing(format!(
                    "case {name} has no factor `{action}`, and the wall has that action; 0 leaves it out."
                )));
            }
        }
        let depths = [("depth", self.depth), ("overburden", self.overburden)];
        for (name, value) in depths {
            check_not_negative(&[(name, value.unwrap_or(0.0))])?;
        }
        if let Some(soil) = self.soil(options)? {
            if self.strength.is_empty() {
                return Err(invalid("`soil` needs `strength`."));
            }
            if soil.bearing.is_some() && depths.iter().any(|(_, value)| value.is_none()) {
                return Err(invalid(
                    "the `bearing` of its soil needs `depth` and `overburden`.",
                ));
            }
        }
        if let Some(Object(concrete)) = &self.concrete {
            let parts = concrete.parts();
            if parts.is_empty() {
                return Err(invalid("`concrete` needs `stem`, `toe`, `heel`, or `key`."));
            }
            for (i, part) in parts.iter().enumerate() {
                let place = within(format!("concrete, {}", part.place.describe()));
                if parts[..i].iter().any(|other| other.place == part.place) {
                    return Err(place(invalid("it appears twice.")));
                }
                part.check(options, self, &model).map_err(place)?;
            }
        }
        Ok(())
    }

    /// What was not asked for, or lacks the data to compare it.
    fn unchecked(&self, options: &Options) -> EResult<Vec<String>> {
        let mut left = Vec::new();
        if !self.strength.is_empty() {
            let soil = self.soil(options)?;
            if soil.is_none_or(|s| s.sliding.is_none()) {
                left.push("sliding, without `sliding` in its soil".to_owned());
            }
            if soil.is_none_or(|s| s.bearing.is_none() && s.pressure.is_none()) {
                left.push(
                    "the strength of the ground, without `bearing` or `pressure` in its soil"
                        .to_owned(),
                );
            }
        }
        let Some(Object(concrete)) = &self.concrete else {
            return Ok(left);
        };
        let parts = concrete.parts();
        for part in &parts {
            let place = part.place.describe();
            match part.section(options)? {
                None => left.push(format!("the {place}, without `section`")),
                Some((section, _)) if !section.resists_shear(1) => left.push(format!(
                    "the shear of the {place}, without `shear` along z in section {}",
                    section.id
                )),
                Some(_) => {}
            }
        }
        let has = |name| parts.iter().any(|p| p.place.name() == name);
        for (name, there) in [
            ("stem", true),
            ("toe", self.toe > 0.0),
            ("heel", self.heel > 0.0),
            ("key", self.key.is_some()),
        ] {
            if there && !has(name) {
                left.push(format!("the {name}, which is not in `concrete`"));
            }
        }
        Ok(left)
    }
}

impl Options {
    pub fn case(&self, id: &str) -> EResult<&Case> {
        let found = self.cases.iter().find(|c| c.0.id == id);
        let found = found.ok_or_else(|| missing(format!("case {id} is missing.")))?;
        Ok(&found.0)
    }

    pub fn factors(&self) -> ResistanceFactors {
        let given = self.resistance_factors.as_ref();
        given.map_or_else(ResistanceFactors::default, |f| f.0)
    }

    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let cases = self.walls.iter().map(|Object(w)| {
            let each = w.stations.map_or(1, |n| n.saturating_mul(3));
            let asked = if w.breakdown { w.cases().len() } else { 0 };
            let asked = asked.saturating_mul(each);
            w.strength.len() + asked
        });
        cases.fold(0, usize::saturating_add)
    }

    fn check(&self) -> EResult<()> {
        if self.walls.is_empty() {
            return Err(invalid("it needs at least one of `walls`."));
        }
        unique("wall", self.walls.iter().map(|w| &w.0.id))?;
        unique("case", self.cases.iter().map(|c| &c.0.id))?;
        unique("soil", self.soils.iter().map(|s| &s.0.id))?;
        let known: Vec<_> = self.cases.iter().map(|c| c.0.id.as_str()).collect();
        for Object(soil) in &self.soils {
            let place = within(format!("soil {}", soil.id));
            soil.check(Some(&known)).map_err(&place)?;
            let methods = soil.bearing.iter().flat_map(|b| &b.0.methods);
            if methods.into_iter().any(|m| m == "terzaghi") {
                return Err(place(invalid(
                    "terzaghi does not cover the inclined load of a wall; use meyerhof, hansen, or vesic.",
                )));
            }
        }
        let f = self.factors();
        check_positive(&[
            ("resistance_factors.overturning", f.overturning),
            ("resistance_factors.sliding", f.sliding),
            ("resistance_factors.uplift", f.uplift),
            ("resistance_factors.bearing", f.bearing),
        ])?;
        if let Some(Object(design)) = &self.concrete_design {
            check_design(design).map_err(within("concrete_design".into()))?;
        }
        for Object(wall) in &self.walls {
            wall.check(self, &known)
                .map_err(within(format!("wall {}", wall.id)))?;
        }
        Ok(())
    }

    /// What will not be compared, and a passive pressure that resists too much.
    fn warnings(&self) -> EResult<Vec<(&'static str, String)>> {
        let mut found = Vec::new();
        for Object(wall) in &self.walls {
            let mut warn = |code, text| found.push((code, format!("Wall {}: {text}", wall.id)));
            if let Some(text) = wall.front.as_ref().and_then(|f| f.0.unsafe_passive()) {
                warn("API-W-PASSIVE-FRICTION", text);
            }
            let left = wall.unchecked(self)?;
            if !left.is_empty() {
                let text = format!("not compared: {}.", left.join("; "));
                warn("API-W-UNCHECKED-WALL", text);
            }
        }
        Ok(found)
    }
}

pub(crate) fn check_design(design: &concrete_sections::Options) -> EResult<()> {
    let bare = design.members.is_empty()
        && design.walls.is_empty()
        && design.trusses.is_empty()
        && design.slabs.is_empty()
        && design.footings.is_empty()
        && design.deflections.is_empty()
        && design.capacity_shears.is_empty()
        && design.joints.is_empty();
    if !bare {
        return Err(invalid(
            "here it takes only `concretes`, `steels`, and `sections`.",
        ));
    }
    design.validate()
}

/// Checks the input and returns its warnings, with their codes.
pub(crate) fn validate(e: &Execution) -> EResult<Vec<(&'static str, String)>> {
    let Some(Analysis::RetainingWalls {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(vec![]);
    };
    if e.has_structure() {
        return Err(invalid(
            "retainingWalls requires an empty structural model, cases, and combinations.",
        ));
    }
    let place = within("retainingWalls".into());
    options.check().map_err(&place)?;
    options.warnings().map_err(&place)
}
