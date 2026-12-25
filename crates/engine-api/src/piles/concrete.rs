//! Concrete of a group: the sections of its piles and of its cap, the perimeters where it can
//! punch, and its ties. The materials and sections are those of `concrete_design` of the piles.
use super::group::{Group, Shape};
use super::{invalid, missing, Options};
use crate::concrete_members::Asked;
use crate::concrete_punching::{Checked, Punching};
use crate::concrete_sections::{self, unique, within, Input};
use crate::concrete_slabs::strip_section;
use crate::extensions::optional;
use crate::foundations::{not_negative, positive};
use crate::input::Object;
use engine_core::EResult;
use engine_design::punching::Corners;
use engine_geo::pile::cap::{Cap, PerimeterCut, Point, SectionCut};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Concrete {
    /// Loads of the group.
    pub strength: Vec<String>,
    /// Those of service, for stresses and cracks.
    #[serde(default)]
    pub service: Vec<String>,
    /// Adds the tension of the struts of shear to the bars.
    #[serde(default)]
    pub shear_tension: bool,
    #[serde(default)]
    pub piles: Vec<Object<PileSection>>,
    #[serde(default)]
    pub cuts: Vec<Object<Cut>>,
    #[serde(default)]
    pub punching: Vec<Object<Around>>,
    #[serde(default, deserialize_with = "optional")]
    pub ties: Option<Object<Ties>>,
    #[serde(default, deserialize_with = "optional")]
    pub struts: Option<Object<StrutConcrete>>,
}

/// Section of the piles that share a head. Its y goes along their plane 1, and z along plane 2.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PileSection {
    pub head: String,
    pub section: String,
}

/// One of the `sections` of the cap. Its y goes along the cut, and z up.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cut {
    pub cut: String,
    pub section: String,
    /// Toward its normal, to where the shear is compared, m.
    #[serde(default)]
    shear_distance: f64,
}

/// Perimeters around a `column` or a `pile`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Around {
    #[serde(default, deserialize_with = "optional")]
    pub column: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    pub pile: Option<String>,
    punching: Object<Punching>,
}

/// Bars of each tie.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ties {
    /// m².
    area: f64,
    /// Pa.
    strength: f64,
    #[serde(default, deserialize_with = "optional")]
    anchorage: Option<Object<Anchorage>>,
}

/// Length of the bars of a tie beyond the node of a pile.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Anchorage {
    /// That there is, m.
    available: f64,
    /// That which their whole strength needs, m.
    needed: f64,
}

/// Stresses that the struts and nodes resist, Pa. Each one that is given is compared.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StrutConcrete {
    #[serde(default, deserialize_with = "optional")]
    pub strut_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub pile_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub column_stress: Option<f64>,
    /// Of the concrete that the ties grip over a pile, m.
    #[serde(default)]
    pub tie_height: f64,
}

impl Ties {
    pub fn resisted(&self) -> f64 {
        self.area * self.strength
    }

    /// Force that their anchorage holds, N, if it is given.
    pub fn anchored(&self) -> Option<f64> {
        let Object(own) = self.anchorage.as_ref()?;
        Some(self.resisted() * (own.available / own.needed).min(1.0))
    }

    fn check(&self) -> EResult<()> {
        if ![self.area, self.strength].into_iter().all(positive) {
            return Err(invalid("`area` and `strength` must be strictly positive."));
        }
        if let Some(Object(own)) = &self.anchorage {
            if ![own.available, own.needed].into_iter().all(positive) {
                return Err(invalid(
                    "`available` and `needed` of `anchorage` must be strictly positive.",
                ));
            }
        }
        Ok(())
    }
}

impl StrutConcrete {
    fn check(&self, group: &Group) -> EResult<()> {
        let given = [self.strut_stress, self.pile_stress, self.column_stress];
        if given.iter().all(Option::is_none) {
            return Err(invalid(
                "it needs `strut_stress`, `pile_stress`, or `column_stress`.",
            ));
        }
        if !given.into_iter().flatten().all(positive) {
            return Err(invalid("the stresses must be strictly positive."));
        }
        if !not_negative(self.tie_height) {
            return Err(invalid("`tie_height` cannot be negative."));
        }
        group.strut_shapes().map(|_| ())
    }
}

impl Concrete {
    pub fn asked<'a>(&'a self, section: &'a Input) -> Asked<'a> {
        Asked {
            section,
            strength: &self.strength,
            service: &self.service,
            shear_tension: self.shear_tension,
            slenderness: None,
        }
    }

