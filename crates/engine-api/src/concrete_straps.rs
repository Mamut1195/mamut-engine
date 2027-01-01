//! Straps of `concrete_design`: the section of the beam that joins two footings of
//! `foundations`, and their columns.
use crate::concrete_footings::{check_stations, half};
use crate::concrete_members::{named, Asked};
use crate::concrete_punching::shape;
use crate::concrete_sections::{unique, within, Input, Options};
use crate::extensions::optional;
use crate::foundations::Strap as Beam;
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Strap {
    /// The one of `foundations`.
    pub strap: String,
    /// Those of its two footings, in their order.
    columns: [Object<Column>; 2],
    /// Its local x goes along the strap, and z up. Without it there are only diagrams.
    #[serde(default, deserialize_with = "optional")]
    pub section: Option<String>,
    #[serde(default)]
    pub strength: Vec<String>,
    #[serde(default)]
    pub service: Vec<String>,
    /// From the faces of the columns to where the shear is compared, m.
    #[serde(default)]
    pub shear_distance: f64,
    /// Adds the tension of the struts of shear to the bars, there where it is compared.
    #[serde(default)]
    shear_tension: bool,
    /// Asks for each case apart, not only for the worst.
    #[serde(default)]
    pub results_by_case: bool,
    /// Even sections of the diagrams of moment and shear, both ends included.
    #[serde(default, deserialize_with = "optional")]
    pub stations: Option<usize>,
}

/// Most sections of a diagram besides the even ones: faces, where the shear is compared, edges
/// of the footings, both sides of the jumps, the governing ones, and the zeros.
const MORE_STATIONS: usize = 30;

/// Sides along those of its footing, or `diameter`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Column {
    #[serde(default, deserialize_with = "optional")]
    size: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    diameter: Option<f64>,
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

impl Strap {
    /// Cases of strength and of service, once each.
    pub fn cases(&self) -> Vec<&String> {
        let mut all: Vec<&String> = Vec::new();
        for name in self.strength.iter().chain(&self.service) {
            if !all.contains(&name) {
                all.push(name);
            }
        }
        all
    }

    /// Rows of its cases and diagrams.
    pub fn rows(&self) -> usize {
        let along = self.stations.map_or(0, |n| n.saturating_add(MORE_STATIONS));
        let each = along.saturating_add(usize::from(self.results_by_case));
        each.saturating_mul(self.strength.len() + self.service.len())
    }

    pub fn beam<'e>(&self, e: &'e Execution) -> EResult<&'e Beam> {
        let all = e.foundations.as_ref();
        let all = all.ok_or_else(|| invalid("`straps` needs those of `foundations`."))?;
        all.strap(&self.strap)
    }

    /// Half the sides of each column.
    pub fn halves(&self) -> EResult<[[f64; 2]; 2]> {
        let [first, second] = &self.columns;
        let half = |c: &Column| Ok(half(&shape(c.size, c.diameter)?));
        Ok([half(&first.0)?, half(&second.0)?])
    }

    pub fn asked<'a>(&'a self, section: &'a Input) -> Asked<'a> {
        Asked {
            section,
            strength: &self.strength,
            service: &self.service,
            shear_tension: self.shear_tension,
            slenderness: None,
        }
    }

    fn check(&self, e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
        self.beam(e)?;
        if self.strength.is_empty() && self.service.is_empty() {
            return Err(invalid("it needs `strength` or `service`."));
        }
        if !self
            .halves()?
            .iter()
            .flatten()
            .all(|h| h.is_finite() && *h > 0.0)
        {
            return Err(invalid("the size of a column must be strictly positive."));
        }
        if !self.shear_distance.is_finite() || self.shear_distance < 0.0 {
            return Err(invalid("`shear_distance` cannot be negative."));
        }
        check_stations(self.stations)?;
        let Some(section) = &self.section else {
            if self.stations.is_none() {
                return Err(invalid("it needs `section`, `stations`, or both."));
            }
            if self.shear_tension || self.results_by_case {
                return Err(invalid(
                    "`shear_tension` and `results_by_case` need `section`.",
                ));
            }
            for names in [&self.strength, &self.service] {
                named(known, names).map_err(|text| EngineError::new("ENG-E-0003", text))?;
            }
            return Ok(());
        };
        self.asked(options.section(section)?).validate(known)
    }
}

pub(crate) fn validate(e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
    unique("strap", options.straps.iter().map(|s| &s.0.strap))?;
    for Object(strap) in &options.straps {
        let place = format!("concrete_design.straps {}", strap.strap);
        strap.check(e, options, known).map_err(within(place))?;
    }
    Ok(())
}
