//! Superposition with user factors and algebraic envelopes in SI.
//!
//! No code coefficients are applied. Each combination component is
//! `Σ factor * valor`, with separate f64 multiplication and addition, in
//! term order (without interpolation or additional rounding). `CaseResults::factor`
//! is metadata for already scaled loads: it is not multiplied a second time.
//! With settlements the response is affine: `r(F) = r(0) + L(F)`. Summing complete
//! cases would multiply `r(0)` by the sum of factors (for example, 2.8 in
//! `1.2D + 1.6L`). Results do not separate forces/reactions from `r(0)`;
//! subtracting it automatically would require extending the recovery contract.
//! For safety, terms with more than one case of nonzero prescribed displacements
//! are rejected with ENG-E-0010 and Case entities, even if their factors are zero
//! or their values match. Inconsistent prescribed metadata is also rejected.
//! Solve D and L with zero prescribed displacements and settlement S without loads, keeping
//! the same prescribed DOFs and stiffness; combine `1.2D + 1.6L + αS`, with an
//! explicit factor `α` (1 to count settlement once). A single case with
//! settlement is weighted in full by its factor; it is not silently corrected.
//! Settlements that each case has of its own are part of `L(F)`: [`Settlements::OfEachCase`]
//! adds them like any other result, in as many cases as there are.
//!
//! Entities are matched by identifier, even if their order differs. Each
//! member requires identical station positions and end-action sizes.
//! Diagrams are the summed stations. Extrema are recalculated over
//! those stations, without using the maxima/minima stored in each input.
//! [`crate::results::add_critical_stations`] then adds the sections where the
//! combined diagrams turn, which this module cannot infer from samples.
//!
//! The envelope retains identifier, value, and, for member extrema,
//! position. An exact tie retains the first input; within a member,
//! the first station (smallest x/L). Cases and combinations have distinct
//! identities even with the same name. An envelope is not an equilibrium case.

use crate::ground::BedResult;
use crate::results::{
    station_extremes, CaseResults, Extreme, Field, MemberResult, NodeResult, SurfaceResult,
};
use crate::stories::{CutForces, StoryResult};
use crate::strips::StripResult;
use engine_contracts::CaseRef;
use engine_core::{EResult, EngineError, EntityRef, MemberId, NodeId, Real};
use engine_model::Combination;
use std::collections::{BTreeMap, BTreeSet};

/// Result of a user combination, reusing the results model.
#[derive(Clone, Debug, PartialEq)]
pub struct CombinationResults {
    /// Identifier of `engine_model::Combination`.
    pub id: String,
    /// Weighted sum; `case` is the combination id and `factor` is 1.
    pub results: CaseResults,
}

/// Identity of the governing result, with separate namespaces.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResultId {
    /// Load case name.
    Case(String),
    /// Combination identifier.
    Combination(String),
}

/// Borrowed envelope input, retained in user order.
#[derive(Clone, Copy, Debug)]
pub enum EnvelopeInput<'a> {
    /// Solved case, even if a load factor has already been applied.
    Case(&'a CaseResults),
    /// Computed combination.
    Combination(&'a CombinationResults),
}

impl<'a> EnvelopeInput<'a> {
    fn id(self) -> ResultId {
        match self {
            Self::Case(r) => ResultId::Case(r.case.0.clone()),
            Self::Combination(r) => ResultId::Combination(r.id.clone()),
        }
    }

    fn results(self) -> &'a CaseResults {
        match self {
            Self::Case(r) => r,
            Self::Combination(r) => &r.results,
        }
    }
}

/// SI component and its governing identity.
#[derive(Clone, Debug, PartialEq)]
pub struct GoverningValue {
    /// Governing case or combination.
    pub source: ResultId,
    /// Algebraic value, without absolute value or additional scaling.
    pub value: Real,
}

/// Maximum and minimum of a component across inputs.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueEnvelope {
    /// Algebraic maximum; first governing input on ties.
    pub max: GoverningValue,
    /// Algebraic minimum; first governing input on ties.
    pub min: GoverningValue,
}

