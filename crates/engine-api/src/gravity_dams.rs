//! `gravityDams`: sections of gravity dams under their loadings, compared with the limits of each
//! combination.
//!
//! Here are the input and its checks, turned into what `engine-hydro` takes. [`crate::run`]
//! compares. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::foundations::{not_negative, positive};
use crate::input::{string_enum, Execution, Object};
use crate::tanks::{invalid, listed, missing};
use engine_core::EResult;
use engine_hydro::dam::{self, Cause, CrackWater, Cut, Hydrodynamic};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub dams: Vec<Object<Dam>>,
}

/// Per metre, with x downstream and y up.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Dam {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    profile: Vec<[f64; 2]>,
    #[serde(default)]
    galleries: Vec<Vec<[f64; 2]>>,
    /// Of the concrete, N/m³.
    unit_weight: f64,
    water_unit_weight: f64,
    pub sections: Vec<Object<Section>>,
    pub loadings: Vec<Object<Loading>>,
    pub combinations: Vec<Object<Combination>>,
}

/// Where the dam is cut, and what resists there.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Section {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Of a level cut, m; or else `point` and `slope`.
    #[serde(default, deserialize_with = "optional")]
    level: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    point: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    slope: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    drain: Option<Object<Drain>>,
    /// Coefficient.
    pub friction: f64,
    #[serde(default)]
    pub cohesion: f64,
    /// Of the rock downstream along the section, N/m.
    #[serde(default, deserialize_with = "optional")]
    pub passive: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Drain {
    x: f64,
    outlet: f64,
    effectiveness: f64,
}

string_enum!(Water {
    None => "none", Full => "full", FullToDrains => "full_to_drains", Unchanged => "unchanged",
});

/// What acts besides the weight.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Loading {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default, deserialize_with = "optional")]
    headwater: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    tailwater: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    silt: Option<Object<Silt>>,
    #[serde(default, deserialize_with = "optional")]
    ice: Option<Object<Ice>>,
    /// Whether there is uplift, and what the water does in a crack.
    uplift: Water,
    #[serde(default, deserialize_with = "optional")]
    earthquake: Option<Object<Earthquake>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Silt {
    level: f64,
    horizontal: f64,
    vertical: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ice {
    force: f64,
    level: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Earthquake {
    concrete: f64,
    #[serde(default, deserialize_with = "optional")]
    reservoir: Option<Object<Reservoir>>,
}

string_enum!(Method {
    Westergaard => "westergaard", Parabola => "westergaard_parabola", Zangar => "zangar",
    InclinedFace => "inclined_face",
});

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reservoir {
    coefficient: f64,
    /// Level, m.
    bottom: f64,
    method: Method,
    /// Of the motion, s, and of sound in water, m/s: for `westergaard`.
    #[serde(default, deserialize_with = "optional")]
    period: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    sound_speed: Option<f64>,
    /// Largest coefficient, for `zangar`.
    #[serde(default, deserialize_with = "optional")]
    peak: Option<f64>,
    /// Of the face from the vertical, rad, for `inclined_face`.
    #[serde(default, deserialize_with = "optional")]
    angle: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Combination {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub loading: String,
    pub factors: Object<Factors>,
    pub limits: Object<Limits>,
}

/// An action of the loading without its factor is an error, so that none is forgotten.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Factors {
    #[serde(deserialize_with = "optional")]
    weight: Option<f64>,
    #[serde(deserialize_with = "optional")]
    headwater: Option<f64>,
    #[serde(deserialize_with = "optional")]
    tailwater: Option<f64>,
    #[serde(deserialize_with = "optional")]
    silt: Option<f64>,
    #[serde(deserialize_with = "optional")]
    ice: Option<f64>,
    #[serde(deserialize_with = "optional")]
    uplift: Option<f64>,
    #[serde(deserialize_with = "optional")]
    inertia: Option<f64>,
    #[serde(deserialize_with = "optional")]
    hydrodynamic: Option<f64>,
}

/// What each check must reach.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Limits {
    /// Least resistance over the force along the section.
    pub sliding: f64,
    /// Least resisting moment over the one that tips the dam downstream.
    pub overturning: f64,
    /// Largest stress, Pa.
    pub compression: f64,
    /// Largest tension across the section before it cracks, Pa.
    #[serde(default)]
    pub tension: f64,
    /// Least part of the section in compression.
    #[serde(default = "whole")]
    pub compressed: f64,
}

fn whole() -> f64 {
    1.0
}

/// Name of an action in the input and in the results.
pub(crate) fn name(cause: Cause) -> &'static str {
    match cause {
        Cause::Weight => "weight",
        Cause::Headwater => "headwater",
        Cause::Tailwater => "tailwater",
        Cause::Silt => "silt",
        Cause::Ice => "ice",
        Cause::Uplift => "uplift",
        Cause::Inertia => "inertia",
        Cause::Hydrodynamic => "hydrodynamic",
    }
}

