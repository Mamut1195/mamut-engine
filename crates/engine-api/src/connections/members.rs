//! Sections and bars with holes: plates in shear and bending, coped webs, and what is joined
//! only by a part of it.
use super::forces::BucklingRule;
use super::joints::{MemberEnd, Profile};
use super::{invalid, missing, named, one, Object, Options, Piece};
use crate::extensions::{nonempty, optional};
use engine_connections::buckling::{Panel, Strut};
use engine_connections::net::{
    net_width, shear_area, shear_lag, tube_eccentricity, NetHole, Section, Slab,
};
use engine_connections::shares::EndForces;
use engine_core::{EResult, EngineError};
use engine_design::steel::{Edge, Elasticity, MemberStrength};
use serde::Deserialize;

/// How the stress of a moment goes over a section.
#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Distribution {
    /// The worst edge.
    #[default]
    Elastic,
    /// Over the plastic modulus.
    Plastic,
}

/// Stresses that a section resists, Pa.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Resisted {
    pub normal_stress: f64,
    pub shear_stress: f64,
    #[serde(default = "one")]
    pub interaction: f64,
    #[serde(default)]
    pub distribution: Distribution,
}

/// A section without its holes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Net {
    /// Each one from a height to another, and its width, m.
    holes: Vec<Slab>,
    normal_stress: f64,
    shear_stress: f64,
    #[serde(default = "one")]
    interaction: f64,
    #[serde(default)]
    distribution: Distribution,
}

impl Net {
    pub fn resisted(&self) -> Resisted {
        Resisted {
            normal_stress: self.normal_stress,
            shear_stress: self.shear_stress,
            interaction: self.interaction,
            distribution: self.distribution,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EdgeInput {
    Free,
    Simple,
    Clamped,
}

/// Plate between two sections that buckles under the stresses of one of them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PanelInput {
    length: f64,
    /// Lower and upper heights, m; the whole section without them.
    #[serde(default, deserialize_with = "optional")]
    range: Option<[f64; 2]>,
    thickness: f64,
    /// Top and bottom.
    edges: [EdgeInput; 2],
    modulus: f64,
    shear_modulus: f64,
    stress: f64,
    #[serde(default, deserialize_with = "optional")]
    coefficient: Option<f64>,
    #[serde(default = "one")]
    moment_factor: f64,
    rule: Object<BucklingRule>,
}

/// Slabs of a section, whole and net, and what they resist.
pub(crate) struct Checked<'a> {
    pub slabs: Vec<Slab>,
    pub web: f64,
    pub gross: Option<Resisted>,
    pub net: Option<&'a Net>,
    pub panel: Option<&'a PanelInput>,
}

/// Properties of a section, and its area in shear.
pub(crate) type Sized = (Section, f64);

impl Checked<'_> {
    pub fn whole(&self) -> EResult<Sized> {
        Ok((
            Section::new(&self.slabs)?,
            shear_area(&self.slabs, self.web)?,
        ))
    }

    pub fn net(&self) -> EResult<Option<Sized>> {
        let Some(net) = self.net else {
            return Ok(None);
        };
        let holes = net.holes.iter().map(|[low, high, width]| {
            if *width <= 0.0 {
                return Err(invalid("the width of a hole must be strictly positive."));
            }
            Ok([*low, *high, -width])
        });
        let mut slabs = self.slabs.clone();
        slabs.extend(holes.collect::<EResult<Vec<_>>>()?);
        Ok(Some((Section::new(&slabs)?, shear_area(&slabs, self.web)?)))
    }

    /// Panel, with its normal stresses at the top and the bottom, and its shear stress, Pa.
    fn panel_stresses(
        &self,
        own: &PanelInput,
        forces: &EndForces,
        about: f64,
    ) -> EResult<(Panel, [f64; 2], f64)> {
        let (section, area) = self.whole()?;
        let [top, bottom] = section.edges(forces, about)?;
        let [low, high] = own.range.unwrap_or(section.range);
        if low < section.range[0] || high > section.range[1] {
            return Err(invalid(
                "the `range` of `buckling` goes out of the section.",
            ));
        }
        let slope = (top - bottom) / (section.range[1] - section.range[0]);
        let at = |y: f64| bottom + slope * (y - section.range[0]);
        Ok((
            own.panel(high - low),
            [at(high), at(low)],
            forces.shear / area,
        ))
    }

    /// Strength of the panel, as a factor of the forces; `None` if nothing can buckle it.
    pub fn buckling(&self, forces: &EndForces, about: f64) -> EResult<Option<MemberStrength>> {
        let Some(own) = self.panel else {
            return Ok(None);
        };
        let (panel, normal, shear) = self.panel_stresses(own, forces, about)?;
        panel.strength(normal, shear, &own.rule.0.build())
    }

