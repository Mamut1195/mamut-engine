//! Which section of `concrete_design` each member or strip has, and which results load it.
//!
//! [`Asked`] is what they and the walls compare alike; see [`crate::concrete_walls`] for walls
//! and [`crate::run`] for the comparison. `engine-design` knows nothing about either.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{Input, Options};
use crate::extensions::optional;
use crate::input::{Execution, Object};
use crate::load_envelopes::{check_places, even, STATIONS};
use engine_core::{EResult, EngineError};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Members and strips with the same reinforcement in the same part of their length.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Check {
    #[serde(default)]
    pub members: Vec<u32>,
    /// Strips of the model, which the comparison reads as members.
    #[serde(default)]
    pub strips: Vec<String>,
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
    /// Moments that the member adds to those of `strength` when compression bends it more.
    #[serde(default, deserialize_with = "optional")]
    pub slenderness: Option<Object<Slenderness>>,
    /// Tendons of `stagedConstruction` that work as steel of the section.
    #[serde(default)]
    pub tendons: Vec<Object<Counted>>,
    /// Groups of bars of the section that do not go along the whole member.
    #[serde(default)]
    pub bars: Vec<Object<Cut>>,
    /// Gives every place compared with `strength` besides the worst ones.
    #[serde(default, deserialize_with = "optional")]
    pub stations: Option<Object<Stations>>,
    /// Adds what the section resists to the worst places of its shear.
    #[serde(default)]
    pub shear_resisted: bool,
}

/// Where the bars of a group are, x/L, and how long each end takes to work.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cut {
    /// Position in `bars` of the section.
    pub group: usize,
    #[serde(default = "whole")]
    pub range: [f64; 2],
    /// Length, m, over which the force of the bar grows from zero at each end; 0 where it is
    /// held, by a hook or because it goes on in the next member.
    #[serde(default)]
    pub anchorage: [f64; 2],
}

fn whole() -> [f64; 2] {
    [0.0, 1.0]
}

/// What the record of each place has besides its forces and its strength.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stations {
    /// Even places of each member, both ends included, besides those of its results.
    #[serde(default, deserialize_with = "optional")]
    pub count: Option<usize>,
    /// Least area of each group of bars that resists.
    #[serde(default)]
    pub required_steel: bool,
    /// Stress and strain of the bars under the forces, with the curves of strength.
    #[serde(default)]
    pub bar_stress: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Counted {
    pub id: String,
    /// Material of the design with its curve.
    pub steel: String,
    /// Stress without bond when the section reaches its strength; without it, the one it has.
    #[serde(default, deserialize_with = "optional")]
    pub strength_stress: Option<f64>,
}

/// Values about local y and z, as `My` and `Mz`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Slenderness {
    /// Bending stiffness of the cracked member, N·m².
    pub stiffness: [f64; 2],
    /// Effective length over length; 1 without it.
    #[serde(default, deserialize_with = "optional")]
    pub length_factors: Option<[f64; 2]>,
    /// Initial bow that each bending finds, m. They do not act at once.
    #[serde(default)]
    pub bow: [f64; 2],
}

/// A section and the results that load it, wherever their forces come from.
#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    pub section: &'a Input,
    pub strength: &'a [String],
    pub service: &'a [String],
    pub shear_tension: bool,
    pub slenderness: Option<&'a Slenderness>,
}

impl Check {
    pub fn asked<'a>(&'a self, section: &'a Input) -> Asked<'a> {
        Asked {
            section,
            strength: &self.strength,
            service: &self.service,
            shear_tension: self.shear_tension,
            slenderness: self.slenderness.as_ref().map(|s| &s.0),
        }
    }
}

