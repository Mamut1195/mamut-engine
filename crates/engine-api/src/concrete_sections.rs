//! Sections, materials, and demands of `concreteSections`, turned into `engine-design`.
//!
//! The method needs no structure: it compares given forces with what each section resists.
//! The same sections, as `concrete_design` of a structure, serve its members; see
//! [`crate::concrete_members`].
use crate::analysis_input::Analysis;
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_design::capacity::Hinge;
use engine_design::section::{
    Bar, Bond, Concrete, Core, Hoops, Reduction, Section, SectionStrength, Shape, Steel,
    Stiffening, StrainLimits, Unconfined,
};
use engine_design::shear::{combined, combined_both, Combined, Side, Stirrups, Struts, Tube, Web};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

mod parts;
pub(crate) use parts::Strand;

/// Most sections that the options of the bars can make.
const MAX_CHOICES: usize = 10_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    #[serde(default)]
    concretes: Vec<Object<Material<ConcreteCurve>>>,
    #[serde(default)]
    steels: Vec<Object<Material<SteelCurve>>>,
    #[serde(default)]
    pub sections: Vec<Object<Input>>,
    /// Only with a structure.
    #[serde(default)]
    pub members: Vec<Object<crate::concrete_members::Check>>,
    /// Only with a structure.
    #[serde(default)]
    pub walls: Vec<Object<crate::concrete_walls::Wall>>,
    /// They need no section.
    #[serde(default)]
    pub trusses: Vec<Object<crate::concrete_trusses::TrussInput>>,
    /// Only with a structure; they need no section.
    #[serde(default)]
    pub slabs: Vec<Object<crate::concrete_slabs::Slab>>,
    /// Only with the footings of `foundations`; they need no section.
    #[serde(default)]
    pub footings: Vec<Object<crate::concrete_footings::Footing>>,
    /// Only with the straps of `foundations`.
    #[serde(default)]
    pub straps: Vec<Object<crate::concrete_straps::Strap>>,
    /// Only with a structure.
    #[serde(default)]
    pub deflections: Vec<Object<crate::concrete_deflections::Beam>>,
    /// Only with a structure.
    #[serde(default)]
    pub capacity_shears: Vec<Object<crate::concrete_capacity::Sway>>,
    /// Only with a structure.
    #[serde(default)]
    pub joints: Vec<Object<crate::concrete_capacity::Joint>>,
    /// Only with the infills of `masonry_design`.
    #[serde(default)]
    pub infill_pushes: Vec<Object<crate::concrete_infills::InfillPush>>,
}

/// One material for every check: `curve` for strength, `service_modulus` for service, and
/// `hinge_curve` for hinges, which take `curve` without it. In service a steel is straight up
/// to `service_yield`, or without limit when it is missing.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, bound = "T: serde::de::DeserializeOwned")]
struct Material<T> {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    #[serde(default, deserialize_with = "optional")]
    curve: Option<Object<T>>,
    #[serde(default, deserialize_with = "optional")]
    hinge_curve: Option<Object<T>>,
    #[serde(default, deserialize_with = "optional")]
    service_modulus: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    service_yield: Option<f64>,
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
    /// Cover without `hoops`, which spalls at `last_strain`; confined core with them.
    Mander {
        strength: f64,
        peak_strain: f64,
        modulus: f64,
        last_strain: f64,
        #[serde(default, deserialize_with = "optional")]
        hoops: Option<Object<HoopsInput>>,
    },
}

/// Hoops around a core, measured between their center lines.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HoopsInput {
    core: Object<CoreInput>,
    spacing: f64,
    clear_spacing: f64,
    strength: f64,
    longitudinal_area: f64,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum CoreInput {
    Circle {
        diameter: f64,
        area: f64,
    },
    Spiral {
        diameter: f64,
        area: f64,
    },
    Rectangle {
        width: f64,
        height: f64,
        area_along_width: f64,
        area_along_height: f64,
        gaps: Vec<f64>,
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
    pub centered: bool,
    #[serde(default)]
    regions: Vec<Object<Region>>,
    #[serde(default)]
    bars: Vec<Object<Bars>>,
    #[serde(default)]
    profiles: Vec<Object<parts::Profile>>,
    #[serde(default)]
    additions: Vec<Object<parts::Addition>>,
    #[serde(default)]
    construction: Vec<Object<parts::StageInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub strength: Option<Object<StrengthInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub service: Option<Object<ServiceInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub hinge: Option<Object<HingeInput>>,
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

/// Equal bars of one steel, or the `options` among which the engine chooses. With `stress`
/// they are tendons.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bars {
    /// For the stages of `construction`.
    #[serde(default, deserialize_with = "optional")]
    id: Option<String>,
    steel: String,
    /// Stress when the section has no strain, or when the stages anchor the tendon.
    #[serde(default, deserialize_with = "optional")]
    stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    bonded: Option<bool>,
    #[serde(default)]
    pretensioned: bool,
    #[serde(default, deserialize_with = "optional")]
    strength_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    area: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    layout: Option<Object<Layout>>,
    #[serde(default, deserialize_with = "optional")]
    anchorage: Option<Object<Anchorage>>,
    #[serde(default)]
    options: Vec<Object<BarOption>>,
}

/// Length of some bars behind a section or a node, for the part of their force that works there.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Anchorage {
    /// That there is, m.
    pub available: f64,
    /// That which their whole strength needs, m.
    pub needed: f64,
}