    /// Largest normal stress of the panel and its shear stress, Pa, each with what buckles it
    /// without the other; `None` if it cannot.
    pub fn buckling_parts(&self, forces: &EndForces, about: f64) -> EResult<[Option<[f64; 2]>; 2]> {
        let Some(own) = self.panel else {
            return Ok([None; 2]);
        };
        let (panel, normal, shear) = self.panel_stresses(own, forces, about)?;
        let rule = own.rule.0.build();
        let part = |stress: f64, found: Option<MemberStrength>| {
            found.map(|found| [stress, stress * found.strength])
        };
        let peak = normal[0].abs().max(normal[1].abs());
        Ok([
            part(peak, panel.strength(normal, 0.0, &rule)?),
            part(shear.abs(), panel.strength([0.0; 2], shear, &rule)?),
        ])
    }

    pub fn check(&self) -> EResult<()> {
        self.whole()?;
        self.net()?;
        let net = self.net.map(Net::resisted);
        for resisted in self.gross.iter().chain(&net) {
            if resisted.normal_stress <= 0.0 || resisted.shear_stress <= 0.0 {
                return Err(invalid(
                    "`normal_stress` and `shear_stress` must be strictly positive.",
                ));
            }
            engine_connections::shares::combined(&[0.0], resisted.interaction)?;
        }
        // Any force that pushes finds a wrong panel.
        let push = EndForces {
            axial: -1.0,
            shear: 0.0,
            moment: 0.0,
        };
        self.buckling(&push, 0.0).map(|_| ())
    }
}

impl PanelInput {
    fn panel(&self, height: f64) -> Panel {
        Panel {
            length: self.length,
            height,
            thickness: self.thickness,
            edges: self.edges.map(|edge| match edge {
                EdgeInput::Free => Edge::Free,
                EdgeInput::Simple => Edge::Simple,
                EdgeInput::Clamped => Edge::Clamped,
            }),
            material: Elasticity {
                e: self.modulus,
                g: self.shear_modulus,
            },
            yield_stress: self.stress,
            coefficient: self.coefficient,
            moment_factor: self.moment_factor,
        }
    }
}

/// Section of a member or a plate at one place.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MemberSection {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default, deserialize_with = "optional")]
    profile: Option<Object<Profile>>,
    /// Each one from a height to another, and its width, m.
    #[serde(default)]
    slabs: Vec<Slab>,
    /// Thickness that takes shear, m; that of the profile without it.
    #[serde(default, deserialize_with = "optional")]
    web: Option<f64>,
    /// Height at which the axial force acts, m; the centroid without it.
    #[serde(default, deserialize_with = "optional")]
    pub height: Option<f64>,
    /// From the shear to the section, m.
    #[serde(default)]
    pub eccentricity: f64,
    #[serde(default, deserialize_with = "optional")]
    gross: Option<Object<Resisted>>,
    #[serde(default, deserialize_with = "optional")]
    net: Option<Object<Net>>,
    #[serde(default, deserialize_with = "optional")]
    buckling: Option<Object<PanelInput>>,
    #[serde(default)]
    pub actions: Vec<Object<MemberEnd>>,
}

impl MemberSection {
    pub fn checked(&self) -> EResult<Checked<'_>> {
        let (slabs, web) = match (&self.profile, self.slabs.is_empty()) {
            (Some(Object(p)), true) => (p.slabs()?, Some(p.web)),
            (None, false) => (self.slabs.clone(), None),
            _ => {
                return Err(invalid(
                    "a section needs its `profile` or its `slabs`, and not both.",
                ))
            }
        };
        let web = self
            .web
            .or(web)
            .ok_or_else(|| missing("`slabs` need `web`, the thickness that takes the shear."))?;
        Ok(Checked {
            slabs,
            web,
            gross: self.gross.as_ref().map(|Object(g)| Resisted { ..*g }),
            net: self.net.as_ref().map(|Object(n)| n),
            panel: self.buckling.as_ref().map(|Object(b)| b),
        })
    }

    /// The forces at the section, where the shear also bends.
    pub fn forces(&self, action: &MemberEnd) -> EndForces {
        let mut forces = action.forces();
        // Hogging: the shear is the force of the other part, down, on a part that goes on.
        forces.moment += forces.shear * self.eccentricity;
        forces
    }
}

/// Bar or plate in tension or compression, with holes or joined only in part.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tie {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Of the whole section, m²; that of its parts without it.
    #[serde(default, deserialize_with = "optional")]
    area: Option<f64>,
    #[serde(default)]
    parts: Vec<Object<TiePart>>,
    #[serde(default, deserialize_with = "optional")]
    lag: Option<Object<Lag>>,
    /// On the gross and on the net area, Pa.
    #[serde(default, deserialize_with = "optional")]
    pub stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub net_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    buckling: Option<Object<TieBuckling>>,
    #[serde(default)]
    pub actions: Vec<Object<Axial>>,
}

/// Axial force, tension positive.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Axial {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub force: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TiePart {
    width: f64,
    thickness: f64,
    #[serde(default = "single")]
    count: usize,
    #[serde(default)]
    holes: Vec<Object<PartHole>>,
}