/// Nodal envelopes in the DOF order of `NodeResult`.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeEnvelope {
    /// Node identifier.
    pub id: NodeId,
    /// Displacements `[Ux,Uy,Uz,Rx,Ry,Rz]`, m/rad.
    pub displacements: [ValueEnvelope; 6],
    /// Reactions `[Fx,Fy,Fz,Mx,My,Mz]`, N/N·m.
    pub reactions: [ValueEnvelope; 6],
}

/// Envelopes of the six section resultants at a common position.
#[derive(Clone, Debug, PartialEq)]
pub struct StationEnvelope {
    /// Dimensionless position x/L.
    pub position: Real,
    /// `[N,Vy,Vz,T,My,Mz]`, N/N·m.
    pub forces_local: [ValueEnvelope; 6],
}

/// Governing member extremum, with location and identity.
#[derive(Clone, Debug, PartialEq)]
pub struct GoverningExtreme {
    /// Governing case or combination.
    pub source: ResultId,
    /// SI value and position of the extremum.
    pub extreme: Extreme,
}

/// Global envelope of a field across inputs and member stations.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldEnvelope {
    /// Field N, Vy, Vz, T, My, or Mz.
    pub field: Field,
    /// Maximum of the recalculated maxima of each input.
    pub max: GoverningExtreme,
    /// Minimum of the recalculated minima of each input.
    pub min: GoverningExtreme,
}

/// Envelopes of end actions, diagrams, and section extrema.
#[derive(Clone, Debug, PartialEq)]
pub struct MemberEnvelope {
    /// Member identifier.
    pub id: MemberId,
    /// In the local DOF order of `MemberResult::end_forces_local`.
    pub end_forces_local: Vec<ValueEnvelope>,
    /// Common stations, in increasing order.
    pub stations: Vec<StationEnvelope>,
    /// Six fields, in the order N, Vy, Vz, T, My, Mz.
    pub extremes: Vec<FieldEnvelope>,
}

/// Envelopes of a wall or slab element.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceEnvelope {
    /// Element identifier.
    pub id: MemberId,
    /// Points with their resultants, in the order of [`SurfaceResult::points`].
    pub points: Vec<SurfacePointEnvelope>,
}

/// Envelopes at a point of a wall or slab.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfacePointEnvelope {
    /// Natural coordinates.
    pub natural: [Real; 2],
    /// In the order of `SurfacePoint::resultants`.
    pub resultants: [ValueEnvelope; 8],
}

/// Envelopes of what crosses both levels of a story.
#[derive(Clone, Debug, PartialEq)]
pub struct CutEnvelope {
    /// Just above the lower level.
    pub bottom: [ValueEnvelope; 6],
    /// Just below the upper level.
    pub top: [ValueEnvelope; 6],
}

/// Envelopes of a story.
#[derive(Clone, Debug, PartialEq)]
pub struct StoryEnvelope {
    /// Story identifier.
    pub id: String,
    /// Drifts along X and Y of each vertical line, by the node at its top.
    pub drifts: Vec<(NodeId, [ValueEnvelope; 2])>,
    /// Everything that crosses each level.
    pub forces: CutEnvelope,
    /// The groups, in their order.
    pub groups: Vec<(String, CutEnvelope)>,
}

/// Envelopes along a strip.
#[derive(Clone, Debug, PartialEq)]
pub struct StripEnvelope {
    /// Strip identifier.
    pub id: String,
    /// In the order of [`StripResult::stations`].
    pub stations: Vec<StationEnvelope>,
}

/// Envelopes of the ground under slabs.
#[derive(Clone, Debug, PartialEq)]
pub struct BedEnvelope {
    /// Name of the bed.
    pub id: String,
    /// Pressure at each node, Pa.
    pub pressures: Vec<(NodeId, ValueEnvelope)>,
    /// Force of the ground on the slabs or members, N.
    pub force: [ValueEnvelope; 3],
    /// Ground along members: the moment and then, for each of
    /// [`stations`](crate::ground::LineResult::stations), its load and its pressure if it has one.
    pub line: Option<Vec<ValueEnvelope>>,
}

