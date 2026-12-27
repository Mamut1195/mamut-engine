//! Profiles, steels, rules, and buckling data that `steelMembers` and `steel_design` share.
//!
//! Here are the input and its checks, turned into `engine_design::steel`, which has the
//! mechanics. [`crate::run`] compares the members. The rules are those of the caller: the engine
//! knows no code.
mod profiles;
mod rules;

use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::Object;
use engine_core::{EResult, EngineError};
use engine_design::steel::{
    Bar, Critical, Elasticity, Hold, LateralFactors, Lengths, Profile, Rules, SectionStrength,
    Support,
};
use serde::Deserialize;

pub(crate) use profiles::{ProfileInput, ShapeInput};
pub(crate) use rules::{CurveInput, Factors, RulesInput};

/// Position x/L below which two places are the same.
const NEAR: f64 = 1e-9;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SteelInput {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    modulus: f64,
    shear_modulus: f64,
    yield_stress: f64,
    #[serde(default, deserialize_with = "optional")]
    ultimate_stress: Option<f64>,
}

/// Which profile, steel, and rules a member has, wherever its forces come from.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    /// The lightest that resists, if there are several.
    pub profiles: &'a [String],
    pub steel: &'a str,
    pub rules: &'a str,
    pub buckling: &'a BucklingInput,
    pub net_area_share: Option<f64>,
}

/// What holds a member: the effective lengths of its spans, or its supports.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BucklingInput {
    #[serde(default)]
    spans: Vec<Object<SpanInput>>,
    #[serde(default)]
    supports: Vec<Object<SupportInput>>,
    /// Point `[y, z]` where the transverse loads act; the shear center without it.
    #[serde(default, deserialize_with = "optional")]
    pub load_point: Option<[f64; 2]>,
    /// Factors of the diagrams about the strong and the weak axis when compression makes their
    /// moments grow; 1, the safe side, without them.
    #[serde(default, deserialize_with = "optional")]
    growth_factors: Option<[f64; 2]>,
}