impl Check {
    /// Checks its tendons, which need the stages that stress them.
    fn tendons(&self, e: &Execution, options: &Options, section: &Input) -> EResult<()> {
        if self.tendons.is_empty() {
            return Ok(());
        }
        let Some(Analysis::Staged { options: staged }) = e.analyses.first() else {
            return Err(invalid("`tendons` needs stagedConstruction."));
        };
        crate::concrete_sections::unique("tendon", self.tendons.iter().map(|t| &t.0.id))?;
        if !section.takes_tendons() {
            return Err(invalid(format!(
                "section {} has options, `construction`, `initial`, or `stress` of its own: with `tendons`, the stages of the analysis give the state of the section.",
                section.id
            )));
        }
        for name in self.strength.iter().chain(&self.service) {
            let combination = staged.0.combinations.iter().find(|c| c.0.id == *name);
            if combination.is_none_or(|c| c.0.primary || c.0.prestress_factor < 0.0) {
                return Err(invalid(format!(
                    "with `tendons`, {name} must be a combination of stagedConstruction with `primary` = false and a `prestress_factor` that is not negative: otherwise the prestress would count twice."
                )));
            }
        }
        for Object(counted) in &self.tendons {
            let tendon = staged.0.tendons.iter().find(|t| t.0.id == counted.id);
            let Some(Object(tendon)) = tendon else {
                return Err(missing(format!("tendon {} is missing.", counted.id)));
            };
            let on = |shell: &u32| {
                let mut strips = e.strips.iter().filter(|s| self.strips.contains(&s.id));
                strips.any(|s| s.shells.contains(shell))
            };
            if !tendon.members.iter().any(|m| self.members.contains(m))
                && !tendon.shells.iter().any(on)
            {
                return Err(invalid(format!(
                    "tendon {} is not in any of its members or strips.",
                    counted.id
                )));
            }
            options.has_steel(&counted.steel)?;
            if let Some(stress) = counted.strength_stress {
                if tendon.bonded || stress <= 0.0 {
                    return Err(invalid(format!(
                        "tendon {}: `strength_stress` is positive and for tendons without bond.",
                        counted.id
                    )));
                }
            }
        }
        // With bond, the stress of the tendons depends on the elastic section.
        let counted = |id: &str| self.tendons.iter().any(|t| t.0.id == id);
        let mut own = staged.0.tendons.iter().filter(|t| counted(&t.0.id));
        if own.any(|t| t.0.bonded) {
            options.uncracked(section, &[], [0.0; 3])?;
        }
        Ok(())
    }
}

impl Check {
    /// Checks its cut bars and what it asks of every place.
    fn along(&self, options: &Options, section: &Input) -> EResult<()> {
        if !self.bars.is_empty() && (section.has_construction() || section.has_options()) {
            return Err(invalid(format!(
                "section {} has options or `construction`: with `bars`, give the bars that it has.",
                section.id
            )));
        }
        if section.has_anchorage() {
            return Err(invalid(format!(
                "section {} has `anchorage` in its bars, which is that of one place: along a member it goes in `bars` of the member.",
                section.id
            )));
        }
        for Object(cut) in &self.bars {
            let place = crate::concrete_sections::within(format!("bars of group {}", cut.group));
            if cut.group >= section.groups() {
                let text = format!(
                    "section {} has {} groups, counted from 0.",
                    section.id,
                    section.groups()
                );
                return Err(place(invalid(text)));
            }
            let [from, to] = cut.range;
            if !(0.0 <= from && from < to && to <= 1.0) {
                let text = "`range` goes from the least to the largest x/L, from 0 to 1.";
                return Err(place(invalid(text)));
            }
            if cut.anchorage.iter().any(|v| *v < 0.0) {
                return Err(place(invalid("`anchorage` cannot be negative.")));
            }
        }
        if self.shear_resisted && (section.shear.is_none() || self.strength.is_empty()) {
            return Err(invalid(
                "`shear_resisted` needs `strength`, and `shear` in the section.",
            ));
        }
        let Some(Object(stations)) = &self.stations else {
            return Ok(());
        };
        if self.strength.is_empty() {
            return Err(invalid("`stations` needs `strength`."));
        }
        check_places("count", stations.count)?;
        if stations.count.is_some() && !self.strips.is_empty() {
            return Err(invalid(
                "`count` of `stations` is for members: a strip has the cuts of its shells.",
            ));
        }
        if (stations.required_steel || stations.bar_stress) && section.strength.is_none() {
            return Err(invalid(
                "`required_steel` and `bar_stress` need `strength` in the section.",
            ));
        }
        if stations.required_steel && (section.groups() == 0 || section.has_construction()) {
            return Err(invalid(
                "`required_steel` needs a section with bars and without `construction`.",
            ));
        }
        if stations.bar_stress {
            let choice = crate::concrete_sections::Choice {
                bars: vec![0; section.groups()],
                ..Default::default()
            };
            let built = options.build(section, &choice)?;
            if let Some(strength) = built.strength {
                let state = strength.section().service_state([0.0; 3]);
                state.map_err(crate::concrete_sections::within("`bar_stress`".into()))?;
            }
        }
        Ok(())
    }
}

/// Places that the checks choose for their members, and those where an infill pushes them, x/L, in
/// no order.
pub(crate) fn places(e: &Execution) -> BTreeMap<u32, Vec<f64>> {
    let mut found: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
    for (check, count) in counts(e) {
        for id in &check.members {
            found.entry(*id).or_default().extend(even(count));
        }
    }
    for (id, at) in crate::concrete_infills::places(e) {
        found.entry(id).or_default().push(at);
    }
    found
}

fn counts(e: &Execution) -> impl Iterator<Item = (&Check, usize)> {
    let checks = e.concrete_design.iter().flat_map(|o| &o.members);
    checks.filter_map(|Object(check)| Some((check, check.stations.as_ref()?.0.count?)))
}

