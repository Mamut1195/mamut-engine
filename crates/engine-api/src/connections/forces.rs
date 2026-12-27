//! Concentrated forces on a member: on its web, on the flange that the bolts of a beam pull, and
//! on the plates that help both.
use super::{invalid, missing, named, Object, Options, Piece, Turn};
use crate::extensions::{nonempty, optional};
use crate::steel::{CurveInput, Factors};
use engine_connections::buckling::{Rule, Strut};
use engine_connections::web::{self, buckling_fit, flange_fit, Crippling, Spread};
use engine_connections::yield_line;
use engine_connections::yield_line::plastic_moment;
use engine_core::EResult;
use engine_design::steel::member_strength;
use serde::Deserialize;

/// What a code does with an elastic load that buckles a part.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BucklingRule {
    curve: Object<CurveInput>,
    factors: Object<Factors>,
}

impl BucklingRule {
    pub fn build(&self) -> Rule {
        Rule {
            curve: self.curve.0.build(),
            safety: self.factors.0.build(),
        }
    }
}

/// Web of a member under a force across its flange, with the strengths to compare.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Web {
    pub thickness: f64,
    #[serde(default = "single")]
    pub count: usize,
    /// Length of the member that takes the force, m.
    pub bearing: f64,
    /// From the middle of that length to the end of the member, m.
    #[serde(default, deserialize_with = "optional")]
    end: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    yielding: Option<Object<YieldingInput>>,
    #[serde(default, deserialize_with = "optional")]
    crippling: Option<Object<CripplingInput>>,
    #[serde(default, deserialize_with = "optional")]
    buckling: Option<Object<BucklingInput>>,
    #[serde(default, deserialize_with = "optional")]
    flange: Option<Object<FlangeInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub stiffeners: Option<Object<Stiffeners>>,
}

