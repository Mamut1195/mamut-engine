//! SFC-010 plumbing: boundary properties, without constitutive algorithms.
use crate::{
    analysis_input::Analysis,
    input::{Component, Execution, Object},
};
use engine_contracts::{Element, UniaxialLaw};
use engine_core::{Dim, EResult, EngineError, NodeId};
use engine_elements_spring::{LinearSpring, NonlinearSpring, SpringAxes, SpringConnection};
use engine_laws::uniaxial::{
    CubicElastic, Elastic, ElasticPlastic, MultilinearElastic, MultilinearMode, ParabolicConcrete,
    ParabolicConcreteParams, SteelBilinearKinematic,
};
use serde::{de::DeserializeOwned, Deserialize, Deserializer};
use std::{collections::BTreeSet, sync::Arc};

pub(crate) fn optional<'de, T: DeserializeOwned, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

pub(crate) fn nonempty<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let value = String::deserialize(d)?;
    if value.is_empty() {
        return Err(serde::de::Error::custom("Empty tag is not allowed."));
    }
    Ok(value)
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum Release {
    Plane(bool),
    Spatial([bool; 3]),
}
impl Release {
    /// Whether the end turns freely in some bending.
    pub fn bends(&self) -> bool {
        matches!(
            self,
            Self::Plane(true) | Self::Spatial([_, true, _] | [_, _, true])
        )
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Winkler {
    #[serde(default, deserialize_with = "optional")]
    pub k: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub ky: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub kz: Option<f64>,
}
/// Stiffness of an end about the local axes of its member, N·m/rad; without one it is rigid.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EndSprings {
    #[serde(default, deserialize_with = "optional")]
    pub t: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub my: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub mz: Option<f64>,
}

impl EndSprings {
    pub fn all(self) -> [Option<f64>; 3] {
        [self.t, self.my, self.mz]
    }
}

/// `[T, My, Mz]` that an end releases.
pub(crate) fn released(release: &Option<Release>) -> [bool; 3] {
    match release {
        None => [false; 3],
        Some(Release::Plane(z)) => [false, false, *z],
        Some(Release::Spatial(all)) => *all,
    }
}

pub(crate) struct Beam {
    pub kind: String,
    pub orientation: Option<[f64; 3]>,
    pub release_i: Option<Release>,
    pub release_j: Option<Release>,
    pub winkler: Option<Winkler>,
    pub springs: [EndSprings; 2],
    /// Global vectors from each node to the end of the deformable part, m.
    pub offsets: [[f64; 3]; 2],
    /// Ids of the plastic hinges at both ends.
    pub hinges: [Option<String>; 2],
    /// Where the loads of its span act, `[y, z]` from the centroid in local axes, m.
    pub load_point: Option<[f64; 2]>,
}

pub(crate) struct Law {
    pub name: String,
    pub kind: String,
    pub parameters: Vec<(String, f64)>,
    pub points: Vec<[f64; 2]>,
    pub mode: String,
}

/// One law the facade can run: accepted parameters and constructor.
struct LawEntry {
    kind: &'static str,
    parameters: &'static [&'static str],
    build: fn(&Law) -> EResult<Arc<dyn UniaxialLaw>>,
}

// Single registry: adding a law here makes it runnable and publishes it in capabilities().
const LAWS: &[LawEntry] = &[
    LawEntry {
        kind: "elastic",
        parameters: &["E", "rho", "G"],
        build: |law| Ok(Arc::new(Elastic::new(law.number("E")?)?)),
    },
    LawEntry {
        kind: "steel.bilinear_kinematic",
        parameters: &["E", "fy", "b"],
        build: |law| {
            Ok(Arc::new(SteelBilinearKinematic::new(
                law.number("E")?,
                law.number("fy")?,
                law.number("b")?,
            )?))
        },
    },
    LawEntry {
        kind: "elastic_plastic",
        parameters: &["E", "positive", "negative"],
        build: |law| {
            let limit = |key: &str| {
                let mut all = law.parameters.iter();
                all.find(|(name, _)| name == key).map(|(_, value)| *value)
            };
            Ok(Arc::new(ElasticPlastic::new(
                law.number("E")?,
                limit("positive"),
                limit("negative"),
            )?))
        },
    },
    LawEntry {
        kind: "concrete.parabolic",
        parameters: &["fc", "ec0", "fcu", "ecu"],
        build: |law| {
            Ok(Arc::new(ParabolicConcrete::new(ParabolicConcreteParams {
                fc: law.number("fc")?,
                ec0: law.number("ec0")?,
                fcu: law.number("fcu")?,
                ecu: law.number("ecu")?,
            })?))
        },
    },
    LawEntry {
        kind: "multilinear_elastic",
        parameters: &[],
        build: |law| {
            let mode = match law.mode.as_str() {
                "" | "both" => MultilinearMode::Both,
                "compression_only" => MultilinearMode::CompressionOnly,
                "tension_only" => MultilinearMode::TensionOnly,
                _ => return Err(invalid("Unknown multilinear mode.")),
            };
            Ok(Arc::new(MultilinearElastic::new(
                law.points.iter().map(|p| (p[0], p[1])).collect(),
                mode,
            )?))
        },
    },
    LawEntry {
        kind: "elastic.cubic",
        parameters: &["E", "C"],
        build: |law| {
            Ok(Arc::new(CubicElastic::new(
                law.number("E")?,
                law.number("C")?,
            )?))
        },
    },
];

