//! Beams whose deflection `concrete_design` calculates.
//!
//! A beam can be several members in a row, as when others frame into it. Its sections are
//! those of [`crate::concrete_members::Check`]; see [`crate::run`] for the calculation.
use crate::analysis_input::Analysis;
use crate::concrete_line::{changes, line, section_at};
use crate::concrete_sections::{Input, Options};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use engine_design::member::Reference;
use serde::Deserialize;

/// Members in a row that deflect as one beam.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Beam {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// In order, from its start to its end.
    pub members: Vec<u32>,
    /// Cases and combinations; each one gives a deflection.
    pub service: Vec<String>,
    #[serde(default)]
    pub reference: From,
    /// `G As` along local y and z, N: adds the shear deformation.
    #[serde(default, deserialize_with = "optional")]
    pub shear_stiffness: Option<[f64; 2]>,
}

/// Line from which the deflection is measured.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum From {
    #[default]
    Chord,
    Start,
    End,
}

impl From {
    pub fn reference(self) -> Reference {
        match self {
            Self::Chord => Reference::Chord,
            Self::Start => Reference::Start,
            Self::End => Reference::End,
        }
    }
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: String) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// Whether a section gives the curvature of a deflection.
pub(crate) fn curves(section: &Input) -> bool {
    section
        .service
        .as_ref()
        .is_some_and(|s| s.0.curvature.is_some())
}

pub(crate) fn validate(e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
    for (i, Object(beam)) in options.deflections.iter().enumerate() {
        let place = |text: String| format!("concrete_design.deflections[{i}]: {text}");
        let mut before = options.deflections[..i].iter();
        if before.any(|b| b.0.id == beam.id) {
            let text = place(format!("duplicate id {}.", beam.id));
            return Err(EngineError::new("ENG-E-0002", text));
        }
        if matches!(e.analyses.first(), Some(Analysis::Spectrum { .. })) {
            let text = "the maxima of a spectrum do not act together and give no deflection.";
            return Err(invalid(place(text.into())));
        }
        if beam.members.is_empty() || beam.service.is_empty() {
            let text = "it needs at least one member and one name in `service`.";
            return Err(invalid(place(text.into())));
        }
        let stiffness = beam.shear_stiffness.iter().flatten();
        if stiffness.clone().any(|v| !(v.is_finite() && *v > 0.0)) {
            let text = "`shear_stiffness` must be strictly positive.";
            return Err(invalid(place(text.into())));
        }
        line(e, &beam.members)
            .map_err(|error| EngineError::new(error.code, place(error.message.clone())))?;
        for &id in &beam.members {
            for pair in changes(options, id).windows(2) {
                if section_at(options, id, (pair[0] + pair[1]) / 2.0, curves).is_none() {
                    let text = format!(
                        "no section of `members` with `service.curvature` covers member {id} from x/L {} to {}.",
                        pair[0], pair[1]
                    );
                    return Err(missing(place(text)));
                }
            }
        }
        crate::concrete_members::named(known, &beam.service)
            .map_err(|text| missing(place(text)))?;
    }
    Ok(())
}