/// Part of a member that buckles with some lengths.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpanInput {
    /// Part of the length, x/L; all of it without this.
    #[serde(default, deserialize_with = "optional")]
    range: Option<[f64; 2]>,
    /// Effective lengths, m.
    #[serde(default, deserialize_with = "optional")]
    lengths: Option<Object<LengthsInput>>,
    /// Effective lengths over that of the span.
    #[serde(default, deserialize_with = "optional")]
    length_factors: Option<Object<LengthsInput>>,
    /// Of the diagram of moments over a uniform one; 1, the safe side, without it.
    #[serde(default, deserialize_with = "optional")]
    moment_factor: Option<f64>,
    /// From the shear center to the transverse load, positive when it pushes toward it, m.
    #[serde(default, deserialize_with = "optional")]
    load_height: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    height_factor: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    monosymmetry_factor: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    growth_factors: Option<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LengthsInput {
    strong: f64,
    weak: f64,
    twist: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SupportInput {
    /// x/L.
    position: f64,
    #[serde(default)]
    holds: Vec<Movement>,
    #[serde(default)]
    springs: Vec<Object<SpringInput>>,
    #[serde(default, deserialize_with = "optional")]
    point: Option<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpringInput {
    movement: Movement,
    stiffness: f64,
}

/// Named after the axis of the bending that each one belongs to.
#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Movement {
    Strong,
    Weak,
    Twist,
    StrongSlope,
    WeakSlope,
    Warping,
}

/// Part of a member that is compared at once.
pub(crate) struct Stretch {
    pub range: [f64; 2],
    pub growth: [f64; 2],
    /// `None` with supports, which the whole member shares.
    lengths: Option<(Lengths, LateralFactors)>,
}

/// Profiles, steels, and rules, ready to use.
pub(crate) struct Library {
    pub profiles: Vec<Shape>,
    steels: Vec<Steel>,
    rules: Vec<Code>,
}

/// A profile and what a table changes in it.
pub(crate) struct Shape {
    pub id: String,
    pub profile: Profile,
    pub properties: engine_design::steel::Properties,
    shear_areas: Option<[f64; 2]>,
    pub wall_widths: Vec<f64>,
    pub elastic_shear_areas: bool,
}

struct Steel {
    id: String,
    material: Elasticity,
    yield_stress: f64,
    ultimate_stress: Option<f64>,
}

struct Code {
    id: String,
    rules: Rules,
    /// Whether they give the factor of rupture.
    rupture: bool,
}

pub(crate) fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

pub(crate) fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

impl SteelInput {
    fn build(&self) -> EResult<Steel> {
        let fields = [
            ("modulus", Some(self.modulus)),
            ("shear_modulus", Some(self.shear_modulus)),
            ("yield_stress", Some(self.yield_stress)),
            ("ultimate_stress", self.ultimate_stress),
        ];
        for (name, value) in fields {
            if !crate::foundations::positive(value.unwrap_or(1.0)) {
                return Err(invalid(format!("`{name}` must be strictly positive.")));
            }
        }
        if self.ultimate_stress.is_some_and(|u| u < self.yield_stress) {
            return Err(invalid("`ultimate_stress` is below `yield_stress`."));
        }
        let material = Elasticity {
            e: self.modulus,
            g: self.shear_modulus,
        };
        if !(0.0..0.5).contains(&material.poisson()) {
            return Err(invalid(
                "`modulus` and `shear_modulus` give a Poisson's ratio outside 0 to 0.5.",
            ));
        }
        Ok(Steel {
            id: self.id.clone(),
            material,
            yield_stress: self.yield_stress,
            ultimate_stress: self.ultimate_stress,
        })
    }
}

impl Library {
    pub fn new(
        profiles: &[Object<ProfileInput>],
        steels: &[Object<SteelInput>],
        rules: &[Object<RulesInput>],
    ) -> EResult<Self> {
        unique("profile", profiles.iter().map(|p| &p.0.id))?;
        unique("steel", steels.iter().map(|s| &s.0.id))?;
        unique("rules", rules.iter().map(|r| &r.0.id))?;
        let shape = |Object(p): &Object<ProfileInput>| {
            p.build().map_err(within(format!("profile {}", p.id)))
        };
        let steel =
            |Object(s): &Object<SteelInput>| s.build().map_err(within(format!("steel {}", s.id)));
        let code = |Object(r): &Object<RulesInput>| {
            let rules = r.build().map_err(within(format!("rules {}", r.id)))?;
            Ok(Code {
                id: r.id.clone(),
                rules,
                rupture: r.has_rupture(),
            })
        };
        Ok(Self {
            profiles: profiles.iter().map(shape).collect::<EResult<_>>()?,
            steels: steels.iter().map(steel).collect::<EResult<_>>()?,
            rules: rules.iter().map(code).collect::<EResult<_>>()?,
        })
    }

    fn steel(&self, id: &str) -> EResult<&Steel> {
        let found = self.steels.iter().find(|s| s.id == id);
        found.ok_or_else(|| missing(format!("steel {id} is missing.")))
    }

    fn code(&self, id: &str) -> EResult<&Code> {
        let found = self.rules.iter().find(|r| r.id == id);
        found.ok_or_else(|| missing(format!("rules {id} are missing.")))
    }

    pub fn shape(&self, id: &str) -> EResult<&Shape> {
        let found = self.profiles.iter().find(|p| p.id == id);
        found.ok_or_else(|| missing(format!("profile {id} is missing.")))
    }

    /// The options of a member, from the lightest.
    pub fn options(&self, asked: &Asked<'_>) -> EResult<Vec<&Shape>> {
        let mut found = Vec::with_capacity(asked.profiles.len());
        for id in asked.profiles {
            found.push(self.shape(id)?);
        }
        found.sort_by(|a, b| a.area().total_cmp(&b.area()));
        Ok(found)
    }

    pub fn bar<'a>(&'a self, asked: &Asked<'_>, shape: &'a Shape) -> EResult<Bar<'a>> {
        let steel = self.steel(asked.steel)?;
        Ok(Bar {
            profile: &shape.profile,
            properties: shape.properties,
            shear_areas: shape.shear_areas,
            wall_widths: &shape.wall_widths,
            material: steel.material,
            yield_stress: steel.yield_stress,
            ultimate_stress: steel.ultimate_stress,
        })
    }

    pub fn section<'a>(
        &'a self,
        asked: &Asked<'_>,
        shape: &'a Shape,
    ) -> EResult<SectionStrength<'a>> {
        let rules = &self.code(asked.rules)?.rules;
        SectionStrength::new(self.bar(asked, shape)?, rules)
    }

    /// Whether the rules make the moments of a compressed member grow.
    pub fn grows(&self, asked: &Asked<'_>) -> EResult<bool> {
        Ok(self.code(asked.rules)?.rules.amplification.is_some())
    }

    /// Checks what a member asks for. `loaded` says whether some forces will choose its profile.
    pub fn check(&self, asked: &Asked<'_>, loaded: bool) -> EResult<()> {
        if asked.profiles.is_empty() {
            return Err(invalid("`profiles` needs at least one."));
        }
        unique("profile", asked.profiles.iter())?;
        if asked.profiles.len() > 1 && !loaded {
            return Err(invalid(
                "it has several `profiles` and no loads to choose among them.",
            ));
        }
        self.options(asked)?;
        let steel = self.steel(asked.steel)?;
        let code = self.code(asked.rules)?;
        if let Some(share) = asked.net_area_share {
            if !(share > 0.0 && share <= 1.0) {
                return Err(invalid("`net_area_share` is above 0 and up to 1."));
            }
            if steel.ultimate_stress.is_none() || !code.rupture {
                return Err(invalid(
                    "`net_area_share` needs `ultimate_stress` in its steel and `tension.rupture` in its rules.",
                ));
            }
        }
        asked.buckling.stretches(1.0).map(|_| ())?;
        asked.buckling.supports(1.0).map(|_| ())
    }
}