impl Factors {
    fn find(&self, cause: Cause) -> Option<f64> {
        match cause {
            Cause::Weight => self.weight,
            Cause::Headwater => self.headwater,
            Cause::Tailwater => self.tailwater,
            Cause::Silt => self.silt,
            Cause::Ice => self.ice,
            Cause::Uplift => self.uplift,
            Cause::Inertia => self.inertia,
            Cause::Hydrodynamic => self.hydrodynamic,
        }
    }

    /// Validation asked for those of every action.
    pub fn of(&self, cause: Cause) -> f64 {
        self.find(cause).unwrap_or(0.0)
    }
}

impl Limits {
    fn check(&self) -> EResult<()> {
        for (name, value) in [
            ("sliding", self.sliding),
            ("overturning", self.overturning),
            ("compression", self.compression),
        ] {
            if !positive(value) {
                return Err(invalid(format!("`{name}` must be strictly positive.")));
            }
        }
        if !not_negative(self.tension) {
            return Err(invalid("`tension` cannot be negative."));
        }
        if !(positive(self.compressed) && self.compressed <= 1.0) {
            return Err(invalid("`compressed` must be above 0 and up to 1."));
        }
        Ok(())
    }
}

impl Loading {
    fn causes(&self) -> Vec<Cause> {
        let shaken = self.earthquake.as_ref().map(|e| &e.0);
        let all = [
            (Cause::Weight, true),
            (Cause::Headwater, self.headwater.is_some()),
            (Cause::Tailwater, self.tailwater.is_some()),
            (Cause::Silt, self.silt.is_some()),
            (Cause::Ice, self.ice.is_some()),
            (Cause::Uplift, !matches!(self.uplift, Water::None)),
            (Cause::Inertia, shaken.is_some()),
            (
                Cause::Hydrodynamic,
                shaken.is_some_and(|e| e.reservoir.is_some()),
            ),
        ];
        let there = all.into_iter().filter(|(_, there)| *there);
        there.map(|(cause, _)| cause).collect()
    }
}

impl Reservoir {
    fn build(&self) -> EResult<dam::ReservoirWave> {
        let given = [self.period, self.sound_speed, self.peak, self.angle];
        let method = match (self.method, given) {
            (Method::Westergaard, [Some(period), Some(sound_speed), None, None]) => {
                Hydrodynamic::Westergaard {
                    period,
                    sound_speed,
                }
            }
            (Method::Parabola, [None, None, None, None]) => Hydrodynamic::WestergaardParabola,
            (Method::Zangar, [None, None, Some(peak), None]) => Hydrodynamic::Zangar { peak },
            (Method::InclinedFace, [None, None, None, Some(angle)]) => {
                Hydrodynamic::InclinedFace { angle }
            }
            _ => {
                return Err(invalid(
                    "westergaard takes `period` and `sound_speed`, zangar `peak`, inclined_face `angle`, and westergaard_parabola none of them.",
                ))
            }
        };
        Ok(dam::ReservoirWave {
            coefficient: self.coefficient,
            bottom: self.bottom,
            method,
        })
    }
}

impl Section {
    fn cut(&self) -> EResult<Cut> {
        match (self.level, self.point, self.slope) {
            (Some(level), None, None) => Ok(Cut::level(level)),
            (None, Some(point), Some(slope)) => Ok(Cut { point, slope }),
            _ => Err(invalid("it needs `level`, or `point` and `slope`.")),
        }
    }

    fn check(&self) -> EResult<()> {
        for (name, value) in [
            ("friction", self.friction),
            ("cohesion", self.cohesion),
            ("passive", self.passive.unwrap_or(0.0)),
        ] {
            if !not_negative(value) {
                return Err(invalid(format!("`{name}` cannot be negative.")));
            }
        }
        Ok(())
    }
}

impl Dam {
    pub fn build(&self) -> EResult<dam::Dam> {
        dam::Dam::new(
            self.profile.clone(),
            self.galleries.clone(),
            self.unit_weight,
        )
    }

