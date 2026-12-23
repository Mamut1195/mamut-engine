//! Sections, materials, and demands of `concreteSections`, turned into `engine-design`.
//!
//! The method needs no structure: it compares given forces with what each section resists.
//! The same sections, as `concrete_design` of a structure, serve its members; see
//! [`crate::concrete_members`].
use crate::analysis_input::Analysis;
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_design::section::{
    Bar, Bond, Concrete, Reduction, Section, SectionStrength, Shape, Steel, StrainLimits,
};
use engine_design::shear::{combined, combined_both, Combined, Side, Stirrups, Struts, Tube, Web};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    concretes: Vec<Object<Material<ConcreteCurve>>>,
    #[serde(default)]
    steels: Vec<Object<Material<SteelCurve>>>,
    pub sections: Vec<Object<Input>>,
    /// Only with a structure.
    #[serde(default)]
    pub members: Vec<Object<crate::concrete_members::Check>>,
}

/// One material for the two checks: `curve` for strength and `service_modulus` for service.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound = "T: serde::de::DeserializeOwned")]
struct Material<T> {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    #[serde(default, deserialize_with = "optional")]
    curve: Option<Object<T>>,
    #[serde(default, deserialize_with = "optional")]
    service_modulus: Option<f64>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum ConcreteCurve {
    Block {
        stress: f64,
        depth_ratio: f64,
    },
    Parabola {
        strength: f64,
        peak_strain: f64,
        exponent: f64,
    },
    Points {
        points: Vec<(f64, f64)>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum SteelCurve {
    ElasticPlastic { modulus: f64, yield_stress: f64 },
    Points { points: Vec<(f64, f64)> },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    shape: Object<Outline>,
    concrete: String,
    /// Puts the origin at the centroid of the shape, where the analysis has the member axis.
    #[serde(default)]
    centered: bool,
    #[serde(default)]
    regions: Vec<Object<Region>>,
    #[serde(default)]
    bars: Vec<Object<Bars>>,
    #[serde(default, deserialize_with = "optional")]
    pub strength: Option<Object<StrengthInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub service: Option<Object<ServiceInput>>,
    #[serde(default)]
    pub webs: Vec<Object<WebInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub shear: Option<Object<ShearInput>>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Outline {
    Rectangle {
        width: f64,
        height: f64,
        #[serde(default)]
        holes: Vec<Vec<[f64; 2]>>,
    },
    Circle {
        diameter: f64,
        #[serde(default)]
        holes: Vec<Vec<[f64; 2]>>,
    },
    Polygon {
        points: Vec<[f64; 2]>,
        #[serde(default)]
        holes: Vec<Vec<[f64; 2]>>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Region {
    shape: Object<Outline>,
    concrete: String,
}

/// Equal bars of one steel; `area` is that of each one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bars {
    steel: String,
    area: f64,
    layout: Object<Layout>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Layout {
    Points {
        points: Vec<[f64; 2]>,
    },
    Rectangle {
        width: f64,
        height: f64,
        cover: f64,
        along_width: usize,
        along_height: usize,
    },
    Circle {
        radius: f64,
        count: usize,
    },
}

/// Forces `[axial, My, Mz]`, N and N·m, on the axes of `concurrent` in the results.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Demand {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub force: [f64; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Diagram {
    pub angle: f64,
    pub points: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StrengthInput {
    crushing: f64,
    #[serde(default, deserialize_with = "optional")]
    uniform: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    steel_limit: Option<f64>,
    #[serde(default)]
    factors: Vec<(f64, f64)>,
    #[serde(default, deserialize_with = "optional")]
    compression_cap: Option<f64>,
    #[serde(default)]
    pub demands: Vec<Object<Demand>>,
    #[serde(default)]
    pub diagrams: Vec<Object<Diagram>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ServiceInput {
    #[serde(default, deserialize_with = "optional")]
    pub cracks: Option<Object<Cracks>>,
    #[serde(default, deserialize_with = "optional")]
    pub bond: Option<Object<BondInput>>,
    #[serde(default)]
    pub demands: Vec<Object<Demand>>,
}

/// Factors that give the spacing of the cracks and the strain between them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BondInput {
    depth: f64,
    cover_factor: f64,
    bond_factor: f64,
    tensile_strength: f64,
    modular_ratio: f64,
    mean_tension: f64,
    #[serde(default)]
    least_strain: f64,
}

/// Spacing of the cracks, m, and mean strain that the concrete between them takes away.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cracks {
    pub spacing: f64,
    pub stiffening: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebInput {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    width: f64,
    lever_arm: f64,
    concrete: f64,
    strut_stress: f64,
    #[serde(default, deserialize_with = "optional")]
    strut_cot: Option<f64>,
    /// Limits between which the engine takes the cotangent that resists most.
    #[serde(default, deserialize_with = "optional")]
    strut_cot_range: Option<[f64; 2]>,
    stirrups: Object<StirrupInput>,
    #[serde(default, deserialize_with = "optional")]
    torsion: Option<Object<TorsionInput>>,
    #[serde(default)]
    pub demands: Vec<Object<WebDemand>>,
}

/// Webs of the section that resist the shear along local y and along local z together.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShearInput {
    #[serde(default, deserialize_with = "optional")]
    y: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    z: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    exponent: Option<f64>,
    #[serde(default)]
    pub demands: Vec<Object<ShearDemand>>,
}

/// Forces of the analysis, with any sign.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShearDemand {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// `[Vy, Vz]`.
    pub shear: [f64; 2],
    #[serde(default)]
    pub torsion: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StirrupInput {
    area: f64,
    legs: usize,
    spacing: f64,
    strength: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TorsionInput {
    thickness: f64,
    longitudinal_area: f64,
    longitudinal_strength: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebDemand {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub shear: f64,
    #[serde(default)]
    pub torsion: f64,
}

/// Longitudinal bars that resist torsion with the tube.
#[derive(Clone, Copy)]
pub(crate) struct Torsion {
    pub tube: Tube,
    pub longitudinal: [f64; 2],
}

#[derive(Clone, Copy)]
pub(crate) struct WebParts {
    pub web: Web,
    pub stirrups: Stirrups,
    pub torsion: Option<Torsion>,
}

/// Webs of a section along local y and z.
pub(crate) struct ShearParts {
    sides: [Option<WebParts>; 2],
    tube: Option<Tube>,
    exponent: f64,
}

impl ShearParts {
    /// Shares of `[Vy, Vz]` and torsion; what no web of the section resists stays out.
    pub fn usage(&self, shear: [f64; 2], torsion: f64) -> EResult<Combined> {
        let torsion = self.tube.as_ref().map(|tube| (tube, torsion.abs()));
        let side = |i: usize| {
            self.sides[i].map(|parts| Side {
                web: parts.web,
                stirrups: parts.stirrups,
                shear: shear[i].abs(),
            })
        };
        match [side(0), side(1)] {
            [Some(y), Some(z)] => combined_both([&y, &z], torsion, self.exponent),
            [Some(s), None] | [None, Some(s)] => combined(&s.web, &s.stirrups, s.shear, torsion),
            [None, None] => Err(invalid("`shear` needs a web along y or z.")),
        }
    }

    /// The part of `[Vy, Vz, T]` that no web resists, in magnitude.
    pub fn unresisted(&self, [vy, vz]: [f64; 2], torsion: f64) -> [f64; 3] {
        let left = |value: f64, resisted: bool| if resisted { 0.0 } else { value.abs() };
        [
            left(vy, self.sides[0].is_some()),
            left(vz, self.sides[1].is_some()),
            left(torsion, self.tube.is_some()),
        ]
    }
}

/// A section ready for the checks that it asks for.
pub(crate) struct Built {
    pub strength: Option<SectionStrength>,
    pub service: Option<Section>,
    pub webs: Vec<WebParts>,
    pub shear: Option<ShearParts>,
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

/// The same error, saying where it happened.
pub(crate) fn within(place: String) -> impl Fn(EngineError) -> EngineError {
    move |mut error| {
        error.message = format!("{place}: {}", error.message);
        error
    }
}

impl ConcreteCurve {
    fn build(&self) -> EResult<Concrete> {
        match self {
            Self::Block {
                stress,
                depth_ratio,
            } => Concrete::block(*stress, *depth_ratio),
            Self::Parabola {
                strength,
                peak_strain,
                exponent,
            } => Concrete::parabola(*strength, *peak_strain, *exponent),
            Self::Points { points } => Concrete::points(points),
        }
    }
}

impl SteelCurve {
    fn build(&self) -> EResult<Steel> {
        match self {
            Self::ElasticPlastic {
                modulus,
                yield_stress,
            } => Steel::elastic_plastic(*modulus, *yield_stress),
            Self::Points { points } => Steel::points(points),
        }
    }
}

impl Outline {
    fn build(&self) -> EResult<Shape> {
        let (shape, holes) = match self {
            Self::Rectangle {
                width,
                height,
                holes,
            } => (Shape::rectangle(*width, *height)?, holes),
            Self::Circle { diameter, holes } => (Shape::circle(*diameter)?, holes),
            Self::Polygon { points, holes } => (Shape::polygon(points.clone())?, holes),
        };
        holes
            .iter()
            .try_fold(shape, |shape, hole| shape.with_hole(hole.clone()))
    }
}

impl Input {
    /// Second moments `[Iy, Iz]` of the gross outline.
    pub fn inertias(&self) -> EResult<[f64; 2]> {
        let p = self.shape.0.build()?.properties();
        Ok([p.iy, p.iz])
    }
}

impl Bars {
    fn build(&self) -> EResult<Vec<Bar>> {
        match &self.layout.0 {
            Layout::Points { points } => Ok(points
                .iter()
                .map(|&[y, z]| Bar {
                    area: self.area,
                    y,
                    z,
                })
                .collect()),
            Layout::Rectangle {
                width,
                height,
                cover,
                along_width,
                along_height,
            } => {
                bounded(along_width.saturating_add(*along_height))?;
                Bar::rectangle(
                    *width,
                    *height,
                    *cover,
                    *along_width,
                    *along_height,
                    self.area,
                )
            }
            Layout::Circle { radius, count } => {
                bounded(*count)?;
                Bar::circle(*radius, *count, self.area)
            }
        }
    }
}

/// Counts written as a number follow the limit of the lists.
fn bounded(count: usize) -> EResult<()> {
    if count > crate::MAX_JSON_ARRAY_ITEMS {
        return Err(invalid(format!(
            "Bars and diagram points are at most {} each.",
            crate::MAX_JSON_ARRAY_ITEMS
        )));
    }
    Ok(())
}

fn material<'a, T>(all: &'a [Object<Material<T>>], id: &str) -> EResult<&'a Material<T>> {
    let found = all.iter().find(|m| m.0.id == id);
    found.map(|m| &m.0).ok_or_else(|| {
        EngineError::new(
            "ENG-E-0003",
            format!("Material {id} of a section is missing."),
        )
    })
}

fn needed<T, U>(value: Option<T>, build: impl Fn(T) -> EResult<U>, what: &str) -> EResult<U> {
    build(value.ok_or_else(|| EngineError::new("ENG-E-0003", format!("It needs {what}.")))?)
}

impl StrengthInput {
    fn build(&self, section: Section) -> EResult<SectionStrength> {
        for Object(diagram) in &self.diagrams {
            bounded(diagram.points)?;
            if diagram.points < 2 {
                return Err(invalid("A diagram needs at least two points."));
            }
        }
        let mut reduction = Reduction::none();
        if !self.factors.is_empty() {
            reduction.factors.clone_from(&self.factors);
        }
        if let Some(cap) = self.compression_cap {
            reduction.compression_cap = cap;
        }
        let limits = StrainLimits {
            crushing: self.crushing,
            uniform: self.uniform,
            steel: self.steel_limit,
        };
        SectionStrength::new(section, limits, reduction)
    }
}

impl ServiceInput {
    pub fn bond(&self) -> Option<Bond> {
        self.bond.as_ref().map(|Object(b)| Bond {
            depth: b.depth,
            cover_factor: b.cover_factor,
            bond_factor: b.bond_factor,
            tensile_strength: b.tensile_strength,
            modular_ratio: b.modular_ratio,
            mean_tension: b.mean_tension,
            least_strain: b.least_strain,
        })
    }

    fn check(&self, section: &Section) -> EResult<()> {
        if section.bars().len() == 0 {
            return Err(invalid("The section needs at least one bar."));
        }
        if self.cracks.is_some() && self.bond.is_some() {
            return Err(invalid("Give `cracks` or `bond`, not both."));
        }
        if let Some(bond) = self.bond() {
            bond.check()?;
        }
        match &self.cracks {
            Some(Object(c)) if c.spacing < 0.0 || c.stiffening < 0.0 => {
                Err(invalid("Crack spacing and stiffening cannot be negative."))
            }
            _ => Ok(()),
        }
    }
}

impl WebInput {
    fn build(&self, shape: &Shape) -> EResult<WebParts> {
        let StirrupInput {
            area,
            legs,
            spacing,
            strength,
        } = self.stirrups.0;
        let torsion = match &self.torsion {
            Some(Object(t)) => Some(Torsion {
                tube: Tube::inside(shape, t.thickness)?,
                longitudinal: [t.longitudinal_area, t.longitudinal_strength],
            }),
            None if self.demands.iter().any(|d| d.0.torsion != 0.0) => {
                return Err(invalid("A demand with torsion needs `torsion` in its web."));
            }
            None => None,
        };
        let (cot, range) = match (self.strut_cot, self.strut_cot_range) {
            (Some(cot), None) => (cot, None),
            (None, Some(range)) => (range[0], Some(range)),
            _ => {
                return Err(invalid(
                    "It needs one of `strut_cot` and `strut_cot_range`, not both.",
                ))
            }
        };
        let mut parts = WebParts {
            web: Web {
                width: self.width,
                lever_arm: self.lever_arm,
                concrete: self.concrete,
                struts: Struts {
                    stress: self.strut_stress,
                    cot,
                },
            },
            stirrups: Stirrups {
                area,
                legs,
                spacing,
                strength,
            },
            torsion,
        };
        if let Some(range) = range {
            parts.web = parts.web.strongest(&parts.stirrups, range)?;
        }
        parts.web.strength(&parts.stirrups)?;
        if let Some(t) = &parts.torsion {
            let [area, strength] = t.longitudinal;
            t.tube
                .strength(parts.web.struts, &parts.stirrups, area, strength)?;
        }
        if self
            .demands
            .iter()
            .any(|d| d.0.shear < 0.0 || d.0.torsion < 0.0)
        {
            return Err(invalid(
                "Shear and torsion are magnitudes: they cannot be negative.",
            ));
        }
        Ok(parts)
    }
}

impl ShearInput {
    fn build(&self, inputs: &[Object<WebInput>], webs: &[WebParts]) -> EResult<ShearParts> {
        let find = |id: &Option<String>| {
            let Some(id) = id else { return Ok(None) };
            let found = inputs.iter().position(|w| w.0.id == *id);
            found.map(|i| Some(webs[i])).ok_or_else(|| {
                EngineError::new("ENG-E-0003", format!("Web {id} of `shear` is missing."))
            })
        };
        let sides = [find(&self.y)?, find(&self.z)?];
        let exponent = match (sides, self.exponent) {
            ([Some(_), Some(_)], Some(exponent)) => exponent,
            ([Some(_), Some(_)], None) => {
                return Err(invalid("`shear` with two webs needs `exponent`."));
            }
            (_, Some(_)) => {
                return Err(invalid("`exponent` of `shear` needs a web along y and z."));
            }
            _ => 1.0,
        };
        let tubes = sides.map(|side| side.and_then(|s| s.torsion).map(|t| t.tube));
        if let [Some(y), Some(z)] = tubes {
            if y != z {
                return Err(invalid(
                    "The webs of `shear` need the same torsion `thickness`.",
                ));
            }
        }
        let parts = ShearParts {
            sides,
            tube: tubes[0].or(tubes[1]),
            exponent,
        };
        parts.usage([0.0; 2], 0.0)?;
        for Object(d) in &self.demands {
            if parts.unresisted(d.shear, d.torsion) != [0.0; 3] {
                return Err(invalid(format!(
                    "Demand {} of `shear` has a force that no web resists.",
                    d.id
                )));
            }
        }
        Ok(parts)
    }
}

impl Options {
    pub fn build(&self, input: &Input) -> EResult<Built> {
        self.build_parts(input)
            .map_err(within(format!("Section {}", input.id)))
    }

    fn build_parts(&self, input: &Input) -> EResult<Built> {
        let shape = input.shape.0.build()?;
        let section = |service: bool| {
            let concrete = |id: &str| {
                let m = material(&self.concretes, id)?;
                let built = if service {
                    needed(m.service_modulus, Concrete::linear, "`service_modulus`")
                } else {
                    needed(m.curve.as_ref(), |c| c.0.build(), "`curve`")
                };
                built.map_err(within(format!("Concrete {id}")))
            };
            let steel = |id: &str| {
                let m = material(&self.steels, id)?;
                let built = if service {
                    needed(m.service_modulus, Steel::linear, "`service_modulus`")
                } else {
                    needed(m.curve.as_ref(), |c| c.0.build(), "`curve`")
                };
                built.map_err(within(format!("Steel {id}")))
            };
            let mut section = Section::new(shape.clone(), concrete(&input.concrete)?);
            for Object(region) in &input.regions {
                section =
                    section.with_region(region.shape.0.build()?, concrete(&region.concrete)?)?;
            }
            for Object(bars) in &input.bars {
                section = section.with_bars(bars.build()?, steel(&bars.steel)?)?;
            }
            Ok::<_, EngineError>(if input.centered {
                section.centered()
            } else {
                section
            })
        };
        let web =
            |w: &Object<WebInput>| w.0.build(&shape).map_err(within(format!("web {}", w.0.id)));
        let webs = input.webs.iter().map(web).collect::<EResult<Vec<_>>>()?;
        let shear = match &input.shear {
            Some(Object(s)) => Some(s.build(&input.webs, &webs)?),
            None => None,
        };
        Ok(Built {
            strength: match &input.strength {
                Some(Object(s)) => Some(s.build(section(false)?)?),
                None => None,
            },
            service: match &input.service {
                Some(Object(s)) => {
                    let section = section(true)?;
                    s.check(&section)?;
                    Some(section)
                }
                None => None,
            },
            webs,
            shear,
        })
    }

    pub fn validate(&self) -> EResult<()> {
        unique("concrete", self.concretes.iter().map(|m| &m.0.id))?;
        unique("steel", self.steels.iter().map(|m| &m.0.id))?;
        unique("section", self.sections.iter().map(|s| &s.0.id))?;
        if self.sections.is_empty() {
            return Err(invalid("The method needs at least one section."));
        }
        for Object(section) in &self.sections {
            if section.strength.is_none() && section.service.is_none() && section.webs.is_empty() {
                return Err(invalid(format!(
                    "Section {}: it needs `strength`, `service`, or `webs`.",
                    section.id
                )));
            }
            unique(
                &format!("web in section {}:", section.id),
                section.webs.iter().map(|w| &w.0.id),
            )?;
            self.build(section)?;
        }
        Ok(())
    }

    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let count = |Object(s): &Object<Input>| {
            let bars = s.bars.iter().map(|b| match &b.0.layout.0 {
                Layout::Points { points } => points.len(),
                Layout::Rectangle {
                    along_width,
                    along_height,
                    ..
                } => along_width.saturating_add(*along_height).saturating_mul(2),
                Layout::Circle { count, .. } => *count,
            });
            let bars = bars.fold(1, usize::saturating_add);
            let strength = s.strength.as_ref().map_or(0, |s| {
                let points = s.0.diagrams.iter().map(|d| d.0.points);
                points.fold(s.0.demands.len(), usize::saturating_add)
            });
            let service = s.service.as_ref().map_or(0, |s| s.0.demands.len());
            let webs: usize = s.webs.iter().map(|w| w.0.demands.len()).sum();
            let webs = webs + s.shear.as_ref().map_or(0, |s| s.0.demands.len());
            strength
                .saturating_add(service.saturating_mul(bars))
                .saturating_add(webs)
        };
        self.sections
            .iter()
            .map(count)
            .fold(0, usize::saturating_add)
    }
}

fn unique<'a>(what: &str, ids: impl Iterator<Item = &'a String>) -> EResult<()> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(EngineError::new(
                "ENG-E-0002",
                format!("Duplicate {what} {id}."),
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::ConcreteSections { options }) = e.analyses.first() else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "concreteSections requires an empty structural model, cases, and combinations.",
        ));
    }
    if !options.0.members.is_empty() {
        return Err(invalid(
            "`members` needs a structure: use `concrete_design` with another analysis.",
        ));
    }
    options.0.validate()
}