impl Anchorage {
    pub fn share(&self) -> f64 {
        anchored(self.available, self.needed)
    }
}

/// Part of its force that a bar can take at a distance from its end: it grows in a straight
/// line from zero over the length that its whole force needs; 0 if the end is held.
pub(crate) fn anchored(distance: f64, needed: f64) -> f64 {
    if needed > 0.0 {
        (distance / needed).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// `area` is that of each bar.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BarOption {
    area: f64,
    layout: Object<Layout>,
    #[serde(default, deserialize_with = "optional")]
    anchorage: Option<Object<Anchorage>>,
}

/// Which of the options a section has: one per group of bars, and one of stirrups that all
/// its webs share, because they are parts of the same hoops.
#[derive(Clone, Default)]
pub(crate) struct Choice {
    pub bars: Vec<usize>,
    pub stirrups: usize,
    /// Part of its area with which each group of bars works; all of it without them.
    pub shares: Vec<f64>,
    /// Strain of creep of the concrete in service over the elastic one.
    pub creep: f64,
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

/// State where the concrete crushes and the farthest steel yields, with the compressed face at
/// `angle` and an axial force.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BalancedInput {
    pub angle: f64,
    #[serde(default)]
    pub axial: f64,
    #[serde(default, deserialize_with = "optional")]
    pub yield_strain: Option<f64>,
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
    /// Compares the demands also with their axial force fixed.
    #[serde(default)]
    pub constant_axial: bool,
    #[serde(default)]
    pub demands: Vec<Object<Demand>>,
    #[serde(default)]
    pub diagrams: Vec<Object<Diagram>>,
    #[serde(default)]
    pub balanced: Vec<Object<BalancedInput>>,
}

/// Limits of the section once it yields, and what multiplies its moment.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HingeInput {
    crushing: f64,
    #[serde(default, deserialize_with = "optional")]
    uniform: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    steel_limit: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    factor: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ServiceInput {
    #[serde(default, deserialize_with = "optional")]
    pub cracks: Option<Object<Cracks>>,
    #[serde(default, deserialize_with = "optional")]
    pub bond: Option<Object<BondInput>>,
    /// Largest crack width that an option of the bars can have, m.
    #[serde(default, deserialize_with = "optional")]
    pub widest_crack: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub curvature: Option<Object<CurvatureInput>>,
    #[serde(default)]
    pub demands: Vec<Object<Demand>>,
}

/// Concrete between cracks and its shrinkage, for the mean strains of the section.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CurvatureInput {
    tensile_strength: f64,
    persistence: f64,
    #[serde(default)]
    shrinkage: f64,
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
    #[serde(default, deserialize_with = "optional")]
    stirrups: Option<Object<StirrupInput>>,
    #[serde(default)]
    stirrup_options: Vec<Object<StirrupInput>>,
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
    #[serde(default, deserialize_with = "optional")]
    plain: Option<Object<Plain>>,
    #[serde(default)]
    pub demands: Vec<Object<ShearDemand>>,
}

