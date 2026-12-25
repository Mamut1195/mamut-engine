//! `silos`: pressures of a bulk solid on the walls of a bin and on its hopper.
//!
//! Here are the input and its checks, turned into what `engine-hydro` takes. [`crate::run`]
//! calculates. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::foundations::positive;
use crate::input::{string_enum, Execution, Object};
use crate::tanks::{check_stations, eleven, invalid, listed, missing, twenty_one};
use engine_core::math;
use engine_core::EResult;
use engine_hydro::silo::{self, BinSection, SolidPressure};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub silos: Vec<Object<Silo>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Silo {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Inner, m; or else `sides`, or `area` and `perimeter`.
    #[serde(default, deserialize_with = "optional")]
    diameter: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    sides: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    area: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    perimeter: Option<f64>,
    /// From the equivalent surface of the solid to the foot of the walls, m.
    pub height: f64,
    #[serde(default, deserialize_with = "optional")]
    pub hopper: Option<Object<Hopper>>,
    pub states: Vec<Object<State>>,
    #[serde(default = "twenty_one")]
    pub stations: usize,
}

string_enum!(Shape { Conical => "conical", Square => "square", Wedge => "wedge" });

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Hopper {
    shape: Shape,
    /// Of its walls from the vertical, rad.
    pub half_angle: f64,
    /// Diameter or side of the opening, m.
    outlet: f64,
    #[serde(default = "eleven")]
    pub stations: usize,
}

/// Properties of the solid that act together.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct State {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    unit_weight: f64,
    wall_friction: f64,
    lateral_ratio: f64,
    /// Vertical stress at the equivalent surface, Pa.
    #[serde(default)]
    surcharge: f64,
    /// Of discharge; without them, the pressures of Janssen.
    #[serde(default, deserialize_with = "optional")]
    factors: Option<Object<Factors>>,
    #[serde(default, deserialize_with = "optional")]
    hopper: Option<Object<HopperState>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Factors {
    horizontal: f64,
    friction: f64,
    vertical: f64,
}

string_enum!(Ratio { Filling => "filling", Discharge => "discharge", Given => "given" });

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HopperState {
    method: Ratio,
    wall_friction: f64,
    /// Of the solid, rad, for `discharge`.
    #[serde(default, deserialize_with = "optional")]
    internal_angle: Option<f64>,
    /// For `given`.
    #[serde(default, deserialize_with = "optional")]
    wall_ratio: Option<f64>,
}

impl Hopper {
    /// Heights of the outlet and of the bin above the point where the walls would meet, m.
    pub fn heights(&self, silo: &Silo) -> EResult<[f64; 2]> {
        let width = match (self.shape, silo.diameter, silo.sides) {
            (Shape::Conical, Some(diameter), _) => diameter,
            (Shape::Square, _, Some([a, b])) if (a - b).abs() <= 1e-9 * a => a,
            // The slot goes along the second side.
            (Shape::Wedge, _, Some([a, _])) => a,
            _ => {
                return Err(invalid(
                    "conical needs the `diameter` of the silo, square its equal `sides`, and wedge its `sides`, with the slot along the second one.",
                ))
            }
        };
        if !(positive(self.outlet) && self.outlet < width) {
            return Err(invalid(format!(
                "`outlet` must be positive and below the width of the bin, {width} m."
            )));
        }
        // The angle is checked where the pressures are.
        let slope = 2.0 * math::tan(self.half_angle);
        Ok([self.outlet, width].map(|w| w / slope))
    }

    pub fn is_wedge(&self) -> bool {
        matches!(self.shape, Shape::Wedge)
    }
}

impl State {
    pub fn bin(&self, silo: &Silo) -> EResult<silo::Silo> {
        let section = match (silo.diameter, silo.sides, silo.area, silo.perimeter) {
            (Some(diameter), None, None, None) => BinSection::circular(diameter)?,
            (None, Some([a, b]), None, None) => BinSection::rectangular(a, b)?,
            (None, None, Some(area), Some(perimeter)) => BinSection::new(area, perimeter)?,
            _ => {
                return Err(invalid(
                    "the silo needs one of `diameter`, `sides`, and `area` with `perimeter`.",
                ))
            }
        };
        Ok(silo::Silo {
            section,
            unit_weight: self.unit_weight,
            wall_friction: self.wall_friction,
            lateral_ratio: self.lateral_ratio,
            surcharge: self.surcharge,
        })
    }