/// Rows that those places add to each case, and to the comparisons, for the limit on memory.
pub(crate) fn rows(e: &Execution) -> [usize; 2] {
    counts(e).fold(
        crate::concrete_infills::rows(e),
        |[case, compared], (check, count)| {
            let own = count.saturating_mul(check.members.len()) / STATIONS;
            let names = check.strength.len();
            [
                case.saturating_add(own),
                compared.saturating_add(own.saturating_mul(names)),
            ]
        },
    )
}

impl Asked<'_> {
    pub fn validate(&self, known: Option<&[&str]>) -> EResult<()> {
        let section = self.section;
        if section.has_options() && self.strength.is_empty() && self.service.is_empty() {
            return Err(invalid(
                "its section has options and nothing in `strength` or `service` to choose them.",
            ));
        }
        let resists = section.strength.is_some() || section.shear.is_some();
        for (asked, there, key) in [
            (self.strength, resists, "strength"),
            (self.service, section.service.is_some(), "service"),
        ] {
            if !asked.is_empty() && !there {
                let text = format!("section {} has nothing for `{key}`.", section.id);
                return Err(invalid(text));
            }
            named(known, asked).map_err(missing)?;
        }
        if let Some(slenderness) = self.slenderness {
            if !slenderness.check() {
                return Err(invalid("`slenderness` needs positive stiffness and length factors, and a bow that is not negative."));
            }
            if self.strength.is_empty() || section.strength.is_none() {
                return Err(invalid(
                    "`slenderness` needs `strength` in it and in its section.",
                ));
            }
        }
        if self.shear_tension && (section.shear.is_none() || section.strength.is_none()) {
            return Err(invalid(
                "`shear_tension` needs a section with `strength` and `shear`.",
            ));
        }
        Ok(())
    }
}

/// Why [`bends_once`] matters.
pub(crate) const BENDS_TWICE: &str = "`slenderness` needs linearStatic, responseSpectrum, timeHistory, harmonic, movingLoads, or stagedConstruction without `second_order`: the others already bend the member, and it would count twice. With tendons, the names of `strength` must be combinations with `primary` = false: their force inside the member does not bend it more.";

/// Whether the analysis leaves out the bending of a compressed member between its ends in the
/// results called `names`, and their axial force is the one that causes it.
pub(crate) fn bends_once(e: &Execution, names: &[String]) -> bool {
    match e.analyses.first() {
        Some(Analysis::Staged { options: Object(o) }) => {
            let outer = |name: &String| {
                let found = o.combinations.iter().find(|c| c.0.id == *name);
                found.is_some_and(|c| !c.0.primary)
            };
            !o.second_order && (o.tendons.is_empty() || names.iter().all(outer))
        }
        Some(
            Analysis::LinearStatic {}
            | Analysis::TimeHistory { .. }
            | Analysis::Harmonic { .. }
            | Analysis::MovingLoads { .. }
            | Analysis::Raft { .. }
            | Analysis::Spectrum { .. },
        ) => !e.analyses.iter().any(Analysis::second_order),
        _ => false,
    }
}

impl Slenderness {
    fn check(&self) -> bool {
        let positive = |v: &f64| *v > 0.0;
        self.stiffness.iter().all(positive)
            && self.length_factors.iter().flatten().all(positive)
            && self.bow.iter().all(|v| *v >= 0.0)
    }
}

/// Checks names against the results that the method will have, if they are known.
pub(crate) fn named(known: Option<&[&str]>, names: &[String]) -> Result<(), String> {
    for name in names {
        let times = known.map_or(1, |k| k.iter().filter(|n| *n == name).count());
        if times != 1 {
            return Err(if times == 0 {
                format!("no case or combination is called {name}.")
            } else {
                format!("more than one case or combination is called {name}.")
            });
        }
    }
    Ok(())
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: String) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// Results that the method will have, when the input already says it.
pub(crate) fn loads(e: &Execution) -> EResult<Option<Vec<&str>>> {
    let cases = e.model.cases.iter().map(|c| c.name.as_str());
    let combinations = e.model.combinations.iter().map(|c| c.id.as_str());
    Ok(match e.analyses.first() {
        Some(Analysis::LinearStatic {}) => Some(cases.chain(combinations).collect()),
        Some(Analysis::PDeltaCombinations { .. } | Analysis::Raft { .. }) => {
            Some(combinations.collect())
        }
        Some(Analysis::Staged { options }) => Some(options.0.names().collect()),
        Some(Analysis::PDelta { .. }) => Some(vec!["pDelta"]),
        Some(Analysis::Spectrum { options }) => {
            let ids = options.0.combinations.iter().map(|c| c.0.id.as_str());
            Some(ids.chain(combinations).collect())
        }
        Some(Analysis::Nonlinear { .. } | Analysis::Pushover { .. }) => None,
        Some(Analysis::TimeHistory { .. } | Analysis::Harmonic { .. }) => None,
        Some(Analysis::MovingLoads { .. }) => None,
        _ => {
            return Err(invalid(
                "`concrete_design`, `steel_design`, `foundations`, `connection_design`, `masonry_design`, and `load_envelopes` need an analysis that gives forces that act together.",
            ))
        }
    })
}

