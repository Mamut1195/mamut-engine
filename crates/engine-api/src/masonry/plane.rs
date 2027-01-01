//! Walls alone that work in their plane, and infills of frames.
use super::{
    check, check_length, invalid, missing, not_negative, positive, Hole, Options, Reinforcement,
    Sections,
};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::Object;
use engine_core::EResult;
use engine_design::masonry::infill::{self, EndForces, FixedMember, Seats, StrutModes};
use engine_design::masonry::pier::{self, shape_factor, Axial, Ends, Masonry, Strengths};
use engine_design::masonry::stiffness::{self, Joined, PierShare};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pier {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    masonry: String,
    length: f64,
    thickness: f64,
    height: f64,
    /// Both ends keep their rotation.
    #[serde(default)]
    fixed: bool,
    /// From the base to where the moment is zero, m.
    #[serde(default, deserialize_with = "optional")]
    shear_span: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    reinforcement: Option<Object<Reinforcement>>,
    pub demands: Vec<Object<PierDemand>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PierDemand {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// At the top, N.
    compression: f64,
    /// Own weight, N.
    #[serde(default)]
    weight: f64,
    #[serde(default, deserialize_with = "optional")]
    pub shear: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PerforatedWall {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    masonry: String,
    length: f64,
    height: f64,
    thickness: f64,
    openings: Vec<Object<Hole>>,
    #[serde(default)]
    pub demands: Vec<Object<WallDemand>>,
}

/// At the top of the wall.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WallDemand {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default)]
    shear: f64,
    #[serde(default)]
    moment: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Infill {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    masonry: String,
    length: f64,
    height: f64,
    thickness: f64,
    /// Along the diagonal, Pa; that of the masonry unless given.
    #[serde(default, deserialize_with = "optional")]
    modulus: Option<f64>,
    /// Strength along the diagonal, Pa.
    compression: f64,
    /// Strength against the frame, Pa.
    corner: f64,
    /// Compression that it already carries, N.
    #[serde(default)]
    weight: f64,
    /// `mainstone` or `contact`.
    #[serde(default, deserialize_with = "optional")]
    width_method: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    width: Option<f64>,
    /// `EI`, N·m².
    column_stiffness: f64,
    beam_stiffness: f64,
    /// Between beam axes, m.
    #[serde(default, deserialize_with = "optional")]
    column_height: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    frame: Option<Object<Frame>>,
    #[serde(default)]
    pub demands: Vec<Object<StrutDemand>>,
}

/// Members that the strut pushes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    column_length: f64,
    beam_length: f64,
    /// Of the strut over its strength without factors.
    overstrength: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StrutDemand {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Along the diagonal, N.
    pub force: f64,
}

/// Perforated wall with the forces of its demands on every pier.
pub(crate) struct Solved {
    pub joined: Joined,
    /// As if it had no openings, N/m.
    pub solid: f64,
    /// One list of piers for each demand.
    pub demands: Vec<Vec<PierShare>>,
}

pub(crate) struct Strut {
    pub diagonal: f64,
    pub width: f64,
    pub contact: [f64; 2],
    pub stiffness: f64,
    /// Modulus times the area of the diagonal, N.
    pub axial: f64,
    /// With their factors.
    pub modes: StrutModes,
    /// Least force along the diagonal without factors, N.
    pub plain: f64,
    pub panel: infill::Infill,
    pub frame: Option<Push>,
}

/// What the strut does to the frame at its strength.
pub(crate) struct Push {
    pub force: f64,
    pub seats: Seats,
    pub column: EndForces,
    pub beam: EndForces,
}

impl Pier {
    pub fn reinforced(&self) -> bool {
        self.reinforcement.is_some()
    }

    /// Strength with each demand.
    pub fn solve(&self, options: &Options, sections: &Sections) -> EResult<Vec<Strengths>> {
        if self.demands.is_empty() {
            return Err(invalid("it needs at least one of `demands`."));
        }
        unique("demand", self.demands.iter().map(|d| &d.0.id))?;
        let size = [
            ("length", Some(self.length)),
            ("thickness", Some(self.thickness)),
            ("height", Some(self.height)),
            ("shear_span", self.shear_span),
        ];
        check(&size, positive, "must be strictly positive")?;
        let material = options.material(&self.masonry)?.in_plane()?;
        let ends = match (self.fixed, self.shear_span) {
            (true, None) => Ends::Fixed,
            (false, Some(span)) => Ends::Span(span),
            _ => {
                return Err(invalid(
                    "it needs one of `fixed` and `shear_span`: `shear_span` is its height if it is a cantilever.",
                ))
            }
        };
        let pier = pier::Pier {
            length: self.length,
            thickness: self.thickness,
            height: self.height,
            ends,
        };
        let shape = match material.shape_factor {
            Some(given) => given,
            None => shape_factor(self.height / self.length)?,
        };
        let masonry = Masonry {
            joint: material.joint,
            tension: material.tension,
            shape_factor: shape,
            crushing: material.crushing,
        };
        let added = match &self.reinforcement {
            Some(Object(given)) => {
                let place = within("reinforcement".into());
                if given.pier.is_some() {
                    return Err(place(invalid("`pier` is only for walls with openings.")));
                }
                let added = given.build(sections).map_err(&place)?;
                check_length(&added, self.length).map_err(&place)?;
                Some(added)
            }
            None => None,
        };
        let demand = |Object(demand): &Object<PierDemand>| {
            let place = within(format!("demand {}", demand.id));
            let forces = [
                ("compression", Some(demand.compression)),
                ("weight", Some(demand.weight)),
                ("shear", demand.shear),
            ];
            check(&forces, not_negative, "cannot be negative").map_err(&place)?;
            let axial = Axial {
                top: demand.compression,
                weight: demand.weight,
            };
            let found = pier.strengths(&axial, &masonry, material.factors, added.as_ref());
            found.map_err(place)
        };
        self.demands.iter().map(demand).collect()
    }
}

impl PerforatedWall {
    pub fn rows(&self) -> usize {
        let piers = self.openings.len().saturating_add(1);
        self.demands.len().saturating_mul(piers)
    }

    pub fn solve(&self, options: &Options) -> EResult<Solved> {
        unique("demand", self.demands.iter().map(|d| &d.0.id))?;
        let elastic = options.material(&self.masonry)?.elastic()?;
        let wall = stiffness::Perforated {
            length: self.length,
            height: self.height,
            thickness: self.thickness,
            openings: self.openings.iter().map(|hole| hole.0.build()).collect(),
        };
        let joined = wall.joined(&elastic)?;
        let solid = stiffness::Wall::rectangle(self.height, self.length, self.thickness)?;
        let demands = self
            .demands
            .iter()
            .map(|Object(demand)| joined.under(demand.shear, demand.moment));
        Ok(Solved {
            solid: solid.stiffness(&elastic, false)?,
            demands: demands.collect(),
            joined,
        })
    }
}

impl Infill {
    /// Modulus times the area of the diagonal, N.
    pub fn axial(&self, options: &Options) -> EResult<f64> {
        Ok(self.solve(options)?.axial)
    }

    pub fn solve(&self, options: &Options) -> EResult<Strut> {
        unique("demand", self.demands.iter().map(|d| &d.0.id))?;
        for Object(demand) in &self.demands {
            let force = [("force", Some(demand.force))];
            check(&force, not_negative, "cannot be negative")
                .map_err(within(format!("demand {}", demand.id)))?;
        }
        let masonry = options.material(&self.masonry)?;
        let panel = infill::Infill {
            height: self.height,
            length: self.length,
            thickness: self.thickness,
            modulus: match self.modulus {
                Some(modulus) => modulus,
                None => masonry.need("modulus", masonry.modulus)?,
            },
        };
        let contact = panel.contact_lengths(self.column_stiffness, self.beam_stiffness)?;
        let width = match (self.width_method.as_deref(), self.width) {
            (None, Some(width)) => width,
            (Some("mainstone"), None) => {
                let height = self.column_height.ok_or_else(|| {
                    missing("mainstone needs `column_height`, between beam axes.")
                })?;
                panel.mainstone_width(self.column_stiffness, height)?
            }
            (Some("contact"), None) => {
                panel.contact_width(self.column_stiffness, self.beam_stiffness)?
            }
            (Some(other), None) => {
                return Err(invalid(format!(
                    "`width_method` is mainstone or contact, not {other}."
                )))
            }
            _ => return Err(invalid("it needs one of `width_method` and `width`.")),
        };
        let strengths = infill::InfillMasonry {
            compression: self.compression,
            corner: self.corner,
            cohesion: masonry.need("cohesion", masonry.cohesion)?,
            friction: masonry.need("friction", masonry.friction)?,
            weight: self.weight,
            tension: masonry.need("tension", masonry.tension)?,
            shape_factor: if masonry.shape_by_ratio {
                shape_factor(self.height / self.length)?
            } else {
                masonry.shape()
            },
        };
        let plain = panel.strengths(width, contact, &strengths)?;
        let modes = plain.scaled([
            masonry.factor("compression", |f| f.compression)?,
            masonry.factor("corner", |f| f.corner)?,
            masonry.factor("sliding", |f| f.sliding)?,
            masonry.factor("diagonal", |f| f.diagonal)?,
        ])?;
        let (_, strength) = plain.governing();
        let push = |Object(frame): &Object<Frame>| {
            let over = [("overstrength", Some(frame.overstrength))];
            check(&over, positive, "must be strictly positive")?;
            let force = strength * frame.overstrength;
            let seats = panel.seats(width)?;
            let [across, up] = panel.components(force);
            let member = |length, force, seat| FixedMember { length }.forces(force, [0.0, seat]);
            Ok(Push {
                force,
                seats,
                column: member(frame.column_length, across, seats.column)?,
                beam: member(frame.beam_length, up, seats.beam)?,
            })
        };
        let frame = self.frame.as_ref().map(push).transpose();
        Ok(Strut {
            diagonal: panel.diagonal(),
            width,
            contact,
            stiffness: panel.lateral_stiffness(width)?,
            axial: panel.modulus * panel.thickness * width,
            modes,
            plain: strength,
            panel,
            frame: frame.map_err(within("frame".into()))?,
        })
    }
}
