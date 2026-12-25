//! Straps of `concrete_design`: the section of the beam that joins two footings of
//! `foundations`, and their columns.
use crate::concrete_footings::half;
use crate::concrete_members::Asked;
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
    /// Its local x goes along the strap, and z up.
    pub section: String,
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
}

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
        self.asked(options.section(&self.section)?).validate(known)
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