pub(super) fn single() -> usize {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct YieldingInput {
    depth: f64,
    slope: f64,
    #[serde(default, deserialize_with = "optional")]
    end_zone: Option<f64>,
    stress: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CripplingInput {
    coefficient: f64,
    slope: f64,
    offset: f64,
    exponent: f64,
    /// Thickness of the flange, m.
    flange: f64,
    depth: f64,
    modulus: f64,
    stress: f64,
}

/// A fit with `coefficient`, or a plate with `poisson`, `width`, and `rule`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BucklingInput {
    height: f64,
    modulus: f64,
    stress: f64,
    #[serde(default, deserialize_with = "optional")]
    coefficient: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    poisson: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    width: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    rule: Option<Object<BucklingRule>>,
}

/// A force, or a fit.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FlangeInput {
    #[serde(default, deserialize_with = "optional")]
    strength: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    coefficient: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    thickness: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    stress: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stiffeners {
    count: usize,
    width: f64,
    thickness: f64,
    length: f64,
    #[serde(default)]
    clip: f64,
    /// On the contact with the flange, and in shear along the web, Pa.
    stress: f64,
    shear_stress: f64,
    /// Least force that they take, N.
    #[serde(default)]
    pub least: f64,
    /// Of each line of weld, at both sides of every plate.
    #[serde(default, deserialize_with = "optional")]
    flange_weld: Option<Object<LineWeld>>,
    #[serde(default, deserialize_with = "optional")]
    web_weld: Option<Object<LineWeld>>,
    #[serde(default, deserialize_with = "optional")]
    buckling: Option<Object<StiffenerColumn>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LineWeld {
    throat: f64,
    /// On the throat, Pa.
    strength: f64,
}

impl LineWeld {
    /// Force per length that it resists, N/m.
    pub fn flow(&self) -> EResult<f64> {
        if !(self.throat > 0.0 && self.strength > 0.0) {
            return Err(invalid(
                "the `throat` and `strength` of a weld must be strictly positive.",
            ));
        }
        Ok(self.throat * self.strength)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StiffenerColumn {
    /// Length of web that works with the plates, m.
    strip: f64,
    /// Buckling length, m.
    length: f64,
    modulus: f64,
    stress: f64,
    rule: Object<BucklingRule>,
}

/// A demand factor and a strength: what a force of 1 N puts on a part, and what it resists.
pub(crate) type Part = (&'static str, f64, f64, &'static str);

/// Forces that a web resists, N. The ones that are `None` have no data.
pub(crate) struct WebStrengths {
    pub yielding: Option<f64>,
    pub crippling: Option<f64>,
    pub buckling: Option<f64>,
    pub flange: Option<f64>,
}

impl WebStrengths {
    /// Those that a push or a pull meets, with their names.
    pub fn against(&self, push: bool) -> impl Iterator<Item = (&'static str, f64)> {
        let own = if push {
            [
                ("web_yielding", self.yielding),
                ("web_crippling", self.crippling),
                ("web_buckling", self.buckling),
            ]
        } else {
            [
                ("web_yielding", self.yielding),
                ("flange_bending", self.flange),
                ("", None),
            ]
        };
        own.into_iter().filter_map(|(name, s)| Some((name, s?)))
    }
}

impl Web {
    fn web(&self) -> web::Web {
        web::Web {
            thickness: self.thickness,
            count: self.count,
            bearing: self.bearing,
            end: self.end,
        }
    }

    pub fn strengths(&self) -> EResult<WebStrengths> {
        let web = self.web();
        let yielding = self.yielding.as_ref().map(|Object(y)| {
            if self.end.is_some() && y.end_zone.is_none() {
                return Err(missing(
                    "`yielding` needs `end_zone` when the web has `end`: the distance to the end up to which the force spreads only to one side, 0 if the rule has none.",
                ));
            }
            let spread = Spread {
                depth: y.depth,
                slope: y.slope,
                end_zone: y.end_zone.unwrap_or(0.0),
            };
            web.yielding(spread, y.stress)
        });
        let crippling = self.crippling.as_ref().map(|Object(c)| {
            let fit = Crippling {
                coefficient: c.coefficient,
                slope: c.slope,
                offset: c.offset,
                exponent: c.exponent,
            };
            web.crippling(&fit, [c.flange, c.depth], [c.modulus, c.stress])
        });
        let buckling = self.buckling.as_ref().map(|Object(b)| {
            match (b.coefficient, b.poisson, b.width, &b.rule) {
                (Some(c), None, None, None) => {
                    let one = buckling_fit(c, [self.thickness, b.height], [b.modulus, b.stress])?;
                    Ok(one * self.count as f64)
                }
                (None, Some(poisson), Some(width), Some(Object(rule))) => {
                    let critical = web.critical(b.height, b.modulus, poisson)?;
                    let yielding = width * self.thickness * self.count as f64 * b.stress;
                    let Rule { curve, safety } = rule.build();
                    Ok(member_strength(yielding, critical, &curve, safety)?.strength)
                }
                _ => Err(invalid(
                    "`buckling` needs `coefficient`, or else `poisson`, `width`, and `rule`.",
                )),
            }
        });
        let flange = self.flange.as_ref().map(|Object(f)| {
            match (f.strength, f.coefficient, f.thickness, f.stress) {
                (Some(strength), None, None, None) if strength > 0.0 => Ok(strength),
                (None, Some(c), Some(t), Some(stress)) => flange_fit(c, t, stress),
                _ => Err(invalid(
                    "`flange` needs a positive `strength`, or else `coefficient`, `thickness`, and `stress`.",
                )),
            }
        });
        Ok(WebStrengths {
            yielding: yielding.transpose()?,
            crippling: crippling.transpose()?,
            buckling: buckling.transpose()?,
            flange: flange.transpose()?,
        })
    }

    pub fn check(&self) -> EResult<()> {
        let own = self.strengths()?;
        let all = [own.yielding, own.crippling, own.buckling, own.flange];
        if all.iter().all(Option::is_none) {
            return Err(missing(
                "a web needs something to compare: `yielding`, `crippling`, `buckling`, or `flange`.",
            ));
        }
        if let Some(Object(plates)) = &self.stiffeners {
            plates.parts(self.thickness, true)?;
        }
        Ok(())
    }
}

impl Stiffeners {
    /// What a force of 1 N puts on each part of the plates, and what it resists.
    pub fn parts(&self, web: f64, push: bool) -> EResult<Vec<Part>> {
        let plates = web::Stiffeners {
            count: self.count,
            width: self.width,
            thickness: self.thickness,
            length: self.length,
            clip: self.clip,
        };
        let positive = [self.stress, self.shear_stress].iter().all(|s| *s > 0.0);
        let welds = [&self.flange_weld, &self.web_weld];
        let mut lines = welds.iter().filter_map(|w| w.as_ref());
        if !positive || lines.any(|w| w.0.throat <= 0.0 || w.0.strength <= 0.0) {
            return Err(invalid(
                "the stresses of `stiffeners` and of their welds, and the throats, must be strictly positive.",
            ));
        }
        if self.least < 0.0 {
            return Err(invalid("`least` of `stiffeners` cannot be negative."));
        }
        let areas = plates.areas()?;
        let lengths = plates.contacts()?;
        let mut parts = vec![
            ("stiffener_flange", 1.0, areas[0] * self.stress, "N"),
            ("stiffener_web", 1.0, areas[1] * self.shear_stress, "N"),
        ];
        let names = ["stiffener_flange_weld", "stiffener_web_weld"];
        for ((name, weld), length) in names.into_iter().zip(welds).zip(lengths) {
            if let Some(Object(weld)) = weld {
                let share = 1.0 / (2.0 * self.count as f64 * length);
                parts.push((name, share, weld.throat * weld.strength, "N/m"));
            }
        }
        if let (Some(Object(c)), true) = (&self.buckling, push) {
            let [area, inertia] = plates.column(web, c.strip)?;
            let strut = Strut {
                area,
                inertia,
                length: c.length,
            };
            let found = strut.strength([c.modulus, c.stress], &c.rule.0.build())?;
            parts.push(("stiffener_buckling", 1.0, found.strength, "N"));
        }
        Ok(parts)
    }
}

/// A web with its own forces.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebForce {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub web: Object<Web>,
    #[serde(default)]
    pub actions: Vec<Object<Push>>,
}

/// Force across a flange, tension positive, and a moment about the middle of its length.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Push {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub force: f64,
    #[serde(default)]
    pub moment: f64,
}

/// Flange of a column that the bolts of a beam pull.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ColumnFlange {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    width: f64,
    gage: f64,
    rows: Vec<f64>,
    /// Lower and upper faces of a continuity plate, m.
    #[serde(default, deserialize_with = "optional")]
    stiffener: Option<[f64; 2]>,
    /// Height of the free end of the column, m.
    #[serde(default, deserialize_with = "optional")]
    end: Option<f64>,
    thickness: f64,
    stress: f64,
    /// Height of the axis of the beam, m, where the axial force acts.
    #[serde(default, deserialize_with = "optional")]
    pub(super) axis: Option<f64>,
    #[serde(default)]
    pub actions: Vec<Object<Turn>>,
}

impl ColumnFlange {
    pub fn flange(&self) -> yield_line::ColumnFlange {
        yield_line::ColumnFlange {
            width: self.width,
            gage: self.gage,
            rows: self.rows.clone(),
            stiffener: self.stiffener,
            end: self.end,
        }
    }
    pub fn plastic(&self) -> EResult<f64> {
        plastic_moment(self.thickness, self.stress)
    }

    /// Moment that an action brings to the flange, N·m.
    pub fn demand(&self, action: &Turn) -> EResult<f64> {
        action.about(self.axis, self.rows[0])
    }
}

named!(WebForce, ColumnFlange);

impl Piece for WebForce {
    fn id(&self) -> &String {
        self.names().0
    }
    fn actions(&self) -> Vec<&String> {
        self.names().1
    }
    fn width(&self) -> usize {
        8
    }
    fn check(&self, _: &Options) -> EResult<()> {
        self.web.0.check()?;
        let turned = self.actions.iter().any(|a| a.0.moment != 0.0);
        if turned && self.web.0.bearing <= 0.0 {
            return Err(missing(
                "a `moment` needs a `bearing` length greater than zero, over which it acts.",
            ));
        }
        Ok(())
    }
}

impl Piece for ColumnFlange {
    fn id(&self) -> &String {
        self.names().0
    }
    fn actions(&self) -> Vec<&String> {
        self.names().1
    }
    fn check(&self, _: &Options) -> EResult<()> {
        self.plastic()?;
        super::plates::check_turns(&self.actions)?;
        self.flange().check()?;
        for Object(action) in &self.actions {
            self.demand(action)?;
        }
        Ok(())
    }
}