/// Algebraic envelope; each component may have a different governing input.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvelopeResults {
    /// Input identities in the order used to resolve ties.
    pub sources: Vec<ResultId>,
    /// Nodes by ascending identifier.
    pub nodes: Vec<NodeEnvelope>,
    /// Members by ascending identifier.
    pub members: Vec<MemberEnvelope>,
    /// Walls and slabs by ascending identifier.
    pub surfaces: Vec<SurfaceEnvelope>,
    /// Stories, in the order of the results.
    pub stories: Vec<StoryEnvelope>,
    /// Strips, in the order of the results.
    pub strips: Vec<StripEnvelope>,
    /// Beds of ground, in the order of the results.
    pub beds: Vec<BedEnvelope>,
}

/// Where the prescribed displacements of the cases to combine come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settlements {
    /// From the system, so every case has the same ones, without the factor of its loads.
    OfTheSystem,
    /// From [`engine_assembly::LinearSystem::set_settlements`]: each case has its own.
    OfEachCase,
}

/// Superposes existing results according to the terms of a combination.
///
/// ENG-E-0003: missing referenced case, even with a zero factor.
/// ENG-E-0008: nonfinite factor/data or overflow of a product or partial sum.
/// ENG-E-0010: empty terms/repository, duplicate cases or entities,
/// incompatible topology/sizes/stations, multiple cases with nonzero prescribed
/// displacements or inconsistent prescribed metadata (Case entities). All terms
/// must share the prescribed DOFs, even if their values differ.
/// Terms with a zero factor
/// are also validated. Unreferenced cases are checked only for duplication.
/// Does not modify inputs. Extrema are computed after summation.
pub fn combine(combination: &Combination, cases: &[CaseResults]) -> EResult<CombinationResults> {
    combine_with_check(combination, cases, Settlements::OfTheSystem, &mut || Ok(()))
}