pub(crate) fn law_kinds() -> Vec<&'static str> {
    LAWS.iter().map(|entry| entry.kind).collect()
}

impl Law {
    pub fn number(&self, key: &str) -> EResult<f64> {
        self.parameters
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| *v)
            .ok_or_else(|| {
                EngineError::new("ENG-E-0003", format!("Law {}: missing {key}.", self.name))
            })
    }

    pub fn build(&self) -> EResult<Arc<dyn UniaxialLaw>> {
        // Historical inputs omit kind for the elastic law.
        let kind = if self.kind.is_empty() {
            "elastic"
        } else {
            self.kind.as_str()
        };
        let entry = LAWS
            .iter()
            .find(|entry| entry.kind == kind)
            .ok_or_else(|| EngineError::new("ENG-E-0013", "Unsupported law type."))?;
        let mut seen = BTreeSet::new();
        for (key, _) in &self.parameters {
            if !seen.insert(key) {
                return Err(EngineError::new("ENG-E-0002", "Duplicate law parameter."));
            }
            if !entry.parameters.contains(&key.as_str()) {
                return Err(invalid("Law parameter is not allowed."));
            }
        }
        if self.kind != "multilinear_elastic" && (!self.points.is_empty() || !self.mode.is_empty())
        {
            return Err(invalid("points/mode apply only to multilinear_elastic."));
        }
        (entry.build)(self)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Spring {
    pub id: u32,
    pub nodes: Vec<u32>,
    pub kind: String,
    pub dof: Component,
    #[serde(default, deserialize_with = "optional")]
    pub k: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub law: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    pub direction: Option<[f64; 3]>,
    #[serde(default, deserialize_with = "optional")]
    pub rotation: Option<[[f64; 3]; 3]>,
}
/// Spring kinds that `Spring::build` resolves, in publication order.
pub(crate) const SPRING_KINDS: [&str; 2] = ["spring.linear", "spring.nonlinear"];

impl Spring {
    pub fn build(&self, execution: &Execution) -> EResult<(Dim, Box<dyn Element>)> {
        let connection = match self.nodes.len() {
            1 => SpringConnection::Ground,
            2 if self.nodes[0] != self.nodes[1] => SpringConnection::BetweenNodes,
            _ => return Err(invalid("Spring: one or two distinct nodes are required.")),
        };
        let mut dim = None;
        for &id in &self.nodes {
            let node = execution
                .model
                .nodes
                .iter()
                .find(|n| n.id == NodeId(id))
                .ok_or_else(|| EngineError::new("ENG-E-0003", "Spring: missing node."))?;
            if dim.is_some_and(|d| d != node.dim) {
                return Err(invalid("Spring: dimensions differ."));
            }
            dim = Some(node.dim);
        }
        let dim = dim.ok_or_else(|| invalid("Spring has no dimension."))?;
        let axes = match (self.direction, self.rotation) {
            (None, None) => SpringAxes::Global,
            (Some(d), None) => SpringAxes::Direction(d),
            (None, Some(r)) => SpringAxes::Rotation(r),
            _ => {
                return Err(invalid(
                    "Spring: direction and rotation are mutually exclusive.",
                ))
            }
        };
        let dof = self.dof.dof();
        let element: Box<dyn Element> = match self.kind.as_str() {
            "spring.linear" if self.law.is_none() => Box::new(LinearSpring::new(
                dim,
                connection,
                self.k
                    .ok_or_else(|| EngineError::new("ENG-E-0003", "Linear spring: missing k."))?,
                &[dof],
                axes,
            )?),
            "spring.nonlinear" if self.k.is_none() => {
                let law = execution
                    .laws
                    .iter()
                    .find(|l| Some(&l.name) == self.law.as_ref())
                    .ok_or_else(|| EngineError::new("ENG-E-0003", "Spring: missing law."))?;
                Box::new(NonlinearSpring::new(
                    dim,
                    connection,
                    law.build()?,
                    &[dof],
                    axes,
                )?)
            }
            "spring.linear" | "spring.nonlinear" => return Err(invalid(
                "Linear spring requires k without law; nonlinear spring requires law without k.",
            )),
            _ => return Err(EngineError::new("ENG-E-0013", "Unsupported spring type.")),
        };
        for &id in &self.nodes {
            let node = execution
                .model
                .nodes
                .iter()
                .find(|n| n.id == NodeId(id))
                .ok_or_else(|| EngineError::new("ENG-E-0003", "Spring: missing node."))?;
            if element
                .dofs_per_node()
                .iter()
                .any(|d| !node.dofs.contains(d))
            {
                return Err(EngineError::new(
                    "ENG-E-0011",
                    "Spring: missing active global DOF.",
                ));
            }
        }
        Ok((dim, element))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Newton {
    pub case: String,
    pub load_factors: Vec<f64>,
    pub tolerance: f64,
    pub max_iterations: u32,
    pub force_scale: f64,
    #[serde(default, deserialize_with = "optional")]
    pub displacement_tolerance: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub energy_tolerance: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub displacement_scale: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub energy_scale: Option<f64>,
    #[serde(default)]
    pub second_order: bool,
}
impl Newton {
    pub fn options(&self) -> EResult<engine_analysis::newton::NewtonOptions> {
        if self.load_factors.is_empty()
            || self.load_factors.len() > 16384
            || self.max_iterations == 0
            || self.max_iterations > 16384
        {
            return Err(invalid("Newton: steps or maximum is outside [1,16384]."));
        }
        if self.load_factors.iter().any(|v| !v.is_finite()) {
            return Err(EngineError::new("ENG-E-0008", "Newton: non-finite factor."));
        }
        for v in [
            Some(self.tolerance),
            Some(self.force_scale),
            self.displacement_tolerance,
            self.energy_tolerance,
            self.displacement_scale,
            self.energy_scale,
        ]
        .into_iter()
        .flatten()
        {
            if !v.is_finite() || v <= 0.0 {
                return Err(invalid(
                    "Newton: positive finite tolerances/scales are required.",
                ));
            }
        }
        if (self.displacement_tolerance.is_some() && self.displacement_scale.is_none())
            || (self.energy_tolerance.is_some() && self.energy_scale.is_none())
        {
            return Err(invalid(
                "Newton: each additional criterion requires its explicit scale.",
            ));
        }
        Ok(engine_analysis::newton::NewtonOptions {
            max_iterations: self.max_iterations,
            force_tolerance: Some(self.tolerance),
            force_scale: self.force_scale,
            displacement_tolerance: self.displacement_tolerance,
            energy_tolerance: self.energy_tolerance,
            displacement_scale: self.displacement_scale.unwrap_or(1.0),
            energy_scale: self.energy_scale.unwrap_or(1.0),
            ..Default::default()
        })
    }
}

pub(crate) fn invalid(message: &str) -> EngineError {
    EngineError::new("API-E-SFC-OPTIONS", message)
}

fn elements(e: &Execution) -> usize {
    e.model.members.len() + e.springs.len() + e.isolators.len() + e.shells.len()
}

/// Rows of the results document, for the limit on its memory.
fn result_rows(e: &Execution) -> usize {
    let compared = crate::concrete_members::rows(e)[1];
    let envelopes = crate::load_envelopes::rows(e, case_rows(e));
    method_rows(e)
        .saturating_add(envelopes)
        .saturating_add(compared)
}

/// Rows of one case or combination.
fn case_rows(e: &Execution) -> usize {
    e.model.nodes.len()
        + elements(e)
        + e.stories.rows()
        + crate::strips::rows(e)
        + crate::shell_beds::rows(e)
        + crate::member_beds::rows(e)
        + crate::concrete_members::rows(e)[0]
}

fn method_rows(e: &Execution) -> usize {
    use crate::analysis_input::Analysis;
    let nodes = e.model.nodes.len();
    let case = case_rows(e);
    let modes = |count: usize| {
        // A count outside its own range is rejected by the method, with its message.
        if count > crate::MAX_JSON_ARRAY_ITEMS {
            return 0;
        }
        nodes.saturating_mul(count)
    };
    match e.analyses.first() {
        Some(Analysis::LinearStatic {}) => {
            case.saturating_mul(e.model.cases.len() + e.model.combinations.len())
        }
        Some(Analysis::ConcreteSections { options }) => options.0.rows(),
        Some(Analysis::RetainingWalls { options }) => options.0.rows(),
        Some(Analysis::Connections { options }) => options.0.rows(),
        Some(Analysis::CableNetwork { options }) => options.0.rows(),
        Some(Analysis::PowerLines { options }) => options.0.rows(),
        Some(Analysis::Tanks { options }) => options.0.rows(),
        Some(Analysis::CompositeBeams { options }) => options.0.rows(),
        Some(Analysis::Silos { options }) => options.0.rows(),
        Some(Analysis::GravityDams { options }) => options.0.rows(),
        Some(Analysis::Masonry { options }) => options.0.rows(),
        Some(Analysis::SteelMembers { options }) => options.0.rows(),
        Some(Analysis::Slopes { options }) => options.0.rows(),
        Some(Analysis::Liquefaction { options }) => options.0.rows(),
        Some(Analysis::SheetWalls { options }) => options.0.rows(),
        Some(Analysis::SiteResponse { options }) => options.0.rows(),
        Some(Analysis::RecordSpectrum { options }) => options.0.rows(),
        Some(Analysis::SoilTests { options }) => options.0.rows(),
        Some(Analysis::GroundImprovement { options }) => options.0.rows(),
        Some(Analysis::SoilStructure { options }) => options.0.rows(),
        Some(Analysis::Piles { options }) => options.0.rows(),
        Some(Analysis::Footings { options }) => options.0.rows(),
        Some(Analysis::Solids { options }) => options.0.rows(),
        // The lateral case has no members; the second one has everything.
        Some(Analysis::PDelta { .. }) => nodes + case,
        Some(Analysis::PDeltaCombinations { .. }) => {
            case.saturating_mul(e.model.combinations.len())
        }
        // Each step has all the results, and the last one again as the case.
        Some(Analysis::Nonlinear { options }) if !e.shells.is_empty() => {
            case.saturating_mul(options.0.load_factors.len() + 1)
        }
        Some(Analysis::Raft { options }) => {
            (case + options.0.shells.len()).saturating_mul(e.model.combinations.len())
        }
        Some(Analysis::Staged { options }) => case.saturating_mul(options.0.cases()),
        Some(Analysis::Modal { options }) => modes(options.0.mode_count),
        // Each mode has one response per direction, and the envelopes have everything.
        Some(Analysis::Spectrum { options }) => {
            let directions = options.0.directions.len();
            let count = options.0.mode_count.saturating_mul(directions);
            let combinations = 2 * options.0.combinations.len() + e.model.combinations.len();
            modes(count).max((directions + 1 + combinations).saturating_mul(case))
        }
        // With joints, a mode also has the shape inside the members.
        Some(Analysis::Buckling { options }) if e.member_parts() > 1 => modes(options.0.mode_count)
            .saturating_add(e.model.members.len().saturating_mul(options.0.mode_count)),
        Some(Analysis::Buckling { options }) => modes(options.0.mode_count),
        // Gravity, peak, and final states.
        Some(Analysis::Pushover { options }) => {
            let points = crate::run::pushover::points(&options.0);
            // And the states asked, with the performance point.
            ((4 + options.0.states.len()) * case).max(points as usize)
        }
        Some(Analysis::TimeHistory { options }) => {
            let o = &options.0;
            let steps = o.step_count();
            // With forces there can be one more peak per global axis.
            let peaks = o.motions.len() + if o.extended() { 3 } else { 0 };
            modes(o.mode_count.unwrap_or(0))
                .max((2 + peaks).saturating_mul(case))
                .max(steps.saturating_mul(o.history_nodes.len() + o.history_members.len()))
        }
        // The extremes, and both ends of the cycle of the greatest force along each axis.
        Some(Analysis::Harmonic { options }) => {
            let o = &options.0;
            let histories = o.history_nodes.len() + o.history_members.len();
            modes(o.mode_count.unwrap_or(0))
                .max(8 * case)
                .max(o.frequencies.len().saturating_mul(histories))
        }
        Some(Analysis::RandomVibration { options }) => modes(options.0.mode_count).max(3 * case),
        Some(Analysis::MovingLoads { options }) => options.0.rows(e, case),
        Some(Analysis::Footfall { options }) => {
            let o = &options.0;
            let harmonics = o.paces.len().saturating_mul(o.harmonics.len());
            modes(o.mode_count).max(o.history_nodes.len().saturating_mul(harmonics))
        }
        _ => 0,
    }
}

/// Whether an end can be elastic: the springs are condensed out of a constant stiffness.
pub(crate) fn takes_end_springs(e: &Execution, id: u32, beam: &Beam) -> bool {
    !beam.kind.starts_with("truss")
        && !crate::fibers::is(&beam.kind)
        && beam.hinges == [None, None]
        && !e.analyses.first().is_some_and(Analysis::second_order)
        && !crate::staged::stays_whole(e, id)
}

/// The springs of a member need ends that turn and that nothing else releases.
fn end_springs(e: &Execution, member: &engine_model::Member, beam: &Beam) -> EResult<()> {
    let springs = beam.springs.map(EndSprings::all);
    if springs.iter().flatten().all(Option::is_none) {
        return Ok(());
    }
    if !takes_end_springs(e, member.id.0, beam) {
        return Err(EngineError::new(
            "ENG-E-0013",
            "spring_i and spring_j need an elastic frame without hinges, tendons, or a material that ages, and an analysis without `second_order`.",
        ));
    }
    let node = e.model.nodes.iter().find(|n| n.id == member.nodes[0]);
    let flat = node.is_some_and(|n| n.dim == engine_core::Dim::D2);
    for (own, release) in springs.iter().zip([&beam.release_i, &beam.release_j]) {
        for (k, stiffness) in own.iter().enumerate() {
            let Some(stiffness) = stiffness else { continue };
            if !stiffness.is_finite() {
                return Err(EngineError::new(
                    "ENG-E-0008",
                    "The stiffness of an end must be finite.",
                ));
            }
            if *stiffness <= 0.0 {
                return Err(invalid(
                    "The stiffness of an end must be positive: use a release for none.",
                ));
            }
            if flat && k != 2 {
                return Err(invalid("In D2 the springs of an end only have mz."));
            }
            if released(release)[k] {
                return Err(invalid(
                    "An end has a spring and a release about the same axis: leave one.",
                ));
            }
        }
    }
    Ok(())
}

/// Only an elastic spatial frame knows where its loads act, or that its section warps.
fn thin_walled(e: &Execution, member: &engine_model::Member, beam: &Beam) -> EResult<()> {
    let section = e.model.sections.iter().find(|s| s.id == member.section);
    let mut names = section.into_iter().flat_map(|s| &s.properties);
    let what = if beam.load_point.is_some() {
        "`load_point`"
    } else if names.any(|p| engine_elements_frame3d::THIN_WALLS.contains(&&*p.name)) {
        "the `profile` of its section, or its `Iw`, `ys`, `zs`, `beta_y`, or `beta_z`,"
    } else {
        return Ok(());
    };
    let unsupported = |why: &str| EngineError::new("ENG-E-0013", format!("{what} {why}"));
    let node = e.model.nodes.iter().find(|n| n.id == member.nodes[0]);
    let elastic = matches!(beam.kind.as_str(), "" | "frame3d.euler_elastic");
    if !elastic || node.is_some_and(|n| n.dim == engine_core::Dim::D2) {
        return Err(unsupported(
            "needs frame3d.euler_elastic: the other elements do not count it. Take it out, and give the section only what its element uses.",
        ));
    }
    if beam.hinges != [None, None] || e.analyses.first().is_some_and(Analysis::second_order) {
        return Err(unsupported(
            "cannot go with hinges, or with the `second_order` of nonlinearStatic, pushover, and timeHistory, which do not count it. Take it out, or use stagedConstruction, whose `second_order` does.",
        ));
    }
    if let (Some(_), Some(Analysis::MovingLoads { options: Object(o) })) =
        (beam.load_point, e.analyses.first())
    {
        if o.line.contains(&member.id.0) {
            return Err(unsupported(
                "cannot go in a member of the `line` of movingLoads, whose forces act on the axis.",
            ));
        }
    }
    Ok(())
}

/// What each case moves by itself.
fn settlements(e: &Execution) -> EResult<()> {
    let cases = || e.model.cases.iter().zip(&e.settlements);
    if cases().all(|(_, moves)| moves.is_empty()) {
        return Ok(());
    }
    if !matches!(
        e.analyses.first(),
        Some(
            Analysis::LinearStatic { .. }
                | Analysis::Nonlinear { .. }
                | Analysis::PDeltaCombinations { .. }
                | Analysis::Spectrum { .. }
                | Analysis::Modal { .. }
        )
    ) {
        return Err(EngineError::new(
            "ENG-E-0013",
            "`prescribed` of a case needs linearStatic, nonlinearStatic, pDeltaCombinations, or responseSpectrum. In other methods, use that of the model.",
        ));
    }
    if e.prescribed.iter().any(|p| p.value != 0.0) {
        return Err(EngineError::new(
            "ENG-E-0010",
            "The model and a case have `prescribed`. Those of the model act in every case, and could not be combined with the others: move them to the cases.",
        ));
    }
    let supports = e.model.supports.iter();
    let supports = supports.flat_map(|s| s.restrained.iter().map(|dof| (s.node, dof.index())));
    let held: BTreeSet<_> = supports
        .chain(e.prescribed.iter().map(|p| (p.node, p.dof.index())))
        .collect();
    for (case, moves) in cases() {
        let mut seen = BTreeSet::new();
        for p in moves {
            let (code, why) = if !p.value.is_finite() {
                ("ENG-E-0008", "is not finite")
            } else if !held.contains(&(p.node, p.dof.index())) {
                (
                    "ENG-E-0010",
                    "is not restrained. The other cases would hold it too, because they share the stiffness: put it in a support",
                )
            } else if !seen.insert((p.node, p.dof.index())) {
                ("ENG-E-0002", "is repeated")
            } else {
                continue;
            };
            let message = format!(
                "Case {}: `prescribed` of node {}, DOF {}, {why}.",
                case.name, p.node.0, p.dof
            );
            let mut error = EngineError::new(code, message);
            error.entities.push(engine_core::EntityRef::Node(p.node));
            return Err(error);
        }
    }
    Ok(())
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let nonlinear = e.nonlinear();
    settlements(e)?;
    if elements(e) > crate::MAX_MEMBERS {
        return Err(invalid(&format!(
            "Maximum of {} members, springs, isolators, and shells in total.",
            crate::MAX_MEMBERS
        )));
    }
    let below = e.foundations.as_ref().and_then(|f| f.piles.as_ref());
    let below = below.map_or(0, |piles| piles.0.rows());
    let below = below.saturating_add(e.foundations.as_ref().map_or(0, |f| f.rows()));
    let design = e.concrete_design.iter().flat_map(|d| &d.footings);
    let below = design.fold(below, |sum, f| sum.saturating_add(f.0.rows()));
    if result_rows(e).saturating_add(below) > crate::MAX_RESULT_ROWS {
        return Err(invalid(&format!(
            "Limit MAX_RESULT_ROWS exceeded (maximum {}): request fewer cases, combinations, modes, or histories per run.",
            crate::MAX_RESULT_ROWS
        )));
    }
    let mut ids: BTreeSet<_> = e.model.members.iter().map(|m| m.id.0).collect();
    for s in &e.springs {
        if !ids.insert(s.id) {
            return Err(EngineError::new(
                "ENG-E-0002",
                "Duplicate member/spring ID.",
            ));
        }
        if s.kind == "spring.nonlinear" && !nonlinear {
            return Err(EngineError::new(
                "ENG-E-0013",
                "spring.nonlinear requires nonlinearStatic, pushover, or timeHistory with nonlinear.",
            ));
        }
        s.build(e).map_err(|mut error| {
            error
                .entities
                .push(engine_core::EntityRef::Member(engine_core::MemberId(s.id)));
            error
        })?;
    }
    for isolator in &e.isolators {
        let mut check = || {
            if !ids.insert(isolator.id) {
                return Err(EngineError::new(
                    "ENG-E-0002",
                    "Duplicate member/isolator ID.",
                ));
            }
            if !nonlinear {
                return Err(EngineError::new(
                    "ENG-E-0013",
                    "Isolators require nonlinearStatic, pushover, or timeHistory with nonlinear. In other analyses, use springs with their effective stiffness.",
                ));
            }
            isolator.build(e).map(|_| ())
        };
        check().map_err(|mut error| {
            let member = engine_core::MemberId(isolator.id);
            error.entities.push(engine_core::EntityRef::Member(member));
            error
        })?;
    }
    crate::shells::validate(e, &mut ids)?;
    crate::hinges::validate(e, nonlinear)?;
    crate::stories::validate(e)?;
    crate::strips::build(e)?;
    crate::run::seismic::validate(e)?;
    for (member, load) in e.loads.iter().flatten() {
        load.check_positions().map_err(|mut error| {
            error.entities.push(engine_core::EntityRef::Member(*member));
            error
        })?;
    }
    for l in &e.laws {
        // Legacy laws without kind retain exactly the previous validation.
        if !l.kind.is_empty() || !l.points.is_empty() || !l.mode.is_empty() {
            l.build()?;
        }
    }
    for (id, fibers) in &e.fibers {
        let mut members = e.model.members.iter().zip(&e.elements);
        let space = members.any(|(m, b)| m.section == *id && b.kind == crate::fibers::SPACE);
        let built = if space {
            let bar = fibers.space(&e.laws, [0.0, 1.0, 0.0], false, 1.0);
            bar.map(|_| ())
        } else {
            fibers.plane(&e.laws, false, 1.0).map(|_| ())
        };
        built.map_err(|mut error| {
            error.message = format!("Section {id}: {}", error.message);
            error
        })?;
    }
    for (member, beam) in e.model.members.iter().zip(&e.elements) {
        if crate::fibers::is(&beam.kind) {
            if !nonlinear {
                return Err(EngineError::new(
                    "ENG-E-0013",
                    format!(
                        "{} requires nonlinearStatic, pushover, or timeHistory with nonlinear.",
                        beam.kind
                    ),
                ));
            }
        } else if let Some(law) = e.laws.iter().find(|l| l.name == member.law) {
            if !law.kind.is_empty() && law.kind != "elastic" {
                return Err(EngineError::new(
                    "ENG-E-0013",
                    "Beams require an elastic law; nonlinear laws go in springs or fiber sections.",
                ));
            }
        }
        if beam.winkler.is_some()
            && !matches!(beam.kind.as_str(), "frame2d.winkler" | "frame3d.winkler")
        {
            return Err(invalid("winkler requires a Winkler beam kind."));
        }
        if (beam.release_i.is_some() || beam.release_j.is_some())
            && !matches!(
                beam.kind.as_str(),
                "" | "frame2d.euler_elastic" | "frame3d.euler_elastic"
            )
        {
            return Err(invalid("Releases are allowed only on elastic Euler beams."));
        }
        let checked = end_springs(e, member, beam).and_then(|()| thin_walled(e, member, beam));
        checked.map_err(|mut error| {
            error.message = format!("Member {}: {}", member.id.0, error.message);
            error
        })?;
        if beam.offsets != [[0.0; 3]; 2] && beam.kind.starts_with("truss") {
            return Err(EngineError::new(
                "ENG-E-0013",
                "Rigid offsets need a frame: a truss end cannot turn its arm.",
            ));
        }
    }
    if let Some(Analysis::Pushover { options: Object(o) }) = e.analyses.first() {
        crate::run::pushover::validate(e, o)?;
    }
    if let Some(Analysis::Nonlinear { options: Object(o) }) = e.analyses.first() {
        o.options()?;
        if !e.model.cases.iter().any(|c| c.name == o.case) {
            return Err(EngineError::new("ENG-E-0003", "Newton: missing case."));
        }
        if !e.model.combinations.is_empty() {
            return Err(EngineError::new(
                "ENG-E-0013",
                "Newton: combinations are not supported.",
            ));
        }
        if o.second_order && e.temperature.iter().any(|case| !case.is_empty()) {
            return Err(EngineError::new(
                "ENG-E-0013",
                "Newton: second_order does not support temperature.",
            ));
        }
        crate::run::pushover::check_second_order(e, "nonlinearStatic")?;
    }
    Ok(())
}