impl Shape {
    pub fn area(&self) -> f64 {
        self.properties.gross.area
    }
}

impl Movement {
    fn set(self, support: &mut Support, hold: Hold) -> EResult<()> {
        let place = match self {
            Self::Strong => &mut support.u,
            Self::Weak => &mut support.v,
            Self::Twist => &mut support.twist,
            Self::StrongSlope => &mut support.u_slope,
            Self::WeakSlope => &mut support.v_slope,
            Self::Warping => &mut support.warping,
        };
        if *place != Hold::Free {
            return Err(invalid("a support holds the same movement twice."));
        }
        *place = hold;
        Ok(())
    }
}

impl BucklingInput {
    /// Real supports of a member of some length, or none if it has spans.
    pub fn supports(&self, length: f64) -> EResult<Vec<Support>> {
        let build = |Object(input): &Object<SupportInput>| {
            if !(0.0..=1.0).contains(&input.position) {
                return Err(invalid("`position` of a support is x/L, from 0 to 1."));
            }
            if input.holds.is_empty() && input.springs.is_empty() {
                return Err(invalid("a support needs `holds` or `springs`."));
            }
            let mut support = Support {
                point: input.point,
                ..Support::free(input.position * length)
            };
            for movement in &input.holds {
                movement.set(&mut support, Hold::Rigid)?;
            }
            for Object(spring) in &input.springs {
                if !crate::foundations::positive(spring.stiffness) {
                    return Err(invalid(
                        "`stiffness` of a spring must be strictly positive.",
                    ));
                }
                spring
                    .movement
                    .set(&mut support, Hold::Spring(spring.stiffness))?;
            }
            Ok(support)
        };
        self.supports.iter().map(build).collect()
    }

