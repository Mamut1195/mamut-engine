//! `masonry`: walls, whole buildings, infills, and walls that bend out of their plane.
//!
//! Here are the input and its checks, and what turns it into [`engine_design::masonry`]:
//! [`building`] has whole buildings, [`plane`] walls and infills alone, and [`across`] what
//! bends out of its plane. [`crate::run`] writes the results. The method needs no structure.
pub(crate) mod across;
pub(crate) mod building;
pub(crate) mod plane;

use crate::analysis_input::Analysis;
use crate::concrete_sections::{self, unique, within, ShearParts};
use crate::concrete_slabs::fixed_section;
use crate::extensions::{nonempty, optional};
use crate::foundations::{not_negative, positive};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_design::masonry::building as whole;
use engine_design::masonry::demand::Section;
use engine_design::masonry::pier::{shape_factor, Joint, Masonry, Strengthening};
use engine_design::masonry::stiffness::{Elastic, Opening};
use engine_design::section::SectionStrength;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Shape factor of a slender wall: the largest of the usual rule, for when none is given.
const SAFE_SHAPE: f64 = 1.5;
/// Part of the length of a pier by which that of its section may differ, as rounded data.
const ROUNDED: f64 = 0.01;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, default)]
#[derive(Default)]
pub(crate) struct Options {
    masonries: Vec<Object<Material>>,
    pub piers: Vec<Object<plane::Pier>>,
    pub perforated_walls: Vec<Object<plane::PerforatedWall>>,
    pub buildings: Vec<Object<building::Building>>,
    pub infills: Vec<Object<plane::Infill>>,
    pub arches: Vec<Object<across::Arch>>,
    pub panels: Vec<Object<across::Panel>>,
    pub slender_walls: Vec<Object<across::SlenderWall>>,
    pub facades: Vec<Object<across::Facade>>,
    /// Only its materials and sections.
    #[serde(deserialize_with = "optional")]
    concrete_design: Option<Object<concrete_sections::Options>>,
}

/// Each use asks for the fields that it needs.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Material {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    #[serde(default, deserialize_with = "optional")]
    unit_weight: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    modulus: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    shear_modulus: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cohesion: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    friction: Option<f64>,
    /// Largest shear stress over the compressed length, Pa.
    #[serde(default, deserialize_with = "optional")]
    shear_limit: Option<f64>,
    /// Twice the height of a unit over its length, for a crack in steps.
    #[serde(default, deserialize_with = "optional")]
    interlock: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    tension: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    shape_factor: Option<f64>,
    /// Takes the shape factor from the height over the length of each pier.
    #[serde(default)]
    shape_by_ratio: bool,
    #[serde(default, deserialize_with = "optional")]
    crushing: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    factors: Option<Object<Factors>>,
}

/// What multiplies each strength. A mode without its factor is an error, not a 1.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Factors {
    #[serde(default, deserialize_with = "optional")]
    sliding: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    diagonal: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    toe_crushing: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    rocking: Option<f64>,
    /// Of the strut of an infill.
    #[serde(default, deserialize_with = "optional")]
    compression: Option<f64>,
    /// Of an infill against its frame.
    #[serde(default, deserialize_with = "optional")]
    corner: Option<f64>,
}

/// Hole from the start of a wall.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Hole {
    from: f64,
    to: f64,
    #[serde(default)]
    sill: f64,
    head: f64,
}

/// Ties and bars of a pier.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reinforcement {
    #[serde(default, deserialize_with = "optional")]
    pier: Option<usize>,
    #[serde(default, deserialize_with = "optional")]
    section: Option<String>,
    #[serde(default)]
    ties: f64,
    #[serde(default)]
    horizontal: f64,
    #[serde(default)]
    dowels: f64,
    #[serde(default, deserialize_with = "optional")]
    limit: Option<f64>,
}

/// The sections that the walls and their ties name, built once, with what resists their shear.
pub(crate) type Sections = BTreeMap<String, (SectionStrength, Option<ShearParts>)>;

pub(crate) fn section_named<'s>(
    sections: &'s Sections,
    id: &str,
) -> EResult<&'s (SectionStrength, Option<ShearParts>)> {
    let found = sections.get(id);
    found.ok_or_else(|| missing(format!("section {id} is missing.")))
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