/// What the section resists without stirrups, N and N·m, where it has no web or tube.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plain {
    #[serde(default, deserialize_with = "optional")]
    y: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    z: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    torsion: Option<f64>,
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
    /// Strength without stirrups to `[Vy, Vz, T]`.
    plain: [Option<f64>; 3],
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
            [None, None] => Ok(Combined {
                stirrups: 0.0,
                struts: 0.0,
                longitudinal: 0.0,
            }),
        }
    }

    pub fn has_webs(&self) -> bool {
        self.sides.iter().any(Option::is_some)
    }

    /// Share of the strength without stirrups, adding those of each force; `None` when the
    /// section gives no such strength.
    pub fn plain_usage(&self, [vy, vz]: [f64; 2], torsion: f64) -> Option<f64> {
        let shares = [vy, vz, torsion].into_iter().zip(self.plain);
        let shares = shares.filter_map(|(force, strength)| Some(force.abs() / strength?));
        self.plain.iter().any(Option::is_some).then(|| shares.sum())
    }

    /// Shear along local y, 0, or z, 1, that the section resists alone, N; `None` when nothing
    /// in it does.
    pub fn strength(&self, along: usize) -> EResult<Option<f64>> {
        match &self.sides[along] {
            Some(parts) => Ok(Some(parts.web.strength(&parts.stirrups)?.total)),
            None => Ok(self.plain[along]),
        }
    }

    /// The part of `[Vy, Vz, T]` that nothing in the section resists, in magnitude.
    pub fn unresisted(&self, [vy, vz]: [f64; 2], torsion: f64) -> [f64; 3] {
        let left = |value: f64, resisted: bool| if resisted { 0.0 } else { value.abs() };
        [
            left(vy, self.sides[0].is_some() || self.plain[0].is_some()),
            left(vz, self.sides[1].is_some() || self.plain[1].is_some()),
            left(torsion, self.tube.is_some() || self.plain[2].is_some()),
        ]
    }
}

/// A section ready for the checks that it asks for.
pub(crate) struct Built {
    pub strength: Option<SectionStrength>,
    pub service: Option<Section>,
    pub hinge: Option<Hinge>,
    pub webs: Vec<WebParts>,
    pub shear: Option<ShearParts>,
}

/// Which curves of the materials a section takes.
#[derive(Clone, Copy, PartialEq)]
enum Use {
    Strength,
    Service,
    Hinge,
}

impl<T> Material<T> {
    fn of(&self, using: Use) -> Option<&Object<T>> {
        let likely = self.hinge_curve.as_ref().filter(|_| using == Use::Hinge);
        likely.or(self.curve.as_ref())
    }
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
            Self::Mander {
                strength,
                peak_strain,
                modulus,
                last_strain,
                hoops,
            } => {
                let plain = Unconfined {
                    strength: *strength,
                    peak_strain: *peak_strain,
                    modulus: *modulus,
                };
                match hoops {
                    Some(Object(h)) => plain.confined(h.build().pressures()?, *last_strain),
                    None => plain.cover(*last_strain),
                }
            }
        }
    }
}