/// Cooperative superposition per term, node, and member, without reordering sums.
pub fn combine_with_check(
    combination: &Combination,
    cases: &[CaseResults],
    settlements: Settlements,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<CombinationResults> {
    check()?;
    if combination.terms.is_empty() || cases.is_empty() {
        return Err(invalid("Empty combination or case repository."));
    }
    let mut available = BTreeMap::new();
    for case in cases {
        check()?;
        if available.insert(case.case.0.as_str(), case).is_some() {
            return Err(invalid("Duplicate case in repository."));
        }
    }
    let mut seen = BTreeSet::new();
    let mut terms = Vec::new();
    let mut settlement_case = None;
    for term in &combination.terms {
        check()?;
        number(term.factor)?;
        if !seen.insert(term.case.as_str()) {
            return Err(invalid("Duplicate case in terms."));
        }
        let case = available.get(term.case.as_str()).ok_or_else(|| {
            let mut e = EngineError::new("ENG-E-0003", "Missing case in combination.");
            e.entities.push(EntityRef::Case(term.case.clone()));
            e
        })?;
        let input = layout(case)?;
        let settled = case.nodes.iter().any(|node| {
            let values = node.prescribed_displacements.iter();
            values.flatten().any(|value| *value != 0.0)
        });
        if settled && settlements == Settlements::OfTheSystem {
            if let Some(previous) = settlement_case {
                let mut e = invalid(
                    "Multiple cases with nonzero prescribed displacements. Solve the loads with zero prescribed displacements and use a separate settlement case with an explicit factor.",
                );
                e.entities.push(EntityRef::Case(previous));
                e.entities.push(EntityRef::Case(term.case.clone()));
                return Err(e);
            }
            settlement_case = Some(term.case.clone());
        }
        terms.push((term.factor, input));
    }
    let (_, first) = terms
        .first()
        .ok_or_else(|| invalid("Combination has no terms."))?;
    for (_, next) in &terms {
        check()?;
        compatible(first, next)?;
        for (a, b) in first.nodes.values().zip(next.nodes.values()) {
            if a.prescribed_displacements.map(|p| p.is_some())
                != b.prescribed_displacements.map(|p| p.is_some())
            {
                let mut e = invalid("Incompatible prescribed DOF sets across cases.");
                e.entities.push(EntityRef::Case(first.case.into()));
                e.entities.push(EntityRef::Case(next.case.into()));
                return Err(e);
            }
        }
    }
    let mut output = CaseResults {
        case: CaseRef(combination.id.clone()),
        factor: 1.0,
        nodes: first.nodes.values().map(|n| (*n).clone()).collect(),
        members: first.members.values().map(|m| (*m).clone()).collect(),
        surfaces: first.surfaces.values().map(|s| (*s).clone()).collect(),
        stories: first.stories.to_vec(),
        strips: first.strips.to_vec(),
        beds: first.beds.to_vec(),
    };
    for n in &mut output.nodes {
        n.displacements.fill(0.0);
        n.reactions.fill(0.0);
    }
    for m in &mut output.members {
        m.end_forces_local.fill(0.0);
        for s in &mut m.stations {
            s.forces_local.fill(0.0);
        }
        m.extremes.clear();
    }
    for point in output.surfaces.iter_mut().flat_map(|s| &mut s.points) {
        point.resultants.fill(0.0);
    }
    for story in &mut output.stories {
        story.visit(&mut |value| *value = 0.0);
    }
    for strip in &mut output.strips {
        strip.visit(&mut |value| *value = 0.0);
    }
    for bed in &mut output.beds {
        bed.visit(&mut |value| *value = 0.0);
    }
    for (factor, input) in &terms {
        check()?;
        for (n, source) in output.nodes.iter_mut().zip(input.nodes.values()) {
            check()?;
            add(&mut n.displacements, &source.displacements, *factor)?;
            add(&mut n.reactions, &source.reactions, *factor)?;
        }
        for (m, source) in output.members.iter_mut().zip(input.members.values()) {
            check()?;
            add(&mut m.end_forces_local, &source.end_forces_local, *factor)?;
            for (s, source) in m.stations.iter_mut().zip(&source.stations) {
                add(&mut s.forces_local, &source.forces_local, *factor)?;
            }
        }
        for (s, source) in output.surfaces.iter_mut().zip(input.surfaces.values()) {
            check()?;
            for (p, source) in s.points.iter_mut().zip(&source.points) {
                add(&mut p.resultants, &source.resultants, *factor)?;
            }
        }
        for (s, source) in output.stories.iter_mut().zip(input.stories) {
            check()?;
            let mut terms = values(source).into_iter();
            s.visit(&mut |sum| *sum += factor * terms.next().unwrap_or(0.0));
            numbers(&values(s))?;
        }
        for (s, source) in output.strips.iter_mut().zip(input.strips) {
            check()?;
            for (s, source) in s.stations.iter_mut().zip(&source.stations) {
                add(&mut s.forces_local, &source.forces_local, *factor)?;
            }
        }
        for (s, source) in output.beds.iter_mut().zip(input.beds) {
            check()?;
            for ((_, sum), (_, value)) in s.pressures.iter_mut().zip(&source.pressures) {
                add(std::slice::from_mut(sum), &[*value], *factor)?;
            }
            add(&mut s.force, &source.force, *factor)?;
            if let (Some(line), Some(source)) = (&mut s.line, &source.line) {
                let mut terms = source.values().into_iter();
                line.visit(&mut |sum| *sum += factor * terms.next().unwrap_or(0.0));
                numbers(&line.values())?;
            }
        }
    }
    for m in &mut output.members {
        m.extremes = station_extremes(&m.stations)?;
    }
    for n in &mut output.nodes {
        for (prescribed, &value) in n.prescribed_displacements.iter_mut().zip(&n.displacements) {
            if prescribed.is_some() {
                *prescribed = Some(value);
            }
        }
    }
    Ok(CombinationResults {
        id: combination.id.clone(),
        results: output,
    })
}

/// Computes maxima/minima per component, station, and member field, also of walls, slabs,
/// stories, strips, and beds. [`crate::envelope`] keeps what acts with each value too.
///
/// ENG-E-0010 for empty/duplicate inputs or incompatible results;
/// ENG-E-0008 for nonfinite data. Ties: first input; for equal
/// values within a member: first station. Extrema of each input are
/// recalculated over its stations, without relying on stored extrema.
pub fn envelope(inputs: &[EnvelopeInput<'_>]) -> EResult<EnvelopeResults> {
    let first_input = inputs
        .first()
        .ok_or_else(|| invalid("Envelope has no entries."))?;
    let mut seen = BTreeSet::new();
    let mut layouts = Vec::new();
    for &input in inputs {
        if !seen.insert(input.id()) {
            return Err(invalid("Duplicate entry in envelope."));
        }
        layouts.push(layout(input.results())?);
    }
    let first = layouts
        .first()
        .ok_or_else(|| invalid("Envelope has no results."))?;
    for next in &layouts {
        compatible(first, next)?;
    }
    let id = first_input.id();
    let mut output = EnvelopeResults {
        sources: inputs.iter().map(|i| i.id()).collect(),
        nodes: first
            .nodes
            .values()
            .map(|n| NodeEnvelope {
                id: n.id,
                displacements: n.displacements.map(|v| initial(v, &id)),
                reactions: n.reactions.map(|v| initial(v, &id)),
            })
            .collect(),
        members: Vec::new(),
        surfaces: Vec::new(),
        stories: Vec::new(),
        strips: Vec::new(),
        beds: Vec::new(),
    };
    for m in first.members.values() {
        output.members.push(MemberEnvelope {
            id: m.id,
            end_forces_local: m
                .end_forces_local
                .iter()
                .map(|&v| initial(v, &id))
                .collect(),
            stations: m
                .stations
                .iter()
                .map(|s| StationEnvelope {
                    position: s.position,
                    forces_local: s.forces_local.map(|v| initial(v, &id)),
                })
                .collect(),
            extremes: station_extremes(&m.stations)?
                .into_iter()
                .map(|e| FieldEnvelope {
                    field: e.field,
                    max: GoverningExtreme {
                        source: id.clone(),
                        extreme: e.max,
                    },
                    min: GoverningExtreme {
                        source: id.clone(),
                        extreme: e.min,
                    },
                })
                .collect(),
        });
    }
    for (&input, data) in inputs.iter().zip(&layouts).skip(1) {
        let id = input.id();
        for (n, source) in output.nodes.iter_mut().zip(data.nodes.values()) {
            update_values(&mut n.displacements, &source.displacements, &id);
            update_values(&mut n.reactions, &source.reactions, &id);
        }
        for (m, source) in output.members.iter_mut().zip(data.members.values()) {
            update_values(&mut m.end_forces_local, &source.end_forces_local, &id);
            for (s, source) in m.stations.iter_mut().zip(&source.stations) {
                update_values(&mut s.forces_local, &source.forces_local, &id);
            }
            for (e, source) in m
                .extremes
                .iter_mut()
                .zip(station_extremes(&source.stations)?)
            {
                if source.max.value > e.max.extreme.value {
                    e.max = GoverningExtreme {
                        source: id.clone(),
                        extreme: source.max,
                    };
                }
                if source.min.value < e.min.extreme.value {
                    e.min = GoverningExtreme {
                        source: id.clone(),
                        extreme: source.min,
                    };
                }
            }
        }
    }
    let ids: Vec<_> = inputs.iter().map(|i| i.id()).collect();
    let all = Inputs {
        ids: &ids,
        layouts: &layouts,
    };
    for (id, surface) in &first.surfaces {
        let points = surface.points.iter().enumerate();
        output.surfaces.push(SurfaceEnvelope {
            id: *id,
            points: points
                .map(|(p, point)| SurfacePointEnvelope {
                    natural: point.natural,
                    resultants: all.each(|data| data.surfaces[id].points[p].resultants),
                })
                .collect(),
        });
    }
    for (i, story) in first.stories.iter().enumerate() {
        let cut = |read: &dyn Fn(&StoryResult) -> CutForces| CutEnvelope {
            bottom: all.each(|data| read(&data.stories[i]).bottom),
            top: all.each(|data| read(&data.stories[i]).top),
        };
        let drifts = story.drifts.iter().enumerate();
        let groups = story.groups.iter().enumerate();
        output.stories.push(StoryEnvelope {
            id: story.id.clone(),
            drifts: drifts
                .map(|(d, line)| (line.node, all.each(|data| data.stories[i].drifts[d].ratio)))
                .collect(),
            forces: cut(&|s| s.forces),
            groups: groups
                .map(|(g, (id, _))| (id.clone(), cut(&|s| s.groups[g].1)))
                .collect(),
        });
    }
    for (i, strip) in first.strips.iter().enumerate() {
        let stations = strip.stations.iter().enumerate();
        output.strips.push(StripEnvelope {
            id: strip.id.clone(),
            stations: stations
                .map(|(s, station)| StationEnvelope {
                    position: station.position,
                    forces_local: all.each(|data| data.strips[i].stations[s].forces_local),
                })
                .collect(),
        });
    }
    for (i, bed) in first.beds.iter().enumerate() {
        let pressures = bed.pressures.iter().enumerate();
        output.beds.push(BedEnvelope {
            id: bed.id.clone(),
            pressures: pressures
                .map(|(p, (node, _))| {
                    let [pressure] = all.each(|data| [data.beds[i].pressures[p].1]);
                    (*node, pressure)
                })
                .collect(),
            force: all.each(|data| data.beds[i].force),
            line: bed.line.as_ref().map(|line| {
                let moment = |data: &Layout<'_>| data.beds[i].line.as_ref().map(|l| l.moment);
                let mut found = all.each(|data| moment(data).unwrap_or_default()).to_vec();
                for (s, station) in line.stations.iter().enumerate() {
                    let own = |data: &Layout<'_>| {
                        let line = data.beds[i].line.as_ref();
                        line.map_or(*station, |line| line.stations[s])
                    };
                    found.extend(all.each(|data| own(data).load));
                    if station.pressure.is_some() {
                        found.extend(all.each(|data| [own(data).pressure.unwrap_or(0.0)]));
                    }
                }
                found
            }),
        });
    }
    Ok(output)
}

/// All the inputs of an envelope, already known to be compatible.
struct Inputs<'a> {
    ids: &'a [ResultId],
    layouts: &'a [Layout<'a>],
}