impl Hole {
    fn build(&self) -> Opening {
        Opening {
            from: self.from,
            to: self.to,
            sill: self.sill,
            head: self.head,
        }
    }
}

impl Material {
    /// A field that something needs.
    fn need(&self, name: &str, value: Option<f64>) -> EResult<f64> {
        value.ok_or_else(|| missing(format!("masonry {} needs `{name}` here.", self.id)))
    }

    fn factor(&self, name: &str, of: fn(&Factors) -> Option<f64>) -> EResult<f64> {
        let given = self.factors.as_ref().and_then(|f| of(&f.0));
        given.ok_or_else(|| {
            missing(format!(
                "masonry {} needs `factors.{name}` here; it is 1 if its strengths are already reduced.",
                self.id
            ))
        })
    }

    fn shape(&self) -> f64 {
        self.shape_factor.unwrap_or(SAFE_SHAPE)
    }

    fn elastic(&self) -> EResult<Elastic> {
        Ok(Elastic {
            young: self.need("modulus", self.modulus)?,
            shear: self.need("shear_modulus", self.shear_modulus)?,
        })
    }

    /// Masonry of a wall that works in its plane.
    fn in_plane(&self) -> EResult<whole::Material> {
        let joint = Joint {
            cohesion: self.need("cohesion", self.cohesion)?,
            friction: self.need("friction", self.friction)?,
            limit: self.shear_limit,
        };
        Ok(whole::Material {
            joint: match self.interlock {
                Some(interlock) => joint.stepped(interlock)?,
                None => joint,
            },
            tension: self.need("tension", self.tension)?,
            crushing: self.need("crushing", self.crushing)?,
            shape_factor: (!self.shape_by_ratio).then(|| self.shape()),
            elastic: self.elastic().ok(),
            unit_weight: self.unit_weight.unwrap_or(0.0),
            factors: [
                self.factor("sliding", |f| f.sliding)?,
                self.factor("diagonal", |f| f.diagonal)?,
                self.factor("toe_crushing", |f| f.toe_crushing)?,
                self.factor("rocking", |f| f.rocking)?,
            ],
        })
    }

    fn check(&self) -> EResult<()> {
        let above_zero = [
            ("modulus", self.modulus),
            ("shear_modulus", self.shear_modulus),
            ("shear_limit", self.shear_limit),
            ("interlock", self.interlock),
            ("tension", self.tension),
            ("crushing", self.crushing),
        ];
        check(&above_zero, positive, "must be strictly positive")?;
        let from_zero = [
            ("unit_weight", self.unit_weight),
            ("cohesion", self.cohesion),
            ("friction", self.friction),
        ];
        check(&from_zero, not_negative, "cannot be negative")?;
        if self.shape_factor.is_some() && self.shape_by_ratio {
            return Err(invalid(
                "give `shape_factor` or `shape_by_ratio`, not both.",
            ));
        }
        if self.shape_factor.is_some_and(|b| b < 1.0) {
            return Err(invalid(
                "`shape_factor` is the largest shear stress over the mean: at least 1.",
            ));
        }
        if let Some(Object(f)) = &self.factors {
            let factors = [
                ("factors.sliding", f.sliding),
                ("factors.diagonal", f.diagonal),
                ("factors.toe_crushing", f.toe_crushing),
                ("factors.rocking", f.rocking),
                ("factors.compression", f.compression),
                ("factors.corner", f.corner),
            ];
            check(&factors, positive, "must be strictly positive")?;
        }
        Ok(())
    }
}

/// Checks the fields that are there with one rule, naming the one that breaks it.
fn check(fields: &[(&str, Option<f64>)], fits: fn(f64) -> bool, rule: &str) -> EResult<()> {
    let wrong = |(_, value): &&(&str, Option<f64>)| value.is_some_and(|v| !fits(v));
    match fields.iter().find(wrong) {
        Some((name, _)) => Err(invalid(format!("`{name}` {rule}."))),
        None => Ok(()),
    }
}

fn check_factor(factor: f64) -> EResult<()> {
    let factor = [("factor", Some(factor))];
    check(&factor, positive, "must be strictly positive")
}