impl HoopsInput {
    fn build(&self) -> Hoops {
        let round = |diameter: &f64, area: &f64, spiral| Core::Circle {
            diameter: *diameter,
            area: *area,
            spiral,
        };
        let core = match &self.core.0 {
            CoreInput::Circle { diameter, area } => round(diameter, area, false),
            CoreInput::Spiral { diameter, area } => round(diameter, area, true),
            CoreInput::Rectangle {
                width,
                height,
                area_along_width,
                area_along_height,
                gaps,
            } => Core::Rectangle {
                sides: [*height, *width],
                areas: [*area_along_height, *area_along_width],
                gaps: gaps.clone(),
            },
        };
        Hoops {
            core,
            spacing: self.spacing,
            clear_spacing: self.clear_spacing,
            strength: self.strength,
            longitudinal: self.longitudinal_area,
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

    /// Whether what reduces its strength is the same for any strain, so that the forces that it
    /// resists make a convex body.
    pub fn is_convex(&self) -> bool {
        let factors = self.strength.as_ref().map_or(&[][..], |s| &s.0.factors);
        // What a wall loses when it buckles depends on the strains.
        !self.has_slender_walls() && factors.windows(2).all(|pair| pair[0].1 == pair[1].1)
    }

    /// How many options each group of bars has; one that is fixed has one.
    pub fn bar_options(&self) -> Vec<usize> {
        let count = |b: &Object<Bars>| b.0.options.len().max(1);
        self.bars.iter().map(count).collect()
    }

    pub fn stirrup_options(&self) -> usize {
        let counts = self.webs.iter().map(|w| w.0.stirrup_options.len());
        counts.fold(1, usize::max)
    }

    /// Whether it has forces of its own to compare.
    pub fn has_demands(&self) -> bool {
        let strength = self.strength.iter().any(|s| !s.0.demands.is_empty());
        let service = self.service.iter().any(|s| !s.0.demands.is_empty());
        let shear = self.shear.iter().any(|s| !s.0.demands.is_empty());
        strength || service || shear || self.webs.iter().any(|w| !w.0.demands.is_empty())
    }

    pub fn has_options(&self) -> bool {
        let stirrups = self.webs.iter().any(|w| !w.0.stirrup_options.is_empty());
        stirrups || self.bars.iter().any(|b| !b.0.options.is_empty())
    }

    /// Whether something resists the shear along local y, 0, or z, 1.
    pub fn resists_shear(&self, along: usize) -> bool {
        self.shear.as_ref().is_some_and(|Object(s)| {
            let web = [&s.y, &s.z][along].is_some();
            let plain = s.plain.as_ref().map(|p| [p.0.y, p.0.z][along]);
            web || plain.flatten().is_some()
        })
    }

    /// Whether something in it resists torsion.
    pub fn resists_torsion(&self) -> bool {
        self.shear.as_ref().is_some_and(|Object(s)| {
            let named = |w: &Object<WebInput>| [&s.y, &s.z].contains(&&Some(w.0.id.clone()));
            let mut webs = self.webs.iter().filter(|w| named(w));
            let plain = s.plain.as_ref().is_some_and(|p| p.0.torsion.is_some());
            plain || webs.any(|w| w.0.torsion.is_some())
        })
    }

    /// Whether some of its bars are not anchored in it yet.
    pub fn has_anchorage(&self) -> bool {
        self.bars.iter().any(|Object(b)| b.anchorages().count() > 0)
    }

    /// How many groups of bars it has.
    pub fn groups(&self) -> usize {
        self.bars.len()
    }

    /// Whether nothing but concrete is left with these parts of its groups of bars.
    pub fn is_bare(&self, shares: &[f64]) -> bool {
        self.profiles.is_empty() && shares.iter().all(|share| *share == 0.0)
    }

    /// Area of its outline and of what was added to it, m².
    pub fn gross_area(&self) -> EResult<f64> {
        let mut area = self.shape.0.build()?.properties().area;
        for Object(addition) in &self.additions {
            area += addition.shape.0.build()?.properties().area;
        }
        Ok(area)
    }

    /// Area of the bars of an option of one group, m².
    pub fn bar_area(&self, group: usize, option: usize) -> EResult<f64> {
        let bars = self.bars[group].0.build(option)?;
        Ok(bars.iter().map(|b| b.area).sum())
    }

    /// Area of the stirrups over their spacing with an option, adding all the webs, m.
    pub fn stirrup_area(&self, option: usize) -> EResult<f64> {
        let one = |w: &Object<WebInput>| w.0.stirrups(option).map(|s| s.area / s.spacing);
        self.webs.iter().map(one).sum()
    }

    /// What a choice puts in each group and web that has options.
    pub fn describe(&self, choice: &Choice) -> EResult<Value> {
        let (mut bars, mut stirrups) = (vec![], vec![]);
        for (group, (Object(b), &option)) in self.bars.iter().zip(&choice.bars).enumerate() {
            if !b.options.is_empty() {
                let placed = b.build(option)?;
                bars.push(json!({"group": group, "option": option,
                    "area": placed.first().map_or(0.0, |b| b.area), "count": placed.len()}));
            }
        }
        for Object(web) in &self.webs {
            if !web.stirrup_options.is_empty() {
                let s = web.stirrups(choice.stirrups)?;
                stirrups.push(
                    json!({"web": web.id, "option": choice.stirrups, "area": s.area,
                    "legs": s.legs, "spacing": s.spacing}),
                );
            }
        }
        Ok(json!({"bars": bars, "stirrups": stirrups}))
    }

    fn check_options(&self) -> EResult<()> {
        for Object(b) in &self.bars {
            let fixed = [b.area.is_some(), b.layout.is_some()];
            if fixed != [b.options.is_empty(); 2] {
                return Err(invalid(
                    "Each group of bars needs `area` and `layout`, or `options`.",
                ));
            }
        }
        let draws = |s: &StrengthInput| !(s.diagrams.is_empty() && s.balanced.is_empty());
        let drawn = self.strength.iter().any(|s| draws(&s.0));
        if drawn && self.has_options() && !self.has_demands() {
            return Err(invalid(
                "`diagrams` and `balanced` need fixed bars, or `demands` of the section that choose among its options: each member that has it chooses its own.",
            ));
        }
        for (group, Object(b)) in self.bars.iter().enumerate() {
            b.check_anchorage()
                .map_err(within(format!("bars of group {group}")))?;
        }
        if self.has_anchorage() {
            if self.has_construction() {
                return Err(invalid(
                    "`anchorage` of the bars does not go with `construction`.",
                ));
            }
            let shares: Vec<_> = self.bars.iter().map(|b| b.0.anchored(0)).collect();
            if self.is_bare(&shares) {
                return Err(invalid(
                    "no bar of the section works: the `available` length of all of them is 0.",
                ));
            }
        }
        let count = self.stirrup_options();
        for Object(web) in &self.webs {
            if web.stirrups.is_some() != web.stirrup_options.is_empty() {
                return Err(invalid(format!(
                    "Web {}: it needs one of `stirrups` and `stirrup_options`.",
                    web.id
                )));
            }
            let compared = self.shear.as_ref().is_some_and(|Object(s)| {
                [&s.y, &s.z].into_iter().flatten().any(|id| *id == web.id)
            });
            if !web.stirrup_options.is_empty() && !compared && web.demands.is_empty() {
                return Err(invalid(format!(
                    "Web {}: nothing would check its `stirrup_options`; name it in `y` or `z` of `shear`.",
                    web.id
                )));
            }
            if !web.stirrup_options.is_empty() && web.stirrup_options.len() != count {
                return Err(invalid(
                    "The webs share their hoops: they need the same number of `stirrup_options`.",
                ));
            }
        }
        let mut groups = self.bar_options().into_iter();
        let sections = groups.try_fold(1, |all: usize, n| all.checked_mul(n));
        if sections.is_none_or(|n| n > MAX_CHOICES) {
            return Err(invalid(format!(
                "The options of the bars make more than {MAX_CHOICES} sections."
            )));
        }
        let widest = self.service.as_ref().and_then(|s| s.0.widest_crack);
        if widest.is_some_and(|w| w <= 0.0) {
            return Err(invalid("`widest_crack` must be strictly positive."));
        }
        if widest.is_some() && self.bars.iter().all(|b| b.0.options.is_empty()) {
            return Err(invalid("`widest_crack` needs `options` in the bars."));
        }
        Ok(())
    }
}

impl Bars {
    fn anchorages(&self) -> impl Iterator<Item = &Anchorage> {
        let options = self.options.iter().filter_map(|o| o.0.anchorage.as_ref());
        self.anchorage.iter().chain(options).map(|a| &a.0)
    }

    /// Part of the force of its bars that works in the section with an option.
    fn anchored(&self, option: usize) -> f64 {
        let own = match self.options.get(option) {
            Some(Object(option)) => &option.anchorage,
            None => &self.anchorage,
        };
        own.as_ref().map_or(1.0, |a| a.0.share())
    }

    fn check_anchorage(&self) -> EResult<()> {
        if self.stress.is_some() && self.anchorages().count() > 0 {
            return Err(invalid(
                "`anchorage` is for bars without `stress`: a tendon also transfers its own.",
            ));
        }
        if self.anchorage.is_some() && !self.options.is_empty() {
            return Err(invalid(
                "with `options`, `anchorage` goes in each one: it depends on the bar.",
            ));
        }
        for own in self.anchorages() {
            if own.available < 0.0 || own.needed <= 0.0 {
                return Err(invalid(
                    "`available` of `anchorage` cannot be negative, and `needed` must be strictly positive.",
                ));
            }
            if own.available == 0.0 && !self.options.is_empty() {
                return Err(invalid(
                    "an option needs an `available` length: with 0 its bars do not work.",
                ));
            }
        }
        Ok(())
    }

    fn build(&self, option: usize) -> EResult<Vec<Bar>> {
        let (area, layout) = match (&self.layout, self.options.get(option)) {
            (_, Some(Object(o))) => (o.area, &o.layout.0),
            (Some(Object(layout)), None) => (self.area.unwrap_or(0.0), layout),
            _ => return Err(invalid("A group of bars has no such option.")),
        };
        match layout {
            Layout::Points { points } => {
                Ok(points.iter().map(|&[y, z]| Bar { area, y, z }).collect())
            }
            Layout::Rectangle {
                width,
                height,
                cover,
                along_width,
                along_height,
            } => {
                bounded(along_width.saturating_add(*along_height))?;
                Bar::rectangle(*width, *height, *cover, *along_width, *along_height, area)
            }
            Layout::Circle { radius, count } => {
                bounded(*count)?;
                Bar::circle(*radius, *count, area)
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

/// Stress of a tendon without bond in each check.
fn fixed(using: Use, stress: f64, at_strength: Option<f64>) -> f64 {
    at_strength
        .filter(|_| using != Use::Service)
        .unwrap_or(stress)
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

impl HingeInput {
    fn build(&self, section: Section) -> EResult<Hinge> {
        let limits = StrainLimits {
            crushing: self.crushing,
            uniform: self.uniform,
            steel: self.steel_limit,
        };
        Hinge::new(section, limits, self.factor.unwrap_or(1.0))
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

    pub fn stiffening(&self) -> Option<Stiffening> {
        self.curvature.as_ref().map(|Object(c)| Stiffening {
            tensile_strength: c.tensile_strength,
            persistence: c.persistence,
            shrinkage: c.shrinkage,
        })
    }

    fn check(&self, section: &Section) -> EResult<()> {
        if let Some(stiffening) = self.stiffening() {
            stiffening.check()?;
        }
        if self.widest_crack.is_some() && self.cracks.is_none() && self.bond.is_none() {
            return Err(invalid("`widest_crack` needs `cracks` or `bond`."));
        }
        if !section.has_steel() {
            return Err(invalid("The section needs at least one bar or profile."));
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
    fn stirrups(&self, option: usize) -> EResult<Stirrups> {
        let options = self.stirrup_options.get(option);
        let Object(s) = options
            .or(self.stirrups.as_ref())
            .ok_or_else(|| invalid("A web has no such option of stirrups."))?;
        Ok(Stirrups {
            area: s.area,
            legs: s.legs,
            spacing: s.spacing,
            strength: s.strength,
        })
    }

    fn build(&self, shape: &Shape, option: usize) -> EResult<WebParts> {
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
            stirrups: self.stirrups(option)?,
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
        let tube = tubes[0].or(tubes[1]);
        let plain = self
            .plain
            .as_ref()
            .map_or([None; 3], |Object(p)| [p.y, p.z, p.torsion]);
        if plain.iter().flatten().any(|v| *v <= 0.0) {
            return Err(invalid("Strengths in `plain` must be strictly positive."));
        }
        let taken = [sides[0].is_some(), sides[1].is_some(), tube.is_some()];
        if plain
            .iter()
            .zip(taken)
            .any(|(p, taken)| p.is_some() && taken)
        {
            return Err(invalid(
                "`plain` is only for shear without a web and torsion without a tube.",
            ));
        }
        if !taken.contains(&true) && plain == [None; 3] {
            return Err(invalid("`shear` needs `y`, `z`, or `plain`."));
        }
        let parts = ShearParts {
            sides,
            tube,
            exponent,
            plain,
        };
        parts.usage([0.0; 2], 0.0)?;
        for Object(d) in &self.demands {
            if parts.unresisted(d.shear, d.torsion) != [0.0; 3] {
                return Err(invalid(format!(
                    "Demand {} of `shear` has a force that nothing in the section resists.",
                    d.id
                )));
            }
        }
        Ok(parts)
    }
}

impl Options {
    pub fn section(&self, id: &str) -> EResult<&Input> {
        let found = self.sections.iter().find(|s| s.0.id == id);
        found
            .map(|s| &s.0)
            .ok_or_else(|| EngineError::new("ENG-E-0003", format!("section {id} is missing.")))
    }

    /// Whether a steel exists.
    pub fn has_steel(&self, id: &str) -> EResult<()> {
        material(&self.steels, id).map(|_| ())
    }

    /// The section with one choice among its options.
    pub fn build(&self, input: &Input, choice: &Choice) -> EResult<Built> {
        self.build_with(input, choice, &[])
    }

    /// The same with tendons of the structure.
    pub fn build_with(&self, input: &Input, choice: &Choice, strands: &[Strand]) -> EResult<Built> {
        self.build_parts(input, choice, strands)
            .map_err(|e| e.with("section_id", input.id.as_str()))
            .map_err(within(format!("Section {}", input.id)))
    }

    fn build_parts(&self, input: &Input, choice: &Choice, strands: &[Strand]) -> EResult<Built> {
        let shape = input.shape.0.build()?;
        let built = self.follow(input, choice)?;
        // Strain that a part has of its own when the outline has none, and its stress.
        let own = |i: usize| built.as_ref().and_then(|b| b.parts.get(i).copied());
        let section = |using: Use| {
            let concrete = |id: &str| {
                let m = material(&self.concretes, id)?;
                let built = match using {
                    Use::Service => {
                        let modulus = m.service_modulus.map(|e| e / (1.0 + choice.creep));
                        needed(modulus, Concrete::linear, "`service_modulus`")
                    }
                    _ => needed(m.of(using), |c| c.0.build(), "`curve`"),
                };
                built.map_err(within(format!("Concrete {id}")))
            };
            let steel = |id: &str| {
                let m = material(&self.steels, id)?;
                let built = match using {
                    Use::Service => {
                        let straight = |e| match m.service_yield {
                            Some(stress) => Steel::elastic_plastic(e, stress),
                            None => Steel::linear(e),
                        };
                        needed(m.service_modulus, straight, "`service_modulus`")
                    }
                    _ => needed(m.of(using), |c| c.0.build(), "`curve`"),
                };
                built.map_err(within(format!("Steel {id}")))
            };
            let mut section = Section::new(shape.clone(), concrete(&input.concrete)?);
            for Object(region) in &input.regions {
                section =
                    section.with_region(region.shape.0.build()?, concrete(&region.concrete)?)?;
            }
            // A connection that slips is for strength: in service nothing slips here.
            let slips = |limit: Option<f64>| limit.filter(|_| using != Use::Service);
            let first = input.bars.len();
            for (i, Object(p)) in input.profiles.iter().enumerate() {
                let plane = own(first + i).and_then(|(plane, _)| plane).or(p.initial);
                let (outline, steel) = (p.shape.0.build()?, steel(&p.steel)?);
                section = section.with_profile(outline, &steel, plane.unwrap_or_default())?;
                // A hinge loads other parts: it takes the profile whole, which is its most.
                let local = p.local_buckling.as_ref().filter(|_| using != Use::Hinge);
                if let Some(Object(local)) = local {
                    section = section.with_slender_walls(local.build()?)?;
                }
                if let Some(force) = slips(p.connection) {
                    section = section.with_connection(force)?;
                }
            }
            let first = first + input.profiles.len();
            for (i, Object(a)) in input.additions.iter().enumerate() {
                let plane = own(first + i).and_then(|(plane, _)| plane).or(a.initial);
                let (outline, concrete) = (a.shape.0.build()?, concrete(&a.concrete)?);
                section = section.with_addition(outline, concrete, plane.unwrap_or_default())?;
                if let Some(force) = slips(a.connection) {
                    section = section.with_connection(force)?;
                }
            }
            // Bars can be inside an addition.
            for (i, Object(bars)) in input.bars.iter().enumerate() {
                let option = choice.bars.get(i).copied().unwrap_or(0);
                let share = choice.shares.get(i).copied().unwrap_or(1.0) * bars.anchored(option);
                if share == 0.0 {
                    continue;
                }
                let (mut placed, steel) = (bars.build(option)?, steel(&bars.steel)?);
                for bar in &mut placed {
                    bar.area *= share;
                }
                let stress = own(i).map(|(_, stress)| stress).or(bars.stress);
                section = match (own(i).and_then(|(plane, _)| plane), stress) {
                    (None, Some(stress)) if bars.bonded == Some(false) => {
                        section.with_unbonded(placed, fixed(using, stress, bars.strength_stress))?
                    }
                    (Some(plane), Some(stress)) => {
                        let e = material(&self.steels, &bars.steel)?.service_modulus;
                        let plane = parts::stretched(&steel, plane, stress, e.unwrap_or(1.0))?;
                        section.with_tendons(placed, steel, plane)?
                    }
                    (None, Some(stress)) => {
                        let strain = steel.strain_at(stress)?;
                        section.with_tendons(placed, steel, [strain, 0.0, 0.0])?
                    }
                    _ => section.with_bars(placed, steel)?,
                };
            }
            for strand in strands {
                let bar = vec![strand.placed(input.origin(&shape))];
                section = if strand.bonded {
                    let steel = steel(&strand.steel)?;
                    let strain = steel.strain_at(strand.stress)?;
                    section.with_tendons(bar, steel, [strain, 0.0, 0.0])?
                } else {
                    let stress = fixed(using, strand.stress, strand.strength_stress);
                    section.with_unbonded(bar, stress)?
                };
            }
            Ok::<_, EngineError>(if input.centered {
                section.centered()
            } else {
                section
            })
        };
        let web = |w: &Object<WebInput>| {
            let built = w.0.build(&shape, choice.stirrups);
            built.map_err(within(format!("web {}", w.0.id)))
        };
        let webs = input.webs.iter().map(web).collect::<EResult<Vec<_>>>()?;
        let shear = match &input.shear {
            Some(Object(s)) => Some(s.build(&input.webs, &webs)?),
            None => None,
        };
        Ok(Built {
            strength: match &input.strength {
                Some(Object(s)) => Some(s.build(section(Use::Strength)?)?),
                None => None,
            },
            service: match &input.service {
                Some(Object(s)) => {
                    let section = section(Use::Service)?;
                    s.check(&section)?;
                    Some(section)
                }
                None => None,
            },
            hinge: match &input.hinge {
                Some(Object(h)) => Some(h.build(section(Use::Hinge)?)?),
                None => None,
            },
            webs,
            shear,
        })
    }

    /// Rows of the cases, cuts, and diagrams of its footings and straps.
    pub fn foundation_rows(&self) -> usize {
        let footings = self.footings.iter().map(|f| f.0.rows());
        let straps = self.straps.iter().map(|s| s.0.rows());
        footings.chain(straps).fold(0, usize::saturating_add)
    }

    pub fn validate(&self) -> EResult<()> {
        unique("concrete", self.concretes.iter().map(|m| &m.0.id))?;
        if self.concretes.iter().any(|m| m.0.service_yield.is_some()) {
            return Err(invalid("`service_yield` is only for steel."));
        }
        unique("steel", self.steels.iter().map(|m| &m.0.id))?;
        unique("section", self.sections.iter().map(|s| &s.0.id))?;
        let bare = self.slabs.is_empty() && self.footings.is_empty() && self.straps.is_empty();
        if self.sections.is_empty() && self.trusses.is_empty() && bare {
            return Err(invalid(
                "It needs at least one section, truss, slab, footing, or strap.",
            ));
        }
        for Object(section) in &self.sections {
            if section.strength.is_none()
                && section.service.is_none()
                && section.hinge.is_none()
                && section.webs.is_empty()
                && section.shear.is_none()
            {
                return Err(invalid(format!(
                    "Section {}: it needs `strength`, `service`, `hinge`, `webs`, or `shear`.",
                    section.id
                )));
            }
            unique(
                &format!("web in section {}:", section.id),
                section.webs.iter().map(|w| &w.0.id),
            )?;
            let place = within(format!("Section {}", section.id));
            section.check_options().map_err(&place)?;
            section.check_parts().map_err(place)?;
            // Every option once; the others stay at their last one.
            let groups = section.bar_options();
            let most = groups
                .iter()
                .copied()
                .fold(section.stirrup_options(), usize::max);
            for i in 0..most {
                let choice = Choice {
                    bars: groups.iter().map(|n| i.min(n - 1)).collect(),
                    stirrups: i.min(section.stirrup_options() - 1),
                    ..Choice::default()
                };
                self.build(section, &choice)?;
            }
        }
        Ok(())
    }

    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let count = |Object(s): &Object<Input>| {
            let rows = |layout: &Layout| match layout {
                Layout::Points { points } => points.len(),
                Layout::Rectangle {
                    along_width,
                    along_height,
                    ..
                } => along_width.saturating_add(*along_height).saturating_mul(2),
                Layout::Circle { count, .. } => *count,
            };
            let bars = s.bars.iter().map(|Object(b)| {
                let options = b.options.iter().map(|o| rows(&o.0.layout.0));
                let fixed = b.layout.iter().map(|l| rows(&l.0));
                options.chain(fixed).max().unwrap_or(0)
            });
            let bars = bars.fold(1, usize::saturating_add);
            let strength = s.strength.as_ref().map_or(0, |s| {
                let points = s.0.diagrams.iter().map(|d| d.0.points);
                let single = s.0.demands.len().saturating_add(s.0.balanced.len());
                points.fold(single, usize::saturating_add)
            });
            let service = s.service.as_ref().map_or(0, |s| s.0.demands.len());
            let webs: usize = s.webs.iter().map(|w| w.0.demands.len()).sum();
            let webs = webs + s.shear.as_ref().map_or(0, |s| s.0.demands.len());
            strength
                .saturating_add(service.saturating_mul(bars))
                .saturating_add(webs)
        };
        let trusses = self.trusses.iter().map(|t| t.0.rows());
        let sections = self.sections.iter().map(count);
        sections.chain(trusses).fold(0, usize::saturating_add)
    }
}

pub(crate) fn unique<'a>(what: &str, ids: impl Iterator<Item = &'a String>) -> EResult<()> {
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
    let o = &options.0;
    let apart = o.members.is_empty() && o.walls.is_empty() && o.deflections.is_empty();
    let based = o.footings.is_empty() && o.straps.is_empty();
    let apart = apart && o.slabs.is_empty() && based;
    let free = o.capacity_shears.is_empty() && o.joints.is_empty() && o.infill_pushes.is_empty();
    if !(apart && free) {
        return Err(invalid(
            "`members`, `walls`, `slabs`, `footings`, `straps`, `deflections`, `capacity_shears`, `joints`, and `infill_pushes` need a structure: use `concrete_design` with another analysis.",
        ));
    }
    options.0.validate()?;
    crate::concrete_trusses::validate_alone(e, o)?;
    for Object(section) in &options.0.sections {
        if section.has_options() && !section.has_demands() {
            return Err(invalid(format!(
                "Section {}: without demands there is nothing to choose its options.",
                section.id
            )));
        }
    }
    Ok(())
}
