//! What a code adds to the mechanics, as the data that the caller fills.
use super::invalid;
use crate::extensions::{nonempty, optional};
use crate::input::Object;
use engine_core::EResult;
use engine_design::steel::{
    AxialRule, BendingLimits, BendingRule, CompressionLimits, Curve, EffectiveRule, Interaction,
    Lateral, Rules, Safety, ShearRule, TensionRule,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RulesInput {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    tension: Object<Tension>,
    compression: Object<Compression>,
    bending: Object<Bending>,
    shear: Object<ShearInput>,
    #[serde(default, deserialize_with = "optional")]
    effective_width: Option<Object<Effective>>,
    interaction: Vec<Object<Condition>>,
    #[serde(default, deserialize_with = "optional")]
    amplification: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    section: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tension {
    yielding: f64,
    /// Needed by a member with `net_area_share`.
    #[serde(default, deserialize_with = "optional")]
    rupture: Option<f64>,
}

/// All of them are written, 1 included, so that none is forgotten.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Factors {
    yield_stress: f64,
    stiffness: f64,
    strength: f64,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum CurveInput {
    Perry {
        imperfection: f64,
        plateau: f64,
        /// 1, the theory of a bar, without it.
        #[serde(default, deserialize_with = "optional")]
        weight: Option<f64>,
    },
    Exponential {
        base: f64,
        limit: f64,
        elastic: f64,
    },
    Winter {
        first: f64,
        second: f64,
    },
    Points {
        points: Vec<(f64, f64)>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Compression {
    factors: Object<Factors>,
    strong: Object<CurveInput>,
    weak: Object<CurveInput>,
    twist: Object<CurveInput>,
    walls: Object<CompressionWalls>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompressionWalls {
    #[serde(default, deserialize_with = "optional")]
    internal: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    outstand: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    round: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bending {
    factors: Object<Factors>,
    walls: Object<BendingWalls>,
    gradual: bool,
    elastic_share: f64,
    #[serde(default, deserialize_with = "optional")]
    shape_factor: Option<f64>,
    lateral: Object<LateralInput>,
}

/// Rows `[stress ratio, plastic, elastic]`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BendingWalls {
    #[serde(default)]
    internal: Vec<[f64; 3]>,
    #[serde(default)]
    outstand: Vec<[f64; 3]>,
    #[serde(default, deserialize_with = "optional")]
    round: Option<[f64; 2]>,
}

/// One of both.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LateralInput {
    #[serde(default, deserialize_with = "optional")]
    curve: Option<Object<CurveInput>>,
    #[serde(default, deserialize_with = "optional")]
    line: Option<Object<LineInput>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LineInput {
    plastic_length: f64,
    elastic_share: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShearInput {
    factors: Object<Factors>,
    curve: Object<CurveInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Effective {
    internal: Object<CurveInput>,
    outstand: Object<CurveInput>,
    near_share: f64,
    /// In compression.
    stress: EffectiveStress,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum EffectiveStress {
    Yield,
    Member,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Condition {
    /// Axial ratios where it applies: from 0, and without end, unless given.
    #[serde(default)]
    axial_from: f64,
    #[serde(default, deserialize_with = "optional")]
    axial_to: Option<f64>,
    coefficients: [f64; 3],
    exponents: [f64; 3],
}

impl Factors {
    pub fn build(&self) -> Safety {
        Safety {
            yield_stress: self.yield_stress,
            stiffness: self.stiffness,
            strength: self.strength,
        }
    }
}

impl CurveInput {
    pub fn build(&self) -> Curve {
        match self {
            Self::Perry {
                imperfection,
                plateau,
                weight,
            } => Curve::Perry {
                imperfection: *imperfection,
                plateau: *plateau,
                weight: weight.unwrap_or(1.0),
            },
            Self::Exponential {
                base,
                limit,
                elastic,
            } => Curve::Exponential {
                base: *base,
                limit: *limit,
                elastic: *elastic,
            },
            Self::Winter { first, second } => Curve::Winter {
                first: *first,
                second: *second,
            },
            Self::Points { points } => Curve::Points(points.clone()),
        }
    }
}

impl RulesInput {
    pub fn has_rupture(&self) -> bool {
        self.tension.0.rupture.is_some()
    }

    pub fn build(&self) -> EResult<Rules> {
        let (Object(compression), Object(bending)) = (&self.compression, &self.bending);
        let lateral = match (&bending.lateral.0.curve, &bending.lateral.0.line) {
            (Some(Object(curve)), None) => Lateral::Curve(curve.build()),
            (None, Some(Object(line))) => Lateral::Line {
                plastic_length: line.plastic_length,
                elastic_share: line.elastic_share,
            },
            _ => {
                return Err(invalid(
                    "`bending.lateral` needs `curve` or `line`, one of them.",
                ))
            }
        };
        let curves = [&compression.strong, &compression.weak, &compression.twist];
        let (pressed, bent) = (&compression.walls.0, &bending.walls.0);
        let condition = |Object(c): &Object<Condition>| Interaction {
            axial: [c.axial_from, c.axial_to.unwrap_or(f64::INFINITY)],
            coefficients: c.coefficients,
            exponents: c.exponents,
        };
        let covers = |ratio: f64| {
            let mut all = self.interaction.iter();
            all.any(|c| c.0.axial_from <= ratio && c.0.axial_to.is_none_or(|to| ratio <= to))
        };
        // Every end of a condition, and beyond the last one.
        let ends = self.interaction.iter().filter_map(|c| c.0.axial_to);
        if !covers(0.0) || !ends.into_iter().all(|to| covers(to * (1.0 + 1e-9))) {
            return Err(invalid(
                "`interaction` leaves some axial ratios without a condition: the first starts at 0, each one where another ends, and the last one has no `axial_to`.",
            ));
        }
        let rules = Rules {
            tension: TensionRule {
                yielding: self.tension.0.yielding,
                rupture: self.tension.0.rupture.unwrap_or(1.0),
            },
            compression: AxialRule {
                curves: curves.map(|curve| curve.0.build()),
                safety: compression.factors.0.build(),
                limits: CompressionLimits {
                    internal: pressed.internal,
                    outstand: pressed.outstand,
                    round: pressed.round,
                },
            },
            bending: BendingRule {
                safety: bending.factors.0.build(),
                limits: BendingLimits {
                    internal: bent.internal.clone(),
                    outstand: bent.outstand.clone(),
                    round: bent.round,
                },
                gradual: bending.gradual,
                elastic_share: bending.elastic_share,
                shape_factor: bending.shape_factor,
                lateral,
            },
            shear: ShearRule {
                safety: self.shear.0.factors.0.build(),
                curve: self.shear.0.curve.0.build(),
            },
            effective: self
                .effective_width
                .as_ref()
                .map(|Object(e)| EffectiveRule {
                    internal: e.internal.0.build(),
                    outstand: e.outstand.0.build(),
                    near_share: e.near_share,
                    at_buckling: e.stress == EffectiveStress::Member,
                }),
            interaction: self.interaction.iter().map(condition).collect(),
            amplification: self.amplification,
            section: self.section,
        };
        rules.check()?;
        Ok(rules)
    }
}