    /// Parts of a member of some length that are compared apart.
    pub fn stretches(&self, length: f64) -> EResult<Vec<Stretch>> {
        let growth = |given: Option<[f64; 2]>| {
            let given = given.unwrap_or([1.0; 2]);
            if given.iter().all(|v| crate::foundations::positive(*v)) {
                Ok(given)
            } else {
                Err(invalid("`growth_factors` must be strictly positive."))
            }
        };
        if self.spans.is_empty() == self.supports.is_empty() {
            return Err(invalid(
                "`buckling` needs `spans`, with their effective lengths, or `supports`, and not both.",
            ));
        }
        if self.spans.is_empty() {
            return Ok(vec![Stretch {
                range: [0.0, 1.0],
                growth: growth(self.growth_factors)?,
                lengths: None,
            }]);
        }
        if self.load_point.is_some() || self.growth_factors.is_some() {
            return Err(invalid(
                "`load_point` and `growth_factors` of `buckling` go with `supports`; a span has its own.",
            ));
        }
        let mut reached = 0.0;
        let mut found = Vec::with_capacity(self.spans.len());
        for (i, Object(span)) in self.spans.iter().enumerate() {
            let place = within(format!("spans[{i}]"));
            let stretch = span
                .build(length, growth(span.growth_factors)?)
                .map_err(&place)?;
            let [from, to] = stretch.range;
            if (from - reached).abs() > NEAR || to <= from {
                return Err(place(invalid(format!(
                    "its `range` has to start at x/L = {reached}, where the one before ends, and go forward."
                ))));
            }
            reached = to;
            found.push(stretch);
        }
        if (reached - 1.0).abs() > NEAR {
            return Err(invalid(format!(
                "the spans end at x/L = {reached}, and the member at 1."
            )));
        }
        Ok(found)
    }
}

impl SpanInput {
    fn build(&self, length: f64, growth: [f64; 2]) -> EResult<Stretch> {
        let range = self.range.unwrap_or([0.0, 1.0]);
        if range.iter().any(|v| !v.is_finite()) {
            return Err(invalid("`range` must be finite."));
        }
        let (Object(given), scale) = match (&self.lengths, &self.length_factors) {
            (Some(lengths), None) => (lengths, 1.0),
            (None, Some(factors)) => (factors, length * (range[1] - range[0])),
            _ => {
                return Err(invalid(
                    "it needs `lengths`, in m, or `length_factors`, over that of the span, and not both.",
                ))
            }
        };
        let lengths = [given.strong, given.weak, given.twist];
        if !lengths.iter().all(|v| crate::foundations::positive(*v)) {
            return Err(invalid("the effective lengths must be strictly positive."));
        }
        if self.load_height.is_some() != self.height_factor.is_some() {
            return Err(invalid("`load_height` and `height_factor` go together."));
        }
        let factors = LateralFactors {
            moment: self.moment_factor.unwrap_or(1.0),
            height: self.height_factor.unwrap_or(0.0),
            monosymmetry: self.monosymmetry_factor.unwrap_or(1.0),
            load_height: self.load_height.unwrap_or(0.0),
        };
        if !crate::foundations::positive(factors.moment) {
            return Err(invalid("`moment_factor` must be strictly positive."));
        }
        if !(factors.height.is_finite()
            && factors.monosymmetry.is_finite()
            && factors.load_height.is_finite())
        {
            return Err(invalid("the lateral buckling data must be finite."));
        }
        let [strong, weak, torsion] = lengths.map(|v| v * scale);
        Ok(Stretch {
            range,
            growth,
            lengths: Some((
                Lengths {
                    strong,
                    weak,
                    torsion,
                },
                factors,
            )),
        })
    }
}

impl Stretch {
    /// Loads that buckle it, if it has lengths.
    pub fn critical(&self, bar: &Bar<'_>) -> EResult<Option<Critical>> {
        let Some((lengths, factors)) = self.lengths else {
            return Ok(None);
        };
        Critical::of_lengths(bar, lengths, factors).map(Some)
    }

    /// Whether it has a place x/L.
    pub fn has(&self, position: f64) -> bool {
        self.range[0] - NEAR <= position && position <= self.range[1] + NEAR
    }
}