impl Inputs<'_> {
    /// Envelope of each component of a response.
    fn each<const N: usize>(&self, read: impl Fn(&Layout<'_>) -> [Real; N]) -> [ValueEnvelope; N] {
        let mut found = read(&self.layouts[0]).map(|v| initial(v, &self.ids[0]));
        for (data, id) in self.layouts.iter().zip(self.ids).skip(1) {
            update_values(&mut found, &read(data), id);
        }
        found
    }
}

struct Layout<'a> {
    case: &'a str,
    nodes: BTreeMap<NodeId, &'a NodeResult>,
    members: BTreeMap<MemberId, &'a MemberResult>,
    surfaces: BTreeMap<MemberId, &'a SurfaceResult>,
    stories: &'a [StoryResult],
    strips: &'a [StripResult],
    beds: &'a [BedResult],
}

fn values(story: &StoryResult) -> Vec<Real> {
    let mut values = Vec::new();
    story.clone().visit(&mut |value| values.push(*value));
    values
}

fn layout(results: &CaseResults) -> EResult<Layout<'_>> {
    number(results.factor)?;
    if results.nodes.is_empty() {
        return Err(invalid("Result has no nodes."));
    }
    let mut nodes = BTreeMap::new();
    for n in &results.nodes {
        if nodes.insert(n.id, n).is_some() {
            return Err(invalid("Duplicate node."));
        }
        numbers(&n.displacements)?;
        numbers(&n.reactions)?;
        for (prescribed, &value) in n.prescribed_displacements.iter().zip(&n.displacements) {
            if let Some(prescribed) = prescribed {
                number(*prescribed).map_err(|mut e| {
                    e.entities.push(EntityRef::Case(results.case.0.clone()));
                    e
                })?;
                if *prescribed != value {
                    let mut e =
                        invalid("Prescribed displacement is inconsistent with the nodal result.");
                    e.entities.push(EntityRef::Case(results.case.0.clone()));
                    return Err(e);
                }
            }
        }
    }
    let mut members = BTreeMap::new();
    for m in &results.members {
        if members.insert(m.id, m).is_some() {
            return Err(invalid("Duplicate member."));
        }
        if m.end_forces_local.is_empty() || m.stations.len() < 2 {
            return Err(invalid("Member has no end actions or stations."));
        }
        numbers(&m.end_forces_local)?;
        let mut previous = None;
        for s in &m.stations {
            number(s.position)?;
            numbers(&s.forces_local)?;
            if !(0.0..=1.0).contains(&s.position) || previous.is_some_and(|p| p >= s.position) {
                return Err(invalid(
                    "Stations are out of range, unordered, or duplicated.",
                ));
            }
            previous = Some(s.position);
        }
        if m.stations.first().is_none_or(|s| s.position != 0.0)
            || m.stations.last().is_none_or(|s| s.position != 1.0)
        {
            return Err(invalid("Missing end stations 0 and 1."));
        }
        // Public extrema may be stale: they are not used in the calculation.
        for e in &m.extremes {
            numbers(&[e.max.value, e.max.at_station, e.min.value, e.min.at_station])?;
        }
    }
    let mut surfaces = BTreeMap::new();
    for s in &results.surfaces {
        if surfaces.insert(s.id, s).is_some() {
            return Err(invalid("Duplicate member."));
        }
        for point in &s.points {
            numbers(&point.natural)?;
            numbers(&point.resultants)?;
        }
    }
    for s in &results.stories {
        numbers(&values(s))?;
    }
    for station in results.strips.iter().flat_map(|s| &s.stations) {
        numbers(&station.forces_local)?;
    }
    for bed in &results.beds {
        numbers(&bed.force)?;
        if let Some(line) = &bed.line {
            numbers(&line.values())?;
        }
        for (_, pressure) in &bed.pressures {
            number(*pressure)?;
        }
    }
    Ok(Layout {
        case: &results.case.0,
        nodes,
        members,
        surfaces,
        stories: &results.stories,
        strips: &results.strips,
        beds: &results.beds,
    })
}

