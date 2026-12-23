//! Which section of `concrete_design` each member has, and which results load it.
//!
//! This is the only place where concrete design meets the analysis; see
//! [`crate::run`] for the comparison. `engine-design` knows nothing about members.
use crate::analysis_input::Analysis;
use crate::concrete_sections::Input;
use crate::extensions::optional;
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError};
use serde::Deserialize;

/// Members with the same reinforcement in the same part of their length.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Check {
    pub members: Vec<u32>,
    pub section: String,
    /// Part of the length, x/L from the first node; all of it without this.
    #[serde(default, deserialize_with = "optional")]
    pub range: Option<[f64; 2]>,
    /// Cases and combinations compared with the strength and the shear of the section.
    #[serde(default)]
    pub strength: Vec<String>,
    /// Those compared with its service state.
    #[serde(default)]
    pub service: Vec<String>,
    /// Adds the longitudinal tension of shear and torsion to the axial force.
    #[serde(default)]
    pub shear_tension: bool,
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: String) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// Results that the method will have, when the input already says it.
fn loads(e: &Execution) -> EResult<Option<Vec<&str>>> {
    let cases = e.model.cases.iter().map(|c| c.name.as_str());
    let combinations = e.model.combinations.iter().map(|c| c.id.as_str());
    Ok(match e.analyses.first() {
        Some(Analysis::LinearStatic {}) => Some(cases.chain(combinations).collect()),
        Some(Analysis::PDeltaCombinations { .. }) => Some(combinations.collect()),
        Some(Analysis::PDelta { .. }) => Some(vec!["pDelta"]),
        Some(Analysis::Spectrum { options }) => {
            let ids = options.0.combinations.iter().map(|c| c.0.id.as_str());
            Some(ids.collect())
        }
        Some(Analysis::Nonlinear { .. } | Analysis::Pushover { .. }) => None,
        Some(Analysis::TimeHistory { .. }) => None,
        _ => {
            return Err(invalid(
                "`concrete_design` needs an analysis that gives forces in the members.",
            ))
        }
    })
}

/// Finds members whose stiffer axis is the weaker one of the outline: one of the two sections
/// is turned a quarter, and the strength would be that of another beam.
fn turned(e: &Execution, check: &Check, section: &Input) -> Result<(), String> {
    let Ok([iy, iz]) = section.inertias() else {
        return Ok(()); // The section was already checked.
    };
    for member in &e.model.members {
        if !check.members.contains(&member.id.0) {
            continue;
        }
        let elastic = e.model.sections.iter().find(|s| s.id == member.section);
        let value = |name: &str| {
            let mut all = elastic?.properties.iter();
            all.find(|p| p.name == name).map(|p| p.value)
        };
        let (Some(y), Some(z)) = (value("Iy"), value("Iz")) else {
            continue;
        };
        let opposite = |a: f64, b: f64| a > 1.1 * b;
        if (opposite(iy, iz) && opposite(z, y)) || (opposite(iz, iy) && opposite(y, z)) {
            return Err(format!(
                "member {} is stiffer about one local axis and section {} about the other. \
                 Points of the outline are [y, z]: a rectangle has its height along local y, \
                 and local z points up in a horizontal member unless `orientation` changes it.",
                member.id.0, section.id
            ));
        }
    }
    Ok(())
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(options) = &e.concrete_design else {
        return Ok(());
    };
    if !e.allow_experimental {
        return Err(EngineError::new(
            "ENG-E-0013",
            "`concrete_design` is experimental: it needs options.allow_experimental = true.",
        ));
    }
    let known = loads(e)?;
    options.validate()?;
    if options.members.is_empty() {
        return Err(invalid(
            "`concrete_design` needs at least one of `members`.",
        ));
    }
    for (i, Object(check)) in options.members.iter().enumerate() {
        let place = |text: String| format!("concrete_design.members[{i}]: {text}");
        let Some(Object(section)) = options.sections.iter().find(|s| s.0.id == check.section)
        else {
            let text = format!("section {} is missing.", check.section);
            return Err(missing(place(text)));
        };
        if check.members.is_empty() {
            return Err(invalid(place("it needs at least one member.".into())));
        }
        for id in &check.members {
            if !e.model.members.iter().any(|m| m.id.0 == *id) {
                return Err(missing(place(format!("member {id} is missing."))));
            }
        }
        turned(e, check, section).map_err(|text| invalid(place(text)))?;
        if let Some([from, to]) = check.range {
            if !(0.0 <= from && from <= to && to <= 1.0) {
                let text = "`range` goes from the least to the largest x/L, from 0 to 1.";
                return Err(invalid(place(text.into())));
            }
        }
        if check.strength.is_empty() && check.service.is_empty() {
            return Err(invalid(place("it needs `strength` or `service`.".into())));
        }
        let resists = section.strength.is_some() || section.shear.is_some();
        for (asked, there, key) in [
            (&check.strength, resists, "strength"),
            (&check.service, section.service.is_some(), "service"),
        ] {
            if !asked.is_empty() && !there {
                let text = format!("section {} has nothing for `{key}`.", section.id);
                return Err(invalid(place(text)));
            }
            for name in asked {
                let times = known
                    .as_ref()
                    .map_or(1, |k| k.iter().filter(|n| *n == name).count());
                if times != 1 {
                    let why = if times == 0 { "no" } else { "more than one" };
                    let text = format!("{why} case or combination is called {name}.");
                    return Err(missing(place(text)));
                }
            }
        }
        if check.shear_tension && (section.shear.is_none() || section.strength.is_none()) {
            let text = "`shear_tension` needs a section with `strength` and `shear`.";
            return Err(invalid(place(text.into())));
        }
    }
    Ok(())
}