    /// Pressures of the bin at a depth, with the factors.
    pub fn at(&self, bin: &silo::Silo, depth: f64) -> EResult<SolidPressure> {
        let found = bin.at(depth)?;
        match &self.factors {
            None => Ok(found),
            Some(Object(f)) => found.times(&silo::Factors {
                horizontal: f.horizontal,
                friction: f.friction,
                vertical: f.vertical,
            }),
        }
    }

    /// The hopper under the foot of the bin, and the height of its outlet, m.
    pub fn hopper(&self, silo: &Silo) -> EResult<Option<(silo::Hopper, f64)>> {
        let (Object(shape), Object(state)) = match (&silo.hopper, &self.hopper) {
            (None, None) => return Ok(None),
            (Some(shape), Some(state)) => (shape, state),
            _ => {
                return Err(missing(
                    "`hopper` goes in the silo and in every one of its states, or in none.",
                ))
            }
        };
        let [outlet, height] = shape.heights(silo)?;
        let beta = shape.half_angle;
        // On a flat hopper the solid does not slide, and less friction acts.
        let friction = silo::mobilized_friction(beta, state.wall_friction, self.lateral_ratio)?;
        let ratio = match (state.method, state.internal_angle, state.wall_ratio) {
            (Ratio::Filling, None, None) => silo::walker_filling(beta, friction)?,
            (Ratio::Discharge, Some(internal), None) => {
                if friction < state.wall_friction {
                    return Err(invalid(
                        "the hopper is too flat for the solid to slide on it, so discharge does not apply; use filling.",
                    ));
                }
                silo::walker_discharge(beta, math::atan(friction), internal)?
            }
            (Ratio::Given, None, Some(ratio)) => ratio,
            _ => return Err(invalid(
                "discharge needs `internal_angle`, given needs `wall_ratio`, and filling neither.",
            )),
        };
        let found = silo::Hopper {
            shape: match shape.shape {
                Shape::Conical => silo::HopperShape::Conical,
                Shape::Square => silo::HopperShape::Square,
                Shape::Wedge => silo::HopperShape::Wedge,
            },
            height,
            half_angle: beta,
            unit_weight: self.unit_weight,
            wall_friction: friction,
            wall_ratio: ratio,
            top_stress: self.at(&self.bin(silo)?, silo.height)?.vertical,
        };
        found.at(outlet)?;
        Ok(Some((found, outlet)))
    }
}

impl Silo {
    fn check(&self) -> EResult<()> {
        check_stations(self.stations)?;
        if let Some(Object(hopper)) = &self.hopper {
            check_stations(hopper.stations).map_err(within("hopper".into()))?;
        }
        if !positive(self.height) {
            return Err(invalid("`height` must be strictly positive."));
        }
        listed("states", "state", self.states.iter().map(|s| &s.0.id))?;
        for Object(state) in &self.states {
            let place = within(format!("state {}", state.id));
            let bin = state.bin(self).map_err(&place)?;
            state.at(&bin, self.height).map_err(&place)?;
            state
                .hopper(self)
                .map_err(within("hopper".into()))
                .map_err(&place)?;
        }
        Ok(())
    }
}

impl Options {
    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let rows = |Object(s): &Object<Silo>| {
            let hopper = s.hopper.as_ref().map_or(0, |h| h.0.stations);
            s.states
                .len()
                .saturating_mul(s.stations.saturating_add(hopper))
        };
        self.silos.iter().map(rows).fold(0, usize::saturating_add)
    }

    fn check(&self) -> EResult<()> {
        if self.silos.is_empty() {
            return Err(invalid("it needs at least one of `silos`."));
        }
        unique("silo", self.silos.iter().map(|s| &s.0.id))?;
        for Object(silo) in &self.silos {
            silo.check().map_err(within(format!("silo {}", silo.id)))?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::Silos {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "silos requires an empty structural model, cases, and combinations.",
        ));
    }
    options.check().map_err(within("silos".into()))
}