fn single() -> usize {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartHole {
    /// Along the force, and across it from one side of the part, m.
    at: [f64; 2],
    size: f64,
}

/// A `factor`, or an `eccentricity` or a `tube` with a `length`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lag {
    #[serde(default, deserialize_with = "optional")]
    factor: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    eccentricity: Option<f64>,
    /// Sizes of a slotted tube along the plate and across it, by the middle of its walls, m.
    #[serde(default, deserialize_with = "optional")]
    tube: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    length: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TieBuckling {
    /// Buckling length, with its factor, m.
    length: f64,
    /// Of the section, m⁴; that of its parts, each about itself, without it.
    #[serde(default, deserialize_with = "optional")]
    inertia: Option<f64>,
    modulus: f64,
    stress: f64,
    rule: Object<BucklingRule>,
}

/// Areas and strengths of a [`Tie`].
pub(crate) struct TieStrength {
    pub area: f64,
    pub net_area: f64,
    pub lag: f64,
    pub buckling: Option<MemberStrength>,
}

impl Tie {
    pub fn strength(&self) -> EResult<TieStrength> {
        let (mut whole, mut lost, mut inertia) = (0.0, 0.0, 0.0);
        for (i, Object(part)) in self.parts.iter().enumerate() {
            let holes: Vec<_> = part
                .holes
                .iter()
                .map(|Object(h)| NetHole {
                    at: h.at,
                    size: h.size,
                })
                .collect();
            if part.thickness <= 0.0 || part.count == 0 {
                return Err(invalid(format!(
                    "parts {i}: `thickness` and `count` must be strictly positive."
                )));
            }
            let net = net_width(part.width, &holes)
                .map_err(crate::concrete_sections::within(format!("parts {i}")))?;
            let t = part.thickness * part.count as f64;
            whole += part.width * t;
            lost += (part.width - net) * t;
            inertia += part.width * t * part.thickness * part.thickness / 12.0;
        }
        let area = self.area.unwrap_or(whole);
        if area <= 0.0 || area < whole * (1.0 - 1e-9) {
            return Err(invalid(
                "a tie needs its `parts`, or an `area` that is not less than that of its `parts`.",
            ));
        }
        let lag = match &self.lag {
            None => 1.0,
            Some(Object(lag)) => lag.factor()?,
        };
        let buckling = self.buckling.as_ref().map(|Object(b)| {
            if b.inertia.is_none() && self.area.is_some() {
                return Err(missing(
                    "`buckling` of a tie with its own `area` needs its `inertia`.",
                ));
            }
            let strut = Strut {
                area,
                inertia: b.inertia.unwrap_or(inertia),
                length: b.length,
            };
            strut.strength([b.modulus, b.stress], &b.rule.0.build())
        });
        Ok(TieStrength {
            area,
            net_area: area - lost,
            lag,
            buckling: buckling.transpose()?,
        })
    }
}

impl Lag {
    fn factor(&self) -> EResult<f64> {
        let factor = match (self.factor, self.eccentricity, self.tube, self.length) {
            (Some(factor), None, None, None) => factor,
            (None, Some(x), None, Some(length)) => shear_lag(x, length)?,
            (None, None, Some(tube), Some(length)) => shear_lag(tube_eccentricity(tube)?, length)?,
            _ => {
                return Err(invalid(
                    "`lag` needs its `factor`, or an `eccentricity` or a `tube` with its `length`.",
                ))
            }
        };
        if !(factor > 0.0 && factor <= 1.0) {
            return Err(invalid(
                "the `factor` of `lag` goes from 0 to 1, without 0.",
            ));
        }
        Ok(factor)
    }
}

named!(MemberSection, Tie);

impl Piece for MemberSection {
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
        if self.gross.is_none() && self.net.is_none() && self.buckling.is_none() {
            return Err(missing(
                "a section needs something to compare: `gross`, `net`, or `buckling`.",
            ));
        }
        let finite = self.eccentricity.is_finite() && self.height.is_none_or(f64::is_finite);
        if !finite {
            return Err(EngineError::new(
                "ENG-E-0008",
                "`height` and `eccentricity` must be finite.",
            ));
        }
        self.checked()?.check()
    }
}

impl Piece for Tie {
    fn id(&self) -> &String {
        self.names().0
    }
    fn actions(&self) -> Vec<&String> {
        self.names().1
    }
    fn check(&self, _: &Options) -> EResult<()> {
        if self
            .stress
            .iter()
            .chain(&self.net_stress)
            .any(|s| *s <= 0.0)
        {
            return Err(invalid(
                "`stress` and `net_stress` must be strictly positive.",
            ));
        }
        if self.stress.is_none() && self.net_stress.is_none() && self.buckling.is_none() {
            return Err(missing(
                "a tie needs something to compare: `stress`, `net_stress`, or `buckling`.",
            ));
        }
        self.strength().map(|_| ())
    }
}