/// Finds members whose stiffer axis is the weaker one of what is compared with them, with these
/// second moments of area: one of the two sections is turned a quarter, and the strength would
/// be that of another beam. `hint` says how the axes go.
pub(crate) fn turned(
    e: &Execution,
    members: &[u32],
    [iy, iz]: [f64; 2],
    what: &str,
    hint: &str,
) -> Result<(), String> {
    for member in &e.model.members {
        if !members.contains(&member.id.0) {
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
                "member {} is stiffer about one local axis and {what} about the other. {hint}, \
                 and local z points up in a horizontal member unless `orientation` changes it.",
                member.id.0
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
    let bare = options.members.is_empty() && options.walls.is_empty();
    let flat = options.slabs.is_empty() && options.footings.is_empty();
    let flat = flat && options.straps.is_empty();
    if bare && options.trusses.is_empty() && flat {
        return Err(invalid(
            "`concrete_design` needs at least one of `members`, `walls`, `trusses`, `slabs`, `footings`, or `straps`.",
        ));
    }
    for (i, Object(check)) in options.members.iter().enumerate() {
        let place = crate::concrete_sections::within(format!("concrete_design.members[{i}]"));
        let section = options.section(&check.section).map_err(&place)?;
        if check.members.is_empty() && check.strips.is_empty() {
            return Err(place(invalid("it needs at least one member or strip.")));
        }
        for id in &check.strips {
            let strip = e.strips.iter().find(|s| s.id == *id);
            let strip = strip.ok_or_else(|| place(missing(format!("strip {id} is missing."))))?;
            if check.slenderness.is_some() && !strip.whole() {
                let text = "`slenderness` needs a strip with positions 0 and 1.";
                return Err(place(invalid(text)));
            }
        }
        for id in &check.members {
            if !e.model.members.iter().any(|m| m.id.0 == *id) {
                return Err(place(missing(format!("member {id} is missing."))));
            }
        }
        // The section was already checked. The outline of a composite one is only a part of it.
        if let (Ok(inertias), false) = (section.inertias(), section.is_composite()) {
            let what = format!("section {}", section.id);
            let hint = "Points of the outline are [y, z]: a rectangle has its height along local y";
            turned(e, &check.members, inertias, &what, hint).map_err(|t| place(invalid(t)))?;
        }
        if let Some([from, to]) = check.range {
            if !(0.0 <= from && from <= to && to <= 1.0) {
                let text = "`range` goes from the least to the largest x/L, from 0 to 1.";
                return Err(place(invalid(text)));
            }
        }
        let beams = options.deflections.iter().flat_map(|d| &d.0.members);
        let slabs = options
            .slabs
            .iter()
            .filter_map(|s| s.0.deflections.as_ref());
        let mut deflected = beams.chain(slabs.flat_map(|d| &d.0.with_members));
        let deflects = deflected.any(|m| check.members.contains(m));
        // The hinges and the columns of a joint can be all that a section is for.
        let capacity = !(options.capacity_shears.is_empty() && options.joints.is_empty());
        if check.strength.is_empty() && check.service.is_empty() && !deflects && !capacity {
            return Err(place(invalid("it needs `strength` or `service`.")));
        }
        let asked = check.asked(section);
        asked.validate(known.as_deref()).map_err(&place)?;
        check.tendons(e, options, section).map_err(&place)?;
        check.along(options, section).map_err(&place)?;
        if check.slenderness.is_some() && !bends_once(e, &check.strength) {
            return Err(place(invalid(BENDS_TWICE)));
        }
    }
    crate::concrete_infills::validate(e, options)?;
    crate::concrete_walls::validate(e, options, known.as_deref())?;
    let spectrum = matches!(e.analyses.first(), Some(Analysis::Spectrum { .. }));
    crate::concrete_trusses::validate(e, options, known.as_deref(), spectrum)?;
    crate::concrete_slabs::validate(e, options, known.as_deref())?;
    crate::concrete_footings::validate(e, options, known.as_deref())?;
    crate::concrete_straps::validate(e, options, known.as_deref())?;
    crate::concrete_deflections::validate(e, options, known.as_deref())?;
    crate::concrete_capacity::validate(e, options, known.as_deref())
}