impl Reinforcement {
    /// For a section of some length that has no others beside it.
    pub fn along<'s>(&self, sections: &'s Sections, length: f64) -> EResult<Strengthening<'s>> {
        if self.pier.is_some() {
            return Err(invalid("`pier` is only for walls with openings."));
        }
        let added = self.build(sections)?;
        check_length(&added, length)?;
        Ok(added)
    }

    fn build<'s>(&self, sections: &'s Sections) -> EResult<Strengthening<'s>> {
        let forces = [
            ("ties", Some(self.ties)),
            ("horizontal", Some(self.horizontal)),
            ("dowels", Some(self.dowels)),
        ];
        check(&forces, not_negative, "cannot be negative")?;
        check(
            &[("limit", self.limit)],
            positive,
            "must be strictly positive",
        )?;
        let section = self.section.as_ref();
        Ok(Strengthening {
            section: section
                .map(|id| section_named(sections, id).map(|(strength, _)| strength))
                .transpose()?,
            ties: self.ties,
            horizontal: self.horizontal,
            dowels: self.dowels,
            limit: self.limit,
        })
    }
}

/// The section of a pier goes along it.
fn check_length(added: &Strengthening<'_>, length: f64) -> EResult<()> {
    let Some(section) = added.section else {
        return Ok(());
    };
    let own = section.height(0.0);
    if (own - length).abs() > ROUNDED * length {
        return Err(invalid(format!(
            "its section is {own:.3} m long along local y, the `height` of a rectangle, and the wall or pier, {length:.3} m."
        )));
    }
    Ok(())
}

impl Options {
    /// Only what `masonry_design` shares.
    pub fn shared(
        masonries: Vec<Object<Material>>,
        infills: Vec<Object<plane::Infill>>,
        concrete_design: Option<Object<concrete_sections::Options>>,
    ) -> Self {
        Self {
            masonries,
            infills,
            concrete_design,
            ..Self::default()
        }
    }

    pub fn infill(&self, id: &str) -> EResult<&plane::Infill> {
        let found = self.infills.iter().find(|i| i.0.id == id);
        let found = found.ok_or_else(|| missing(format!("infill {id} is missing.")))?;
        Ok(&found.0)
    }

    /// A section of wall with its masonry and factors, between floors at some height.
    pub fn section_of(
        &self,
        masonry: &str,
        length: f64,
        thickness: f64,
        height: f64,
    ) -> EResult<(Section, Masonry, [f64; 4])> {
        let material = self.material(masonry)?.in_plane()?;
        let shape = match material.shape_factor {
            Some(given) => given,
            None => shape_factor(height / length)?,
        };
        let masonry = Masonry {
            joint: material.joint,
            tension: material.tension,
            shape_factor: shape,
            crushing: material.crushing,
        };
        Ok((Section { length, thickness }, masonry, material.factors))
    }

    /// Modulus and crushing stress of a wall that bends out of its plane, Pa.
    pub fn strip_of(&self, masonry: &str) -> EResult<(f64, f64)> {
        let own = self.material(masonry)?;
        Ok((
            own.need("modulus", own.modulus)?,
            own.need("crushing", own.crushing)?,
        ))
    }

    /// Checks the materials, the infills, and the sections, and gives these.
    pub fn check_shared(&self) -> EResult<Sections> {
        unique("masonry", self.masonries.iter().map(|m| &m.0.id))?;
        unique("infill", self.infills.iter().map(|i| &i.0.id))?;
        for Object(masonry) in &self.masonries {
            let place = within(format!("masonry {}", masonry.id));
            masonry.check().map_err(place)?;
        }
        if let Some(Object(design)) = &self.concrete_design {
            crate::retaining_walls::check_design(design)
                .map_err(within("concrete_design".into()))?;
        }
        let sections = self.sections().map_err(within("concrete_design".into()))?;
        for Object(infill) in &self.infills {
            let place = within(format!("infill {}", infill.id));
            if !infill.demands.is_empty() {
                return Err(place(invalid(
                    "`demands` come from the analysis here: leave them out.",
                )));
            }
            infill.solve(self).map_err(place)?;
        }
        Ok(sections)
    }