    pub fn cut(&self, dam: &dam::Dam, section: &Section) -> EResult<dam::Section> {
        dam.section(section.cut()?)
    }

    /// A loading on a section, with its drains.
    pub fn loading(&self, loading: &Loading, section: &Section) -> EResult<dam::Loading> {
        let crack = match loading.uplift {
            Water::None => None,
            Water::Full => Some(CrackWater::Full),
            Water::FullToDrains => Some(CrackWater::FullToDrains),
            Water::Unchanged => Some(CrackWater::Unchanged),
        };
        let earthquake = loading.earthquake.as_ref().map(|Object(e)| {
            let reservoir = e.reservoir.as_ref().map(|r| r.0.build()).transpose();
            Ok::<_, engine_core::EngineError>(dam::Earthquake {
                concrete: e.concrete,
                reservoir: reservoir.map_err(within("earthquake: reservoir".into()))?,
            })
        });
        Ok(dam::Loading {
            water_unit_weight: self.water_unit_weight,
            headwater: loading.headwater,
            tailwater: loading.tailwater,
            silt: loading.silt.as_ref().map(|Object(s)| dam::Silt {
                level: s.level,
                horizontal: s.horizontal,
                vertical: s.vertical,
            }),
            ice: loading.ice.as_ref().map(|Object(i)| dam::Ice {
                force: i.force,
                level: i.level,
            }),
            uplift: crack.map(|crack| dam::Uplift {
                drain: section.drain.as_ref().map(|Object(d)| dam::Drain {
                    x: d.x,
                    outlet: d.outlet,
                    effectiveness: d.effectiveness,
                }),
                crack,
            }),
            earthquake: earthquake.transpose()?,
        })
    }

    /// Place of the loading of a combination.
    pub fn place(&self, combination: &Combination) -> EResult<usize> {
        let name = &combination.loading;
        let place = self.loadings.iter().position(|l| l.0.id == *name);
        place.ok_or_else(|| missing(format!("loading {name} is missing.")))
    }

    fn check(&self) -> EResult<()> {
        listed("sections", "section", self.sections.iter().map(|s| &s.0.id))?;
        listed("loadings", "loading", self.loadings.iter().map(|l| &l.0.id))?;
        listed(
            "combinations",
            "combination",
            self.combinations.iter().map(|c| &c.0.id),
        )?;
        for Object(combination) in &self.combinations {
            let place = within(format!("combination {}", combination.id));
            let loading = &self.loadings[self.place(combination).map_err(&place)?].0;
            let factors = &combination.factors.0;
            for cause in loading.causes() {
                let name = name(cause);
                match factors.find(cause) {
                    None => {
                        return Err(place(missing(format!(
                            "it has no factor `{name}`, and loading {} has that action; 0 leaves it out.",
                            loading.id
                        ))))
                    }
                    Some(f) if !f.is_finite() => {
                        return Err(place(invalid(format!("factor `{name}` must be finite."))))
                    }
                    Some(_) => {}
                }
            }
            combination
                .limits
                .0
                .check()
                .map_err(within("limits".into()))
                .map_err(&place)?;
        }
        let dam = self.build()?;
        for Object(section) in &self.sections {
            let place = within(format!("section {}", section.id));
            section.check().map_err(&place)?;
            let cut = self.cut(&dam, section).map_err(&place)?;
            for Object(loading) in &self.loadings {
                let there = within(format!("loading {}", loading.id));
                let built = self.loading(loading, section);
                let fits = built.and_then(|loading| cut.check(&loading));
                fits.map_err(there).map_err(&place)?;
            }
        }
        Ok(())
    }
}

impl Options {
    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let rows = |Object(d): &Object<Dam>| {
            let actions = d.loadings.len().saturating_mul(8);
            let each = d.combinations.len().saturating_add(actions);
            d.sections.len().saturating_mul(each)
        };
        self.dams.iter().map(rows).fold(0, usize::saturating_add)
    }

    fn check(&self) -> EResult<()> {
        if self.dams.is_empty() {
            return Err(invalid("it needs at least one of `dams`."));
        }
        unique("dam", self.dams.iter().map(|d| &d.0.id))?;
        for Object(dam) in &self.dams {
            dam.check().map_err(within(format!("dam {}", dam.id)))?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::GravityDams {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "gravityDams requires an empty structural model, cases, and combinations.",
        ));
    }
    options.check().map_err(within("gravityDams".into()))
}