    pub fn check(&self, options: &Options, group: &Group, loads: &[&str]) -> EResult<()> {
        if self.strength.is_empty() {
            return Err(invalid("it needs `strength`."));
        }
        for name in self.strength.iter().chain(&self.service) {
            if !loads.contains(&name.as_str()) {
                return Err(missing(format!("load {name} is missing.")));
            }
        }
        unique("strength load", self.strength.iter())?;
        unique("service load", self.service.iter())?;
        unique("section of head", self.piles.iter().map(|p| &p.0.head))?;
        for Object(pile) in &self.piles {
            let place = within(format!("section of head {}", pile.head));
            if !group.heads.iter().any(|h| h.0.id == pile.head) {
                return Err(place(missing("it is not in `heads`.")));
            }
            let section = options.design().and_then(|d| d.section(&pile.section));
            self.asked(section.map_err(&place)?)
                .validate(Some(loads))
                .map_err(place)?;
        }
        unique("cut", self.cuts.iter().map(|c| &c.0.cut))?;
        for Object(cut) in &self.cuts {
            let place = within(format!("cut {}", cut.cut));
            let check = || {
                if !not_negative(cut.shear_distance) {
                    return Err(invalid("`shear_distance` cannot be negative."));
                }
                let design = options.design()?;
                let section = design.section(&cut.section)?;
                if self.shear_tension && !section.resists_shear(1) {
                    return Err(invalid(format!(
                        "`shear_tension` needs `shear` along z in section {}.",
                        section.id
                    )));
                }
                strip_section(design, section, !self.service.is_empty())?;
                cut.sections(group, &group.bare_cap()?).map(|_| ())
            };
            check().map_err(place)?;
        }
        for (i, Object(around)) in self.punching.iter().enumerate() {
            let place = within(format!("punching[{i}]"));
            let check = || around.perimeters(group, &group.bare_cap()?).map(|_| ());
            check().map_err(place)?;
        }
        if let Some(Object(ties)) = &self.ties {
            let place = within("ties".into());
            if group.struts.is_none() {
                return Err(place(invalid("they need the `struts` of the group.")));
            }
            ties.check().map_err(place)?;
        }
        if let Some(Object(struts)) = &self.struts {
            let place = within("struts".into());
            if group.struts.is_none() {
                return Err(place(invalid("they need the `struts` of the group.")));
            }
            struts.check(group).map_err(place)?;
        }
        if self.piles.is_empty()
            && self.cuts.is_empty()
            && self.punching.is_empty()
            && self.ties.is_none()
            && self.struts.is_none()
        {
            return Err(invalid(
                "it needs `piles`, `cuts`, `punching`, `ties`, or `struts` to compare.",
            ));
        }
        Ok(())
    }
}

impl Cut {
    /// The section, and that where its shear is compared.
    pub fn sections(&self, group: &Group, cap: &Cap) -> EResult<[SectionCut; 2]> {
        let input = group.cap.as_ref().map(|c| &c.0);
        let found = input.and_then(|c| c.sections.iter().find(|s| s.0.id == self.cut));
        let Object(at) = found.ok_or_else(|| missing("it is not in `sections` of the cap."))?;
        let level = input.and_then(|c| c.middle).unwrap_or(0.0);
        let ([x, y], [nx, ny]) = (at.point, at.normal);
        let away = self.shear_distance / engine_core::math::hypot(nx, ny);
        Ok([
            cap.cut_section(at.point, at.normal, level)?,
            cap.cut_section([x + away * nx, y + away * ny], at.normal, level)?,
        ])
    }
}

impl Around {
    /// Each perimeter that lies on the cap, with the part of the cap inside it.
    pub fn perimeters(&self, group: &Group, cap: &Cap) -> EResult<Vec<(Checked, PerimeterCut)>> {
        let (at, shape) = group.surrounded(self.column.as_deref(), self.pile.as_deref())?;
        let shape = shape.ok_or_else(|| missing("it needs the `shape` of its column or head."))?;
        let Shape {
            diameter,
            size,
            angle,
        } = shape.0;
        let mut column = crate::concrete_punching::shape(size, diameter)?;
        if let engine_design::punching::Column::Rectangle { angle: own, .. } = &mut column {
            *own = angle;
        }
        let outline = group.cap.as_ref().map_or(&[][..], |c| &c.0.outline);
        let Object(punching) = &self.punching;
        let around = |distance: f64, rounded: bool| {
            shape.0.build()?.outline([at[0], at[1]], distance, rounded)
        };
        // One that goes beyond the whole cap does not punch.
        let mut reach = Vec::new();
        for distance in punching.distances() {
            let perimeter = around(distance, false)?;
            reach.push(!outline.iter().all(|p| holds(&perimeter, *p)));
        }
        let from = outline.iter().map(|p| [p[0] - at[0], p[1] - at[1]]);
        let found = punching.in_footing(column, from.collect(), &reach)?;
        let cut = |checked: Checked| {
            let rounded = matches!(checked.control.corners, Corners::Rounded);
            let inside = cap.cut_perimeter(around(checked.distance, rounded)?, at)?;
            Ok((checked, inside))
        };
        found.into_iter().map(cut).collect()
    }
}

/// Whether a point is inside a convex polygon, counterclockwise, or on it.
fn holds(polygon: &[Point], p: Point) -> bool {
    let next = polygon.iter().cycle().skip(1);
    polygon
        .iter()
        .zip(next)
        .all(|(a, b)| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) >= 0.0)
}

impl Options {
    pub fn design(&self) -> EResult<&concrete_sections::Options> {
        let found = self.concrete_design.as_ref();
        Ok(&found
            .ok_or_else(|| missing("its sections need `concrete_design` beside `groups`."))?
            .0)
    }
}