    fn material(&self, id: &str) -> EResult<&Material> {
        let found = self.masonries.iter().find(|m| m.0.id == id);
        let found = found.ok_or_else(|| missing(format!("masonry {id} is missing.")))?;
        Ok(&found.0)
    }

    /// Builds the sections of `concrete_design`.
    pub fn sections(&self) -> EResult<Sections> {
        let mut found = Sections::new();
        if let Some(Object(design)) = &self.concrete_design {
            for Object(section) in &design.sections {
                if section.has_options() {
                    return Err(invalid(format!(
                        "section {}: `options` are not for masonry; give its bars.",
                        section.id
                    )));
                }
                found.insert(section.id.clone(), fixed_section(design, section)?);
            }
        }
        Ok(found)
    }

    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let buildings = self.buildings.iter().map(|b| b.0.rows());
        let piers = self.piers.iter().map(|p| p.0.demands.len());
        let open = self.perforated_walls.iter().map(|w| w.0.rows());
        let slender = self.slender_walls.iter().map(|w| w.0.demands.len());
        let facades = self.facades.iter().map(|f| f.0.rows());
        let all = buildings.chain(piers).chain(open).chain(slender);
        all.chain(facades).fold(0, usize::saturating_add)
    }

    fn check(&self) -> EResult<()> {
        unique("masonry", self.masonries.iter().map(|m| &m.0.id))?;
        unique("pier", self.piers.iter().map(|p| &p.0.id))?;
        unique(
            "perforated wall",
            self.perforated_walls.iter().map(|w| &w.0.id),
        )?;
        unique("building", self.buildings.iter().map(|b| &b.0.id))?;
        unique("infill", self.infills.iter().map(|i| &i.0.id))?;
        unique("arch", self.arches.iter().map(|a| &a.0.id))?;
        unique("panel", self.panels.iter().map(|p| &p.0.id))?;
        unique("slender wall", self.slender_walls.iter().map(|w| &w.0.id))?;
        unique("facade", self.facades.iter().map(|f| &f.0.id))?;
        let asked = [
            self.piers.len(),
            self.perforated_walls.len(),
            self.buildings.len(),
            self.infills.len(),
            self.arches.len(),
            self.panels.len(),
            self.slender_walls.len(),
            self.facades.len(),
        ];
        if asked.iter().all(|count| *count == 0) {
            return Err(invalid(
                "it needs `buildings`, `piers`, `perforated_walls`, `infills`, `arches`, `panels`, `slender_walls`, or `facades`.",
            ));
        }
        for Object(masonry) in &self.masonries {
            let place = within(format!("masonry {}", masonry.id));
            masonry.check().map_err(place)?;
        }
        if let Some(Object(design)) = &self.concrete_design {
            crate::retaining_walls::check_design(design)
                .map_err(within("concrete_design".into()))?;
        }
        let sections = self.sections().map_err(within("concrete_design".into()))?;
        for Object(pier) in &self.piers {
            let place = within(format!("pier {}", pier.id));
            pier.solve(self, &sections).map_err(place)?;
        }
        for Object(wall) in &self.perforated_walls {
            let place = within(format!("perforated wall {}", wall.id));
            wall.solve(self).map_err(place)?;
        }
        for Object(building) in &self.buildings {
            let place = within(format!("building {}", building.id));
            building.check(self, &sections).map_err(place)?;
        }
        for Object(infill) in &self.infills {
            let place = within(format!("infill {}", infill.id));
            infill.solve(self).map_err(place)?;
        }
        for Object(arch) in &self.arches {
            let place = within(format!("arch {}", arch.id));
            arch.solve(self).map_err(place)?;
        }
        for Object(panel) in &self.panels {
            let place = within(format!("panel {}", panel.id));
            panel.solve().map_err(place)?;
        }
        for Object(wall) in &self.slender_walls {
            let place = within(format!("slender wall {}", wall.id));
            wall.check(self).map_err(place)?;
        }
        for Object(facade) in &self.facades {
            let place = within(format!("facade {}", facade.id));
            facade.solve().map_err(place)?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::Masonry {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "masonry requires an empty structural model, cases, and combinations.",
        ));
    }
    options.check().map_err(within("masonry".into()))
}
