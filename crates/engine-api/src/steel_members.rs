//! `steelMembers`: steel members under given forces, without a structure.
//!
//! Here are the input and its checks; [`crate::steel`] has what `steel_design` shares, and
//! [`crate::run`] compares each member.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::steel::{invalid, Asked, BucklingInput, Library, ProfileInput, RulesInput, SteelInput};
use engine_core::{EResult, EngineError};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    profiles: Vec<Object<ProfileInput>>,
    #[serde(default)]
    steels: Vec<Object<SteelInput>>,
    #[serde(default)]
    rules: Vec<Object<RulesInput>>,
    #[serde(default)]
    pub members: Vec<Object<MemberInput>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MemberInput {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    profiles: Vec<String>,
    steel: String,
    rules: String,
    pub length: f64,
    buckling: Object<BucklingInput>,
    /// Net area over the whole one, at the holes.
    #[serde(default, deserialize_with = "optional")]
    net_area_share: Option<f64>,
    #[serde(default)]
    pub loads: Vec<Object<LoadInput>>,
}

/// Forces that act at once along a member.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LoadInput {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub points: Vec<Object<PointInput>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PointInput {
    /// x/L.
    #[serde(default)]
    pub position: f64,
    /// `[N, Vy, Vz, T, My, Mz]`, as `forces_local` of the results.
    pub force: [f64; 6],
}

impl MemberInput {
    pub fn asked(&self) -> Asked<'_> {
        Asked {
            profiles: &self.profiles,
            steel: &self.steel,
            rules: &self.rules,
            buckling: &self.buckling.0,
            net_area_share: self.net_area_share,
        }
    }

    fn check(&self, library: &Library) -> EResult<()> {
        if !crate::foundations::positive(self.length) {
            return Err(invalid("`length` must be strictly positive."));
        }
        unique("load", self.loads.iter().map(|l| &l.0.id))?;
        library.check(&self.asked(), !self.loads.is_empty())?;
        let stretches = self.buckling.0.stretches(self.length)?;
        for Object(load) in &self.loads {
            let place = within(format!("load {}", load.id));
            load.check().map_err(&place)?;
            let alone = load.points.len() == 1;
            let reached = |s: &crate::steel::Stretch| {
                alone || load.points.iter().any(|p| s.has(p.0.position))
            };
            if !stretches.iter().all(reached) {
                return Err(place(invalid(
                    "a span of the member has no point: give one at each end of every span.",
                )));
            }
        }
        Ok(())
    }
}

impl LoadInput {
    fn check(&self) -> EResult<()> {
        let mut values = self.points.iter().flat_map(|p| p.0.force);
        if !values.all(f64::is_finite) {
            return Err(EngineError::new("ENG-E-0008", "a force must be finite."));
        }
        let positions: Vec<_> = self.points.iter().map(|p| p.0.position).collect();
        match positions[..] {
            [] => Err(invalid("`points` needs at least one.")),
            // Alone, it is the whole member.
            [at] if (0.0..=1.0).contains(&at) => Ok(()),
            [first, .., last]
                if first == 0.0 && last == 1.0 && positions.windows(2).all(|w| w[0] <= w[1]) =>
            {
                Ok(())
            }
            _ => Err(invalid(
                "the `position` of its points goes from 0 to 1 without going back; one point alone stands for the whole member.",
            )),
        }
    }
}

impl Options {
    pub fn library(&self) -> EResult<Library> {
        Library::new(&self.profiles, &self.steels, &self.rules)
    }

    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        self.profiles.len().saturating_add(self.members.len())
    }

    fn check(&self) -> EResult<()> {
        if self.profiles.is_empty() {
            return Err(invalid("it needs at least one of `profiles`."));
        }
        let library = self.library()?;
        unique("member", self.members.iter().map(|m| &m.0.id))?;
        for Object(member) in &self.members {
            member
                .check(&library)
                .map_err(within(format!("member {}", member.id)))?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::SteelMembers {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    if e.has_structure() {
        return Err(invalid(
            "steelMembers requires an empty structural model, cases, and combinations.",
        ));
    }
    options.check().map_err(within("steelMembers".into()))
}
