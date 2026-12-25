//! `steel_design`: which profile, steel, and rules the members of a structure have, and which
//! results load them.
//!
//! [`crate::steel`] has what it shares with `steelMembers`, and [`crate::run`] compares each
//! member with the forces of the finished analysis.
use crate::concrete_members::{bends_once, loads, named, turned};
use crate::concrete_sections::within;
use crate::extensions::optional;
use crate::input::{Execution, Object};
use crate::steel::{
    invalid, missing, Asked, BucklingInput, Library, ProfileInput, RulesInput, SteelInput,
};
use engine_core::{EResult, EngineError};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    profiles: Vec<Object<ProfileInput>>,
    steels: Vec<Object<SteelInput>>,
    rules: Vec<Object<RulesInput>>,
    pub members: Vec<Object<Check>>,
}

/// Members with the same profile, the lightest that resists in all of them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Check {
    pub members: Vec<u32>,
    profiles: Vec<String>,
    steel: String,
    rules: String,
    /// Cases and combinations compared with their strength.
    pub strength: Vec<String>,
    buckling: Object<BucklingInput>,
    #[serde(default, deserialize_with = "optional")]
    net_area_share: Option<f64>,
}

impl Check {
    pub fn asked(&self) -> Asked<'_> {
        Asked {
            profiles: &self.profiles,
            steel: &self.steel,
            rules: &self.rules,
            buckling: &self.buckling.0,
            net_area_share: self.net_area_share,
        }
    }

    fn check(&self, e: &Execution, library: &Library, known: Option<&[&str]>) -> EResult<()> {
        if self.members.is_empty() {
            return Err(invalid("`members` needs at least one."));
        }
        if self.strength.is_empty() {
            return Err(invalid("`strength` needs a case or combination."));
        }
        for (i, id) in self.members.iter().enumerate() {
            if !e.model.members.iter().any(|m| m.id.0 == *id) {
                return Err(missing(format!("member {id} is missing.")));
            }
            if self.members[..i].contains(id) {
                return Err(invalid(format!("member {id} appears twice.")));
            }
        }
        named(known, &self.strength).map_err(missing)?;
        let asked = self.asked();
        library.check(&asked, true)?;
        for shape in library.options(&asked)? {
            let gross = &shape.properties.gross;
            let what = format!("profile {}", shape.id);
            let hint = "The height of a profile goes along local y";
            turned(e, &self.members, [gross.iy, gross.iz], &what, hint).map_err(invalid)?;
        }
        if library.grows(&asked)? && !bends_once(e, &self.strength) {
            return Err(invalid(
                "`amplification` of its rules needs linearStatic, responseSpectrum, timeHistory, or stagedConstruction without `second_order`: the others already bend the member, and it would count twice. Give it rules without `amplification`.",
            ));
        }
        Ok(())
    }
}

impl Options {
    pub fn library(&self) -> EResult<Library> {
        Library::new(&self.profiles, &self.steels, &self.rules)
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(options) = &e.steel_design else {
        return Ok(());
    };
    if !e.allow_experimental {
        return Err(EngineError::new(
            "ENG-E-0013",
            "`steel_design` is experimental: it needs options.allow_experimental = true.",
        ));
    }
    let known = loads(e)?;
    if options.members.is_empty() {
        return Err(invalid("`steel_design` needs `members`."));
    }
    let library = options.library().map_err(within("steel_design".into()))?;
    for (i, Object(check)) in options.members.iter().enumerate() {
        check
            .check(e, &library, known.as_deref())
            .map_err(within(format!("steel_design.members[{i}]")))?;
    }
    Ok(())
}
