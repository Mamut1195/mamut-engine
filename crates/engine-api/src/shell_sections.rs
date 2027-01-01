//! Sections of walls and slabs (`model.shell_sections` and `model.shell_materials`): made of
//! plies, ribbed, given by their stiffness, or of concrete that cracks with bars that yield.
use crate::extensions::{optional, Law};
use crate::input::{Execution, Object};
use crate::shells::Input as Shell;
use engine_core::{EResult, EngineError};
use engine_elements_shell::reinforced::{BarLayer, ReinforcedSection, ReinforcedShell};
use engine_elements_shell::section::{
    AreaMass, Deck, Faced, FreeStrain, Laminate, Orthotropic, Ply, Rib, RibbedSlab, Stiffness,
};
use engine_elements_shell::ShellElement;
use engine_laws::plane::CrackedConcreteParams;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Material {
    pub id: String,
    /// Along the direction 1, or in every one without `modulus_across`.
    modulus: f64,
    #[serde(default, deserialize_with = "optional")]
    modulus_across: Option<f64>,
    #[serde(default)]
    poisson: f64,
    #[serde(default, deserialize_with = "optional")]
    shear_modulus: Option<f64>,
    /// `[G13, G23]`.
    #[serde(default, deserialize_with = "optional")]
    transverse_shear: Option<[f64; 2]>,
    #[serde(default)]
    density: f64,
    /// Along 1 and 2, 1/K.
    #[serde(default, deserialize_with = "optional")]
    expansion: Option<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Section {
    pub id: String,
    #[serde(default)]
    layers: Vec<Object<Layer>>,
    /// Height of the −z face over the nodes; by default the layers are centered.
    #[serde(default, deserialize_with = "optional")]
    bottom: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    ribbed: Option<Object<Ribbed>>,
    #[serde(default, deserialize_with = "optional")]
    stiffness: Option<Object<Given>>,
    #[serde(default, deserialize_with = "optional")]
    pub reinforced: Option<Object<Reinforced>>,
}

/// Concrete that cracks and crushes, centered on the nodes, with layers of bars that yield.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reinforced {
    thickness: f64,
    strips: usize,
    concrete: Object<Concrete>,
    #[serde(default, deserialize_with = "optional")]
    crushing_length: Option<f64>,
    #[serde(default)]
    pub bars: Vec<Object<Bars>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Concrete {
    fc: f64,
    ec0: f64,
    fcu: f64,
    ecu: f64,
    #[serde(default)]
    ft: f64,
    #[serde(default)]
    fracture_energy: f64,
    #[serde(default)]
    density: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bars {
    pub law: String,
    area: f64,
    z: f64,
    #[serde(default)]
    angle: f64,
}

/// Strips of one section. Memory and time are proportional to them.
const MAX_STRIPS: usize = 100;

impl Reinforced {
    fn build(&self, laws: &[Law]) -> EResult<ReinforcedSection> {
        if self.strips > MAX_STRIPS {
            return Err(invalid(format!("it takes at most {MAX_STRIPS} strips.")));
        }
        let c = &self.concrete.0;
        let mut bars = Vec::with_capacity(self.bars.len());
        for Object(bar) in &self.bars {
            let law = laws.iter().find(|law| law.name == bar.law);
            let law = law.ok_or_else(|| {
                EngineError::new("ENG-E-0003", format!("missing law {}.", bar.law))
            })?;
            bars.push(BarLayer {
                law: law.build()?,
                area: bar.area,
                z: bar.z,
                angle: bar.angle,
            });
        }
        Ok(ReinforcedSection {
            concrete: CrackedConcreteParams {
                fc: c.fc,
                ec0: c.ec0,
                fcu: c.fcu,
                ecu: c.ecu,
                ft: c.ft,
                fracture_energy: c.fracture_energy,
            },
            crushing_length: self.crushing_length.unwrap_or(self.thickness),
            thickness: self.thickness,
            strips: self.strips,
            density: c.density,
            bars,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    material: String,
    thickness: f64,
    #[serde(default)]
    angle: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ribbed {
    slab: Object<Layer>,
    #[serde(default, deserialize_with = "optional")]
    ribs_x: Option<Object<Ribs>>,
    #[serde(default, deserialize_with = "optional")]
    ribs_y: Option<Object<Ribs>>,
    #[serde(default, deserialize_with = "optional")]
    deck: Option<Object<Sheet>>,
    #[serde(default)]
    middle: f64,
    #[serde(default)]
    ribs_above: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ribs {
    material: String,
    width: f64,
    depth: f64,
    spacing: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheet {
    material: String,
    area: f64,
    inertia: f64,
    depth: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    thickness: f64,
    membrane: [[f64; 3]; 3],
    bending: [[f64; 3]; 3],
    #[serde(default)]
    coupling: [[f64; 3]; 3],
    shear: [[f64; 2]; 2],
    #[serde(default)]
    mass_per_area: f64,
    #[serde(default, deserialize_with = "optional")]
    expansion: Option<f64>,
}

/// Section ready for its shells.
pub(crate) struct Ready {
    pub faced: Faced,
    /// The slab and its ribs, if it has them.
    pub ribbed: Option<RibbedSlab>,
    /// Whether all its materials say how they expand.
    pub expands: bool,
    /// What it is beyond the stiffness at rest of `faced`.
    pub reinforced: Option<ReinforcedSection>,
}

fn invalid(text: String) -> EngineError {
    EngineError::new("ENG-E-0010", text)
}

impl Material {
    fn build(&self) -> EResult<Orthotropic> {
        let same = self.modulus / (2.0 * (1.0 + self.poisson));
        let (shear, transverse) = match (self.modulus_across, self.shear_modulus) {
            (None, shear) => {
                let shear = shear.unwrap_or(same);
                (shear, self.transverse_shear.unwrap_or([shear; 2]))
            }
            (Some(_), Some(shear)) if self.transverse_shear.is_some() => {
                (shear, self.transverse_shear.unwrap_or_default())
            }
            _ => {
                return Err(invalid(
                    "with `modulus_across` it needs `shear_modulus` and `transverse_shear`.".into(),
                ))
            }
        };
        Ok(Orthotropic {
            modulus: [self.modulus, self.modulus_across.unwrap_or(self.modulus)],
            poisson: self.poisson,
            shear,
            transverse_shear: transverse,
            density: self.density,
            expansion: self.expansion.unwrap_or_default(),
        })
    }
}

/// Materials by id, and whether those asked for say how they expand.
struct Materials<'a> {
    all: BTreeMap<&'a str, (Orthotropic, bool)>,
    expand: bool,
}

impl Materials<'_> {
    fn take(&mut self, id: &str) -> EResult<Orthotropic> {
        let (material, expands) = self.all.get(id).copied().ok_or_else(|| {
            let text = format!("the material {id} is not in `shell_materials`.");
            EngineError::new("ENG-E-0003", text)
        })?;
        self.expand &= expands;
        Ok(material)
    }

    fn ply(&mut self, layer: &Layer) -> EResult<Ply> {
        Ok(Ply {
            material: self.take(&layer.material)?,
            thickness: layer.thickness,
            angle: layer.angle,
        })
    }

    fn rib(&mut self, ribs: Option<&Object<Ribs>>) -> EResult<Option<Rib>> {
        let Some(Object(ribs)) = ribs else {
            return Ok(None);
        };
        let material = self.take(&ribs.material)?;
        Ok(Some(Rib {
            width: ribs.width,
            depth: ribs.depth,
            spacing: ribs.spacing,
            modulus: material.modulus[0],
            shear: material.shear,
            density: material.density,
            expansion: material.expansion[0],
        }))
    }
}

impl Section {
    /// Whether it has something besides `reinforced`.
    fn shares(&self) -> bool {
        !self.layers.is_empty()
            || self.ribbed.is_some()
            || self.stiffness.is_some()
            || self.bottom.is_some()
    }

    fn build(&self, materials: &mut Materials<'_>) -> EResult<(Faced, Option<RibbedSlab>)> {
        let faced = match (self.layers.is_empty(), &self.ribbed, &self.stiffness) {
            (false, None, None) => {
                let mut plies = Vec::with_capacity(self.layers.len());
                for Object(layer) in &self.layers {
                    plies.push(materials.ply(layer)?);
                }
                let laminate = match self.bottom {
                    Some(bottom) => Laminate::new(plies, bottom)?,
                    None => Laminate::centered(plies)?,
                };
                Faced::laminate(&laminate)
            }
            (true, Some(Object(ribbed)), None) if self.bottom.is_none() => {
                let deck = match &ribbed.deck {
                    Some(Object(deck)) => {
                        let material = materials.take(&deck.material)?;
                        Some(Deck {
                            area: deck.area,
                            inertia: deck.inertia,
                            depth: deck.depth,
                            modulus: material.modulus[0],
                            density: material.density,
                            expansion: material.expansion[0],
                        })
                    }
                    None => None,
                };
                let ribbed = RibbedSlab {
                    slab: materials.ply(&ribbed.slab.0)?,
                    ribs: [
                        materials.rib(ribbed.ribs_x.as_ref())?,
                        materials.rib(ribbed.ribs_y.as_ref())?,
                    ],
                    deck,
                    middle: ribbed.middle,
                    ribs_above: ribbed.ribs_above,
                };
                return Ok((Faced::ribbed(&ribbed)?, Some(ribbed)));
            }
            (true, None, Some(Object(given))) if self.bottom.is_none() => {
                materials.expand &= given.expansion.is_some();
                let mass = AreaMass {
                    total: given.mass_per_area,
                    first_moment: 0.0,
                    second_moment: given.mass_per_area * given.thickness * given.thickness / 12.0,
                };
                let stiffness = Stiffness {
                    membrane: given.membrane,
                    coupling: given.coupling,
                    bending: given.bending,
                    shear: given.shear,
                };
                let expansion = given.expansion.unwrap_or_default();
                Faced::given(&stiffness, mass, given.thickness, expansion)
            }
            _ => Err(invalid(
                "it needs exactly one of `layers`, `ribbed`, `stiffness`, and `reinforced`, and `bottom` goes \
                 only with `layers`."
                    .into(),
            )),
        };
        Ok((faced?, None))
    }
}

/// Every section by its id.
pub(crate) fn build(e: &Execution) -> EResult<BTreeMap<&str, Ready>> {
    let named = |what: &str, id: &str, mut error: EngineError| {
        error.message = format!("{what} {id}: {}", error.message);
        error
    };
    let twice = |what: &str, id: &str| {
        EngineError::new(
            "ENG-E-0002",
            format!("{what} {id}: another one has that id."),
        )
    };
    let mut all = BTreeMap::new();
    for material in &e.shell_materials {
        let id = material.id.as_str();
        let built = material
            .build()
            .map_err(|x| named("Shell material", id, x))?;
        if all
            .insert(id, (built, material.expansion.is_some()))
            .is_some()
        {
            return Err(twice("Shell material", id));
        }
    }
    let mut materials = Materials { all, expand: true };
    let mut sections = BTreeMap::new();
    for section in &e.shell_sections {
        let id = section.id.as_str();
        materials.expand = true;
        let mut build = || -> EResult<Ready> {
            let Some(Object(own)) = &section.reinforced else {
                let (faced, ribbed) = section.build(&mut materials)?;
                return Ok(Ready {
                    faced,
                    ribbed,
                    expands: materials.expand,
                    reinforced: None,
                });
            };
            if section.shares() {
                return Err(invalid("`reinforced` goes alone.".into()));
            }
            let reinforced = own.build(&e.laws)?;
            let shell = ReinforcedShell::new(reinforced.clone(), None)?;
            let rest = shell.at_rest().section();
            let mass = AreaMass {
                total: rest.mass_per_area(),
                first_moment: 0.0,
                second_moment: rest.mass_per_area() * own.thickness * own.thickness / 12.0,
            };
            Ok(Ready {
                faced: Faced::given(&rest.stiffness(), mass, own.thickness, 0.0)?,
                ribbed: None,
                expands: false,
                reinforced: Some(reinforced),
            })
        };
        let ready = build().map_err(|x| named("Shell section", id, x))?;
        if sections.insert(id, ready).is_some() {
            return Err(twice("Shell section", id));
        }
    }
    Ok(sections)
}

/// What a shell is made of.
pub(crate) enum Body<'a> {
    /// Homogeneous, with a thickness, centered on its nodes.
    Plain(f64),
    Section(&'a Ready),
}

impl<'a> Body<'a> {
    pub fn of(shell: &Shell, sections: &'a BTreeMap<&str, Ready>) -> EResult<Self> {
        let plain = shell.thickness != 0.0 || !shell.law.is_empty();
        match &shell.section {
            None if plain => Ok(Self::Plain(shell.thickness)),
            Some(id) if !plain => sections.get(id.as_str()).map(Self::Section).ok_or_else(|| {
                let text = format!("Shell: section {id} is not in `shell_sections`.");
                EngineError::new("ENG-E-0003", text)
            }),
            _ => Err(invalid(
                "Shell: give `thickness` and `law`, or only `section`.".into(),
            )),
        }
    }

    /// Distance between the faces.
    pub fn thickness(&self) -> f64 {
        match self {
            Self::Plain(thickness) => *thickness,
            Self::Section(ready) => ready.faced.thickness(),
        }
    }

    /// Distance from the nodes to a face; `up` is the +z one.
    pub fn reach(&self, up: bool) -> EResult<f64> {
        match self {
            Self::Plain(thickness) => Ok(thickness / 2.0),
            Self::Section(ready) => ready.faced.reach(up),
        }
    }

    /// Strains without stress for a change of temperature.
    pub fn free_strain(
        &self,
        expansion: Option<f64>,
        mean: f64,
        gradient: f64,
    ) -> EResult<FreeStrain> {
        match (self, expansion) {
            (Self::Plain(thickness), Some(expansion)) => {
                let half = gradient * thickness / 2.0;
                FreeStrain::homogeneous(expansion, *thickness, [mean - half, mean + half])
            }
            (Self::Plain(_), None) => Err(invalid(
                "Temperature: a shell without `section` needs `alpha_per_kelvin`.".into(),
            )),
            (Self::Section(ready), Some(expansion)) if ready.reinforced.is_some() => {
                // Centered on its nodes. Concrete and bars stretch alike.
                let half = gradient * ready.faced.thickness() / 2.0;
                let faces = [mean - half, mean + half];
                FreeStrain::homogeneous(expansion, ready.faced.thickness(), faces)
            }
            (Self::Section(ready), None) if ready.reinforced.is_some() => Err(invalid(
                "Temperature: a shell with a `reinforced` section needs `alpha_per_kelvin`, for \
                 its concrete and its bars."
                    .into(),
            )),
            (Self::Section(_), Some(_)) => Err(invalid(
                "Temperature: the shell has a `section`, whose materials say how they expand; \
                 leave `alpha_per_kelvin` out."
                    .into(),
            )),
            (Self::Section(ready), None) if ready.expands => {
                ready.faced.free_strain(mean, gradient)
            }
            (Self::Section(_), None) => Err(invalid(
                "Temperature: every material of the section of the shell needs `expansion`.".into(),
            )),
        }
    }
}

/// Distance between the faces of every shell.
pub(crate) fn thicknesses(e: &Execution) -> EResult<Vec<f64>> {
    let sections = build(e)?;
    let bodies = e.shells.iter().map(|s| Body::of(s, &sections));
    bodies.map(|body| Ok(body?.thickness())).collect()
}
