//! `powerLines`: conductors strung over towers, and the states of weather where they hang.
//!
//! Here are the input, its checks, and its translation to `engine-elements-cable`.
//! [`crate::run`] solves each line. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::foundations::{not_negative, positive};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_elements_cable::line;
use serde::Deserialize;
use std::ops::RangeInclusive;

/// Points of a curve, at most.
const MAX_CURVE_POINTS: usize = 1000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    conductors: Vec<Object<Conductor>>,
    weathers: Vec<Object<Weather>>,
    pub lines: Vec<Object<Line>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Conductor {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    ea: f64,
    weight: f64,
    diameter: f64,
    expansion: f64,
    /// Tension that it resists, N.
    #[serde(default, deserialize_with = "optional")]
    pub strength: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Weather {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    temperature: f64,
    #[serde(default)]
    ice_thickness: f64,
    #[serde(default, deserialize_with = "optional")]
    ice_weight: Option<f64>,
    #[serde(default)]
    wind_pressure: f64,
    #[serde(default)]
    permanent_strain: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Line {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    conductor: String,
    pub towers: Vec<Object<Tower>>,
    stringing: Object<Stringing>,
    pub states: Vec<Object<State>>,
    /// Points of the conductor that each span tells in each state.
    #[serde(default)]
    pub curve_points: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tower {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Of the conductor, with the string plumb, m.
    pub position: [f64; 3],
    /// Without it, the conductor is anchored there.
    #[serde(default, deserialize_with = "optional")]
    string: Option<Object<InsulatorString>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InsulatorString {
    length: f64,
    weight: f64,
    #[serde(default)]
    wind_area: f64,
}

/// With a horizontal `tension`, or as tight as `limits` allow.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stringing {
    weather: String,
    #[serde(default, deserialize_with = "optional")]
    tension: Option<f64>,
    #[serde(default)]
    limits: Vec<Object<Limit>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Limit {
    weather: String,
    #[serde(default, deserialize_with = "optional")]
    tension: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    support_tension: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct State {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    weather: String,
    /// Spans that differ.
    #[serde(default)]
    spans: Vec<Object<SpanState>>,
}

/// The span that begins at a tower.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpanState {
    tower: String,
    #[serde(default, deserialize_with = "optional")]
    weather: Option<String>,
    #[serde(default)]
    broken: bool,
}

/// Spans between two anchored towers, strung.
pub(crate) struct Strung<'a> {
    /// Places of its towers in the line.
    pub towers: RangeInclusive<usize>,
    pub section: line::Section,
    /// Horizontal tension of stringing, N.
    pub tension: f64,
    /// Weather of the limit that governs.
    pub governs: Option<&'a str>,
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

fn check(fields: &[(&str, f64)], fits: fn(f64) -> bool, rule: &str) -> EResult<()> {
    match fields.iter().find(|(_, value)| !fits(*value)) {
        Some((name, _)) => Err(invalid(format!("`{name}` {rule}."))),
        None => Ok(()),
    }
}

fn check_positive(fields: &[(&str, f64)]) -> EResult<()> {
    check(fields, positive, "must be strictly positive")
}

fn check_not_negative(fields: &[(&str, f64)]) -> EResult<()> {
    check(fields, not_negative, "cannot be negative")
}

impl Conductor {
    fn check(&self) -> EResult<()> {
        check_positive(&[
            ("ea", self.ea),
            ("weight", self.weight),
            ("diameter", self.diameter),
            ("strength", self.strength.unwrap_or(1.0)),
        ])?;
        check_not_negative(&[("expansion", self.expansion)])
    }

    fn build(&self) -> line::Conductor {
        line::Conductor {
            ea: self.ea,
            weight: self.weight,
            diameter: self.diameter,
            expansion: self.expansion,
        }
    }
}

impl Weather {
    fn check(&self) -> EResult<()> {
        check_not_negative(&[
            ("ice_thickness", self.ice_thickness),
            ("ice_weight", self.ice_weight.unwrap_or(0.0)),
        ])?;
        if self.ice_thickness > 0.0 && self.ice_weight.is_none() {
            return Err(missing(
                "`ice_thickness` needs `ice_weight`, N/m³ of the ice.",
            ));
        }
        Ok(())
    }

    fn build(&self) -> line::Weather {
        line::Weather {
            temperature: self.temperature,
            ice_thickness: self.ice_thickness,
            ice_weight: self.ice_weight.unwrap_or(0.0),
            wind_pressure: self.wind_pressure,
            permanent_strain: self.permanent_strain,
        }
    }
}

impl Limit {
    fn build(&self, options: &Options) -> EResult<(line::Weather, line::TensionLimit)> {
        let limit = match (self.tension, self.support_tension) {
            (Some(tension), None) => {
                check_positive(&[("tension", tension)])?;
                line::TensionLimit::Horizontal(tension)
            }
            (None, Some(tension)) => {
                check_positive(&[("support_tension", tension)])?;
                line::TensionLimit::Support(tension)
            }
            _ => {
                return Err(invalid(
                    "each of `limits` needs `tension` or `support_tension`, and not both.",
                ))
            }
        };
        Ok((options.weather(&self.weather)?, limit))
    }
}

impl Line {
    pub fn conductor<'o>(&self, options: &'o Options) -> EResult<&'o Conductor> {
        let found = options.conductors.iter().find(|c| c.0.id == self.conductor);
        let found =
            found.ok_or_else(|| missing(format!("conductor {} is missing.", self.conductor)))?;
        Ok(&found.0)
    }

    /// Strings each part of the line between two anchored towers.
    pub fn strung(&self, options: &Options) -> EResult<Vec<Strung<'_>>> {
        let conductor = self.conductor(options)?.build();
        let Object(stringing) = &self.stringing;
        let weather = options
            .weather(&stringing.weather)
            .map_err(within("stringing".into()))?;
        let limits = stringing.limits.iter().map(|l| l.0.build(options));
        let limits = limits
            .collect::<EResult<Vec<_>>>()
            .map_err(within("stringing".into()))?;
        let mut found = Vec::new();
        let mut first = 0;
        for last in 1..self.towers.len() {
            if self.towers[last].0.string.is_some() {
                continue;
            }
            let towers = &self.towers[first..=last];
            let clamps: Vec<_> = towers.iter().map(|t| t.0.position).collect();
            let strings = towers.iter().filter_map(|t| t.0.string.as_ref());
            let strings = strings
                .map(|Object(s)| line::InsulatorString {
                    length: s.length,
                    weight: s.weight,
                    wind_area: s.wind_area,
                })
                .collect();
            let place = within(format!(
                "stringing from {} to {}",
                self.towers[first].0.id, self.towers[last].0.id
            ));
            let (section, tension, governs) = match stringing.tension {
                Some(tension) => {
                    let s = line::Section::string(conductor, &weather, tension, clamps, strings);
                    (s.map_err(place)?, tension, None)
                }
                None => {
                    let (section, tension, i) = line::Section::string_to_limits(
                        conductor, &weather, &limits, clamps, strings,
                    )
                    .map_err(place)?;
                    let governs = stringing.limits[i].0.weather.as_str();
                    (section, tension, Some(governs))
                }
            };
            found.push(Strung {
                towers: first..=last,
                section,
                tension,
                governs,
            });
            first = last;
        }
        Ok(found)
    }

    /// Weather of each span in a state; `None` where the conductor is broken.
    pub fn weathers(
        &self,
        options: &Options,
        state: &State,
    ) -> EResult<Vec<Option<line::Weather>>> {
        let spans = self.towers.len() - 1;
        let mut out = vec![Some(options.weather(&state.weather)?); spans];
        for Object(span) in &state.spans {
            let place = within(format!("span from tower {}", span.tower));
            let at = self.towers.iter().position(|t| t.0.id == span.tower);
            let at = at.ok_or_else(|| place(missing("the tower is missing.")))?;
            if at == spans {
                return Err(place(invalid(
                    "no span begins at the last tower; name the tower where it begins.",
                )));
            }
            out[at] = match (&span.weather, span.broken) {
                (None, true) => None,
                (Some(weather), false) => Some(options.weather(weather).map_err(place)?),
                _ => {
                    return Err(place(invalid(
                        "give its `weather` or `broken`, and not both.",
                    )))
                }
            };
        }
        Ok(out)
    }

    fn check(&self, options: &Options) -> EResult<()> {
        self.conductor(options)?;
        unique("tower", self.towers.iter().map(|t| &t.0.id))?;
        unique("state", self.states.iter().map(|s| &s.0.id))?;
        if self.towers.len() < 2 {
            return Err(invalid("it needs at least two `towers`."));
        }
        if self.states.is_empty() {
            return Err(invalid("it needs at least one of `states`."));
        }
        if self.curve_points == 1 || self.curve_points > MAX_CURVE_POINTS {
            return Err(invalid(format!(
                "`curve_points` must be 0 or from 2 to {MAX_CURVE_POINTS}."
            )));
        }
        for Object(tower) in [&self.towers[0], &self.towers[self.towers.len() - 1]] {
            if tower.string.is_some() {
                return Err(invalid(format!(
                    "the conductor must be anchored at both ends of the line; take `string` out of tower {}.",
                    tower.id
                )));
            }
        }
        for Object(tower) in &self.towers {
            if let Some(Object(string)) = &tower.string {
                let place = within(format!("string of tower {}", tower.id));
                check_positive(&[("length", string.length)]).map_err(&place)?;
                check_not_negative(&[("weight", string.weight), ("wind_area", string.wind_area)])
                    .map_err(place)?;
            }
        }
        let Object(stringing) = &self.stringing;
        if stringing.tension.is_some() != stringing.limits.is_empty() {
            return Err(invalid(
                "`stringing` needs `tension` or `limits`, and not both.",
            ));
        }
        self.strung(options)?;
        for Object(state) in &self.states {
            let place = within(format!("state {}", state.id));
            unique("span from tower", state.spans.iter().map(|s| &s.0.tower)).map_err(&place)?;
            self.weathers(options, state).map_err(place)?;
        }
        Ok(())
    }
}

impl Options {
    fn weather(&self, id: &str) -> EResult<line::Weather> {
        let found = self.weathers.iter().find(|w| w.0.id == id);
        let found = found.ok_or_else(|| missing(format!("weather {id} is missing.")))?;
        Ok(found.0.build())
    }

    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let rows = self.lines.iter().map(|Object(line)| {
            let each = line
                .towers
                .len()
                .saturating_mul(line.curve_points.saturating_add(2));
            each.saturating_mul(line.states.len())
        });
        rows.fold(0, usize::saturating_add)
    }

    fn check(&self) -> EResult<()> {
        if self.lines.is_empty() {
            return Err(invalid("it needs at least one of `lines`."));
        }
        unique("conductor", self.conductors.iter().map(|c| &c.0.id))?;
        unique("weather", self.weathers.iter().map(|w| &w.0.id))?;
        unique("line", self.lines.iter().map(|l| &l.0.id))?;
        for Object(conductor) in &self.conductors {
            conductor
                .check()
                .map_err(within(format!("conductor {}", conductor.id)))?;
        }
        for Object(weather) in &self.weathers {
            weather
                .check()
                .map_err(within(format!("weather {}", weather.id)))?;
        }
        for Object(line) in &self.lines {
            line.check(self)
                .map_err(within(format!("line {}", line.id)))?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::PowerLines {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "powerLines requires an empty structural model, cases, and combinations; its `lines` have their own towers.",
        ));
    }
    options.check().map_err(within("powerLines".into()))
}