fn compatible(a: &Layout<'_>, b: &Layout<'_>) -> EResult<()> {
    if !a.nodes.keys().eq(b.nodes.keys())
        || !a.members.keys().eq(b.members.keys())
        || !a.surfaces.keys().eq(b.surfaces.keys())
    {
        return Err(invalid("Incompatible node or member sets."));
    }
    if a.stories.len() != b.stories.len()
        || !a.stories.iter().zip(b.stories).all(|(a, b)| a.matches(b))
    {
        return Err(invalid("Incompatible stories."));
    }
    if a.strips.len() != b.strips.len() || !a.strips.iter().zip(b.strips).all(|(a, b)| a.matches(b))
    {
        return Err(invalid("Incompatible strips."));
    }
    if a.beds.len() != b.beds.len() || !a.beds.iter().zip(b.beds).all(|(a, b)| a.matches(b)) {
        return Err(invalid("Incompatible ground."));
    }
    for (a, b) in a.members.values().zip(b.members.values()) {
        if a.end_forces_local.len() != b.end_forces_local.len()
            || a.stations.len() != b.stations.len()
            || !a
                .stations
                .iter()
                .zip(&b.stations)
                .all(|(a, b)| a.position == b.position)
        {
            let mut e = invalid("Incompatible end actions or stations.");
            e.entities.push(EntityRef::Member(a.id));
            return Err(e);
        }
    }
    for (a, b) in a.surfaces.values().zip(b.surfaces.values()) {
        let natural = |s: &SurfaceResult| s.points.iter().map(|p| p.natural).collect::<Vec<_>>();
        if natural(a) != natural(b) {
            let mut e = invalid("Incompatible points of a wall or slab.");
            e.entities.push(EntityRef::Member(a.id));
            return Err(e);
        }
    }
    Ok(())
}

fn add(target: &mut [Real], source: &[Real], factor: Real) -> EResult<()> {
    for (sum, &value) in target.iter_mut().zip(source) {
        let product = factor * value;
        number(product)?;
        *sum += product;
        number(*sum)?;
    }
    Ok(())
}

fn initial(value: Real, id: &ResultId) -> ValueEnvelope {
    let v = GoverningValue {
        source: id.clone(),
        value,
    };
    ValueEnvelope {
        max: v.clone(),
        min: v,
    }
}

fn update_values(target: &mut [ValueEnvelope], source: &[Real], id: &ResultId) {
    for (e, &value) in target.iter_mut().zip(source) {
        if value > e.max.value {
            e.max = GoverningValue {
                source: id.clone(),
                value,
            };
        }
        if value < e.min.value {
            e.min = GoverningValue {
                source: id.clone(),
                value,
            };
        }
    }
}

fn number(value: Real) -> EResult<()> {
    if !value.is_finite() {
        return Err(EngineError::new(
            "ENG-E-0008",
            "Combination/envelope: non-finite data or result.",
        ));
    }
    Ok(())
}

fn numbers(values: &[Real]) -> EResult<()> {
    for &value in values {
        number(value)?;
    }
    Ok(())
}

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}
