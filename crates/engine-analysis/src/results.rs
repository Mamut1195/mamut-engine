//! Structural results in SI and queries for a linear static case.
//!
//! Owned data with public fields, without element references in the output.
//! Prepared for future serialization: the `results/1` schema, JSON,
//! hashes, and serialized provenance belong to ENG-CORE-005, still pending.
//! This module builds on ENG-ANL-001 and does not implement that boundary.
//!
//! Stations are normalized from −0.0 to +0.0, sorted, and deduplicated,
//! always including the ends.
//! The default is `[0, 0.25, 0.5, 0.75, 1]`. For `frame2d.euler_elastic`,
//! exact roots of shear and of the moment derivative under uniform loads
//! are added; for any other member with span loads, [`critical_stations`].
//! Local signs are those of `Element::recover`: ends as actions
//! on the member, stations on the positive face `[N,Vy,Vz,T,My,Mz]`.

use crate::cuts::{CutResults, Cuts};
use crate::ground::BedResult;
use crate::pdelta::PDeltaTotal;
use crate::stories::StoryResult;
use crate::strips::StripResult;
use crate::{finite, StaticCaseResult};
use engine_assembly::{DiaphragmForces, LinearSystem, Reaction, TieForces};
use engine_contracts::{
    CaseRef, Element, ElementCtx, ElementOutput, ElementParams, MemberLoad, SurfaceElement,
    SurfacePoint,
};
use engine_core::math;
use engine_core::{Dim, DofIndex, EResult, EngineError, EntityRef, MemberId, NodeId, Real};
use engine_linalg::{DMat, LinAlgBackend};
use std::collections::{BTreeMap, BTreeSet};

/// Dimensionless stations used when no list is provided.
pub const DEFAULT_STATIONS: [Real; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

/// View of the solved member; must match the same model/case as the system.
/// Does not assemble, accept, or modify history. Loads are scaled once
/// by `StaticCaseResult::factor`, including zero or negative factors.
/// The collection must include all members to check nodal equilibrium.
pub struct MemberRecovery<'a> {
    /// Unique member identifier; not interpreted as a vector index.
    pub id: MemberId,
    /// Nodes in the order required by the element.
    pub nodes: &'a [NodeId],
    /// Element that produced the assembled contribution.
    pub element: &'a dyn Element,
    /// Element context dimension.
    pub dim: Dim,
    /// Resolved SI parameters of the element.
    pub params: &'a ElementParams,
    /// Accepted history, never trial history.
    pub committed: &'a [Real],
    /// Span loads of this case and member, UNSCALED.
    pub loads: &'a [MemberLoad],
    /// Stations x/L; `None` uses defaults, an empty list uses only the ends.
    pub stations: Option<&'a [Real]>,
}

/// View of a solved wall or slab element, with the same rules as [`MemberRecovery`].
pub struct SurfaceRecovery<'a> {
    /// Unique identifier, in the same sequence as the members.
    pub id: MemberId,
    /// D3 nodes in the order required by the element.
    pub nodes: &'a [NodeId],
    /// Element that produced the assembled contribution.
    pub element: &'a dyn SurfaceElement,
    /// Surface loads of this case, UNSCALED.
    pub loads: &'a [MemberLoad],
    /// Loads that form its Kg, as given to `pdelta::geometric_producer`; empty without Kg.
    pub reference: &'a [MemberLoad],
}

/// Solved second-order state: load cases acting together on `K + Kg`.
pub struct SecondOrderState<'a> {
    /// Name of the results.
    pub case: CaseRef,
    /// Load cases that act together, each one with its factor.
    pub terms: Vec<(CaseRef, Real)>,
    /// Global displacements whose axial forces form Kg.
    pub reference: &'a [Real],
    /// Solution of all the loads with that Kg.
    pub total: &'a PDeltaTotal,
}

/// Member of a second-order recovery.
pub struct SecondOrderMember<'a> {
    /// Member with the span loads of every term TOGETHER, each one already
    /// multiplied by its factor.
    pub member: MemberRecovery<'a>,
    /// Loads that form its Kg, as given to `pdelta::geometric_producer`.
    pub reference: &'a [MemberLoad],
}

/// Selectable field; local resultants retain both D3 directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Global nodal vector of translations in m and rotations in rad.
    Displacements,
    /// Global nodal vector of forces in N and couples in N·m.
    Reactions,
    /// Local end actions in the element DOF order.
    EndForcesLocal,
    /// Axial force N, positive in tension.
    N,
    /// Local y shear, N (V in frame2d).
    Vy,
    /// Local z shear, N.
    Vz,
    /// Local x torsion, N·m.
    T,
    /// Local y moment, N·m.
    My,
    /// Local z moment, N·m (M in frame2d).
    Mz,
}

const FORCE_FIELDS: [Field; 6] = [
    Field::N,
    Field::Vy,
    Field::Vz,
    Field::T,
    Field::My,
    Field::Mz,
];

/// Displacements and reactions grouped by node.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeResult {
    /// Node identifier.
    pub id: NodeId,
    /// `[Ux,Uy,Uz,Rx,Ry,Rz]` in m/rad; missing components are zero.
    pub displacements: [Real; 6],
    /// Prescribed values `[Ux,Uy,Uz,Rx,Ry,Rz]` in m/rad, without load factor.
    /// `None` indicates a free, dependent, or missing DOF. When constructing results
    /// manually, these data must be retained to combine settlements.
    pub prescribed_displacements: [Option<Real>; 6],
    /// `[Fx,Fy,Fz,Mx,My,Mz]` in N/N·m; free or missing DOFs are zero.
    pub reactions: [Real; 6],
}

/// Exact local resultants returned by the element at a station.
#[derive(Clone, Debug, PartialEq)]
pub struct StationResult {
    /// Dimensionless position x/L in `[0,1]`.
    pub position: Real,
    /// `[N,Vy,Vz,T,My,Mz]` in N/N·m, on the local positive face.
    pub forces_local: [Real; 6],
}

/// Algebraic extreme value and location (not an absolute-value extremum).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extreme {
    /// SI value of the field.
    pub value: Real,
    /// Station x/L where it occurs; ties retain the first (smallest x/L).
    pub at_station: Real,
}

/// Algebraic maximum and minimum of a member field.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldExtremes {
    /// One of N, Vy, Vz, T, My, Mz.
    pub field: Field,
    /// Maximum and its location.
    pub max: Extreme,
    /// Minimum and its location.
    pub min: Extreme,
}

/// Actions, diagrams, and extrema of a member.
#[derive(Clone, Debug, PartialEq)]
pub struct MemberResult {
    /// Member identifier.
    pub id: MemberId,
    /// Local actions on ends i/j, node then element DOF.
    /// Frame2d: `[Ni,Vi,Mi,Nj,Vj,Mj]`; truss: local translations per node.
    pub end_forces_local: Vec<Real>,
    /// Requested stations plus ends and critical stations, in increasing order.
    pub stations: Vec<StationResult>,
    /// Six maximum/minimum pairs, in the order N, Vy, Vz, T, My, Mz.
    pub extremes: Vec<FieldExtremes>,
}

/// Resultants of a wall or slab element.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceResult {
    /// Element identifier.
    pub id: MemberId,
    /// Center first, then the corners in node order.
    pub points: Vec<SurfacePoint>,
}

/// Owned postprocessing data model; `results/1` serialization pending.
#[derive(Clone, Debug, PartialEq)]
pub struct CaseResults {
    /// Nominal system case.
    pub case: CaseRef,
    /// Factor applied to loads, not settlements.
    pub factor: Real,
    /// All map nodes, by ascending identifier.
    pub nodes: Vec<NodeResult>,
    /// Recovered members, by ascending identifier.
    pub members: Vec<MemberResult>,
    /// Recovered walls and slabs, by ascending identifier.
    pub surfaces: Vec<SurfaceResult>,
    /// Drifts and forces by story, in the order of [`crate::stories::Stories`].
    pub stories: Vec<StoryResult>,
    /// Resultants by strip, in the order of [`crate::strips::Strips`].
    pub strips: Vec<StripResult>,
    /// Ground under slabs, in the order of [`Cuts::beds`].
    pub beds: Vec<BedResult>,
}

/// Nodal projection of a query; `None` means an excluded field.
#[derive(Clone, Debug, PartialEq)]
pub struct QueriedNode {
    /// Selected node.
    pub id: NodeId,
    /// Global displacements in [`NodeResult`] order.
    pub displacements: Option<[Real; 6]>,
    /// Global reactions in [`NodeResult`] order.
    pub reactions: Option<[Real; 6]>,
}

/// Value of a selected local field at a station.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldValue {
    /// Local field.
    pub field: Field,
    /// Value in N or N·m according to the field.
    pub value: Real,
}

/// Station projected onto the selected local fields.
#[derive(Clone, Debug, PartialEq)]
pub struct QueriedStation {
    /// Station x/L.
    pub position: Real,
    /// Only selected local fields, in the order N, Vy, Vz, T, My, Mz.
    pub values: Vec<FieldValue>,
}

/// Projection of a member, without values of excluded fields.
#[derive(Clone, Debug, PartialEq)]
pub struct QueriedMember {
    /// Selected member.
    pub id: MemberId,
    /// End actions, or `None` if that field was excluded.
    pub end_forces_local: Option<Vec<Real>>,
    /// Empty if no local field was selected.
    pub stations: Vec<QueriedStation>,
    /// Only extrema of selected local fields.
    pub extremes: Vec<FieldExtremes>,
}

/// Owned query for future serialization, without a JSON schema in this ticket.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryResults {
    /// Queried case.
    pub case: CaseRef,
    /// Case factor.
    pub factor: Real,
    /// Selected nodes.
    pub nodes: Vec<QueriedNode>,
    /// Selected members.
    pub members: Vec<QueriedMember>,
}

impl CaseResults {
    /// Recovers a case using its global displacements (including prescribed values).
    /// Recalculates reactions with K and the system's physical loads; does not depend
    /// on reduced copies or reactions stored in the analysis result.
    /// The caller supplies all system members and their loads for the case.
    /// Checks per global DOF `−Σ(f_int,e − f_carga,e) + F_nodal + R = 0`:
    /// end actions ON the member are computed in global axes through
    /// `Element::respond` and `Element::load_vector`, without inferring local axes.
    /// Includes diaphragm actions when present. Requires relative residual
    /// ≤ 1e-9 with respect to the sum of term magnitudes for that DOF, with a
    /// floor of 1 N or 1 N·m, as in the SI analysis checks. The tolerance
    /// allows recovery/assembly rounding, not load differences.
    /// An inconsistency returns ENG-E-0010 with case, node, DOF, and incident
    /// members. This checks equilibrium, not identity: erroneous contributions
    /// that cancel nodally may be indistinguishable.
    /// ENG-E-0002 for duplicate ids/connectivity/DOFs, ENG-E-0003 for missing
    /// references, ENG-E-0010 for inconsistent sizes/stations/prescribed values,
    /// ENG-E-0008 for nonfinite values, and ENG-E-0012 for inconsistent element output.
    /// Propagates element diagnostics with the member in entities.
    pub fn recover<B: LinAlgBackend>(
        solution: &StaticCaseResult,
        system: &LinearSystem<B>,
        members: &[MemberRecovery<'_>],
    ) -> EResult<Self> {
        Self::recover_with_check(solution, system, members, &mut || Ok(()))
    }

    /// Cooperative recovery, checked between nodes and members.
    pub fn recover_with_check<B: LinAlgBackend>(
        solution: &StaticCaseResult,
        system: &LinearSystem<B>,
        members: &[MemberRecovery<'_>],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        Self::recover_with_surfaces(solution, system, members, &[], &Cuts::default(), check)
    }

    /// [`Self::recover_with_check`] of a model that also has walls, slabs, stories, or strips.
    /// Members and surfaces together must be all the elements of the system.
    pub fn recover_with_surfaces<B: LinAlgBackend>(
        solution: &StaticCaseResult,
        system: &LinearSystem<B>,
        members: &[MemberRecovery<'_>],
        surfaces: &[SurfaceRecovery<'_>],
        cuts: &Cuts,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        check()?;
        let map = system.dof_map();
        let global = &solution.global_displacements;
        size(global.len(), map.len())?;
        finite(global)?;
        finite(&[solution.factor])?;
        for (&value, prescribed) in global.iter().zip(system.constraints().prescribed_values()) {
            if prescribed.is_some_and(|p| p != value) {
                return Err(error("ENG-E-0010", "Inconsistent prescribed displacement."));
            }
        }
        let free: Vec<_> = system
            .constraints()
            .free_dofs()
            .iter()
            .map(|i| global[i.0 as usize])
            .collect();
        let reactions = system.reactions(&free, &solution.case, solution.factor)?;
        let recovered = Recovered {
            case: &solution.case,
            factor: solution.factor,
            global,
            nodal: system.global_nodal_force(&solution.case, solution.factor)?,
            reactions: &reactions,
            diaphragms: &system.diaphragm_forces(&free, &solution.case, solution.factor)?,
            ties: system.tie_forces_of(
                system.stiffness(),
                &free,
                &system.global_force(&solution.case, solution.factor)?,
                false,
            )?,
            cuts,
        };
        let members: Vec<_> = members.iter().map(|m| (m, None)).collect();
        recovered.results(system, &members, surfaces, None, check)
    }

    /// Recovers the elastic response `K u = force` to a global force that is not one load
    /// case. `nodal` is the part of it that the loads of `members` and `surfaces` do not
    /// give. The checks are those of [`Self::recover`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn recover_force<B: LinAlgBackend>(
        case: CaseRef,
        system: &LinearSystem<B>,
        free: &[Real],
        (nodal, force): (&[Real], &[Real]),
        members: &[MemberRecovery<'_>],
        surfaces: &[SurfaceRecovery<'_>],
        cuts: &Cuts,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        check()?;
        let recovered = Recovered {
            case: &case,
            factor: 1.0,
            global: &system.constraints().expand(free)?,
            nodal: nodal.to_vec(),
            reactions: &system.reactions_of(system.stiffness(), free, force)?,
            diaphragms: &system.diaphragm_forces_of(system.stiffness(), free, force)?,
            ties: system.tie_forces_of(system.stiffness(), free, force, false)?,
            cuts,
        };
        let members: Vec<_> = members.iter().map(|m| (m, None)).collect();
        recovered.results(system, &members, surfaces, None, check)
    }

    /// Recovers the loads that act together in a second-order state, with factor 1.
    /// End actions are `(K+Kg)u−f` in
    /// the axes of the undeformed member, and the moments include the axial force acting
    /// on the deflection, with the interpolation of Kg. The nodal balance of
    /// [`Self::recover`] is checked with K + Kg.
    /// Walls and slabs take the loads of every term, already multiplied by their factors.
    /// Their resultants are elastic: they follow the axes of the deformed surface.
    /// ENG-E-0010 without terms; ENG-E-0013 if an element does not implement
    /// `Element::geometric_recover`; otherwise the errors of [`Self::recover`].
    pub fn recover_second_order<B: LinAlgBackend>(
        state: &SecondOrderState<'_>,
        system: &LinearSystem<B>,
        members: &[SecondOrderMember<'_>],
        surfaces: &[SurfaceRecovery<'_>],
        cuts: &Cuts,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        check()?;
        let total = state.total;
        size(total.global_displacements.len(), system.dof_map().len())?;
        size(state.reference.len(), system.dof_map().len())?;
        let ((case, factor), rest) = state
            .terms
            .split_first()
            .ok_or_else(|| error("ENG-E-0010", "Second-order state without load cases."))?;
        let mut nodal = system.global_nodal_force(case, *factor)?;
        for (case, factor) in rest {
            for (sum, value) in nodal
                .iter_mut()
                .zip(system.global_nodal_force(case, *factor)?)
            {
                *sum += value;
            }
        }
        let recovered = Recovered {
            case: &state.case,
            factor: 1.0,
            global: &total.global_displacements,
            nodal,
            reactions: &total.reactions,
            diaphragms: &total.diaphragms,
            ties: total.ties.clone(),
            cuts,
        };
        let members: Vec<_> = members
            .iter()
            .map(|m| {
                let reference = (state.reference, m.reference);
                (&m.member, Some(reference))
            })
            .collect();
        recovered.results(system, &members, surfaces, Some(state.reference), check)
    }

    /// Filters by ids and fields. `None` selects all; `Some(&[])`, none.
    /// Retains original order and does not duplicate repeatedly requested entities/fields.
    /// ENG-E-0003 if a requested node or member is not in this result.
    /// Fields that do not apply to a block add no values to that block.
    /// Walls and slabs are not part of the query: read [`Self::surfaces`].
    pub fn query(
        &self,
        nodes: Option<&[NodeId]>,
        members: Option<&[MemberId]>,
        fields: Option<&[Field]>,
    ) -> EResult<QueryResults> {
        if let Some(ids) = nodes {
            for &id in ids {
                if !self.nodes.iter().any(|n| n.id == id) {
                    let mut e = error("ENG-E-0003", "Missing node in query.");
                    e.entities.push(EntityRef::Node(id));
                    return Err(e);
                }
            }
        }
        if let Some(ids) = members {
            for &id in ids {
                if !self.members.iter().any(|m| m.id == id) {
                    return Err(with_member(
                        error("ENG-E-0003", "Missing member in query."),
                        id,
                    ));
                }
            }
        }
        let selected = |f| fields.is_none_or(|fs| fs.contains(&f));
        let local: Vec<_> = FORCE_FIELDS
            .iter()
            .enumerate()
            .filter(|(_, f)| selected(**f))
            .collect();
        Ok(QueryResults {
            case: self.case.clone(),
            factor: self.factor,
            nodes: self
                .nodes
                .iter()
                .filter(|n| nodes.is_none_or(|ids| ids.contains(&n.id)))
                .map(|n| QueriedNode {
                    id: n.id,
                    displacements: selected(Field::Displacements).then_some(n.displacements),
                    reactions: selected(Field::Reactions).then_some(n.reactions),
                })
                .collect(),
            members: self
                .members
                .iter()
                .filter(|m| members.is_none_or(|ids| ids.contains(&m.id)))
                .map(|m| QueriedMember {
                    id: m.id,
                    end_forces_local: selected(Field::EndForcesLocal)
                        .then(|| m.end_forces_local.clone()),
                    stations: if local.is_empty() {
                        vec![]
                    } else {
                        m.stations
                            .iter()
                            .map(|s| QueriedStation {
                                position: s.position,
                                values: local
                                    .iter()
                                    .map(|&(i, &field)| FieldValue {
                                        field,
                                        value: s.forces_local[i],
                                    })
                                    .collect(),
                            })
                            .collect()
                    },
                    extremes: m
                        .extremes
                        .iter()
                        .filter(|e| selected(e.field))
                        .cloned()
                        .collect(),
                })
                .collect(),
        })
    }
}

/// Displacements and loads of the state whose axial force forms Kg: global and per member.
type Reference<'a> = (&'a [Real], &'a [MemberLoad]);

/// Solved global state, with what its nodal equilibrium needs.
struct Recovered<'a> {
    case: &'a CaseRef,
    factor: Real,
    global: &'a [Real],
    nodal: Vec<Real>,
    reactions: &'a [Reaction],
    diaphragms: &'a [DiaphragmForces],
    /// With rigid links, all that ties the nodes; the floors are then among them.
    ties: Option<TieForces>,
    cuts: &'a Cuts,
}

impl Recovered<'_> {
    fn results<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        members: &[(&MemberRecovery<'_>, Option<Reference<'_>>)],
        surfaces: &[SurfaceRecovery<'_>],
        surface_reference: Option<&[Real]>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<CaseResults> {
        let map = system.dof_map();
        let mut balance = NodalBalance::new(map.len());
        for (i, &value) in self.nodal.iter().enumerate() {
            balance.add(i, value)?;
        }
        for r in self.reactions {
            balance.add(map.global_index(r.node, r.dof)?.0 as usize, r.value)?;
        }
        if let Some(ties) = &self.ties {
            for (i, &value) in ties.actions.iter().enumerate() {
                balance.add(i, value)?;
            }
        }
        let floors = if self.ties.is_none() {
            self.diaphragms
        } else {
            &[]
        };
        for diaphragm in floors {
            for action in std::iter::once(&diaphragm.master).chain(&diaphragm.slaves) {
                for (dof, value) in [
                    engine_core::Dof::Ux,
                    engine_core::Dof::Uy,
                    engine_core::Dof::Rz,
                ]
                .into_iter()
                .zip(action.values)
                {
                    balance.add(map.global_index(action.node, dof)?.0 as usize, value)?;
                }
            }
        }
        let mut nodes = BTreeMap::new();
        for (i, &value) in self.global.iter().enumerate() {
            check()?;
            let index =
                u32::try_from(i).map_err(|_| error("ENG-E-0010", "Global index exceeds u32."))?;
            let (id, dof) = map.label(DofIndex(index))?;
            let node = nodes.entry(id).or_insert(NodeResult {
                id,
                displacements: [0.0; 6],
                prescribed_displacements: [None; 6],
                reactions: [0.0; 6],
            });
            node.displacements[dof.index()] = value;
            node.prescribed_displacements[dof.index()] =
                system.constraints().prescribed_values()[i];
        }
        for r in self.reactions {
            let node = nodes
                .get_mut(&r.node)
                .ok_or_else(|| error("ENG-E-0012", "Reaction has no node."))?;
            node.reactions[r.dof.index()] = r.value;
        }
        let found = self
            .cuts
            .start(|id| nodes.get(&id).map(|n| n.displacements))?;
        let mut cuts = (self.cuts, found);
        if let Some(ties) = &self.ties {
            self.cuts.add_links(&mut cuts.1, map, &ties.links)?;
        }
        let mut recovered = BTreeMap::new();
        for &(member, reference) in members {
            check()?;
            if recovered.contains_key(&member.id) {
                return Err(with_member(
                    error("ENG-E-0002", "Duplicate member."),
                    member.id,
                ));
            }
            let result = recover_member(
                member,
                map,
                self.global,
                self.factor,
                reference,
                &mut balance,
                &mut cuts,
            )
            .map_err(|e| with_member(e, member.id))?;
            recovered.insert(member.id, result);
        }
        let mut recovered_surfaces = BTreeMap::new();
        for surface in surfaces {
            check()?;
            if recovered.contains_key(&surface.id) || recovered_surfaces.contains_key(&surface.id) {
                return Err(with_member(
                    error("ENG-E-0002", "Duplicate member."),
                    surface.id,
                ));
            }
            let result = recover_surface(
                surface,
                map,
                self.global,
                self.factor,
                surface_reference,
                &mut balance,
                &mut cuts,
            )
            .map_err(|e| with_member(e, surface.id))?;
            recovered_surfaces.insert(surface.id, result);
        }
        let elements: Vec<_> = members
            .iter()
            .map(|(m, _)| (m.id, m.nodes, m.element.dofs_per_node()))
            .chain(
                surfaces
                    .iter()
                    .map(|s| (s.id, s.nodes, s.element.dofs_per_node())),
            )
            .collect();
        balance.verify(map, self.case, &elements)?;
        let mut surfaces: Vec<_> = recovered_surfaces.into_values().collect();
        self.cuts.edges.correct(&mut surfaces)?;
        Ok(CaseResults {
            case: self.case.clone(),
            factor: self.factor,
            nodes: nodes.into_values().collect(),
            members: recovered.into_values().collect(),
            surfaces,
            stories: cuts.1.stories,
            strips: cuts.1.strips,
            beds: cuts.1.beds,
        })
    }
}

/// Cuts and what the elements recovered so far carry across them.
type Reading<'a> = (&'a Cuts, CutResults);

/// Resultants of a surface element, and its terms of the nodal balance.
fn recover_surface(
    s: &SurfaceRecovery<'_>,
    map: &engine_assembly::DofMap,
    global: &[Real],
    factor: Real,
    reference: Option<&[Real]>,
    balance: &mut NodalBalance,
    (cuts, read): &mut Reading<'_>,
) -> EResult<SurfaceResult> {
    size(s.nodes.len(), s.element.n_nodes())?;
    let mut coords: Vec<[Real; 3]> = Vec::new();
    let mut u = Vec::new();
    let mut u_ref = Vec::new();
    for &node in s.nodes {
        let point = map.coordinates(node)?;
        for other in &coords {
            let d: [Real; 3] = std::array::from_fn(|i| point[i] - other[i]);
            balance.length = balance
                .length
                .max(math::hypot(math::hypot(d[0], d[1]), d[2]));
        }
        coords.push(point);
        for &dof in s.element.dofs_per_node() {
            let index = map.global_index(node, dof)?.0 as usize;
            u.push(global[index]);
            if let Some(reference) = reference {
                u_ref.push(reference[index]);
            }
        }
    }
    let ctx = ElementCtx {
        dim: Dim::D3,
        coords: &coords,
        params: &ElementParams::default(),
    };
    let loads = s
        .loads
        .iter()
        .map(|load| load.scaled(factor))
        .collect::<EResult<Vec<_>>>()?;
    let points = s.element.recover_loaded_surface(&ctx, &u, &loads)?;
    let mut internal = s.element.respond(&ctx, &u, &[])?.internal_force;
    if reference.is_some() {
        let kg = s
            .element
            .loaded_geometric_stiffness(&ctx, &u_ref, &[], s.reference)?
            .ok_or_else(no_geometric)?;
        add_product(&mut internal, &kg, &u)?;
    }
    let vectors = loads
        .iter()
        .map(|load| s.element.load_vector(&ctx, load))
        .collect::<EResult<Vec<_>>>()?;
    let dofs = s.element.dofs_per_node();
    balance.add_element(map, s.nodes, dofs, &internal, &vectors)?;
    cuts.add(read, s.id, dofs, &internal, &vectors)?;
    if cuts.splits(s.id) {
        let normal = s.element.axes(&ctx)?[2];
        cuts.add_loads(read, s.id, &coords, normal, &loads)?;
    }
    Ok(SurfaceResult { id: s.id, points })
}

fn recover_member(
    m: &MemberRecovery<'_>,
    map: &engine_assembly::DofMap,
    global: &[Real],
    factor: Real,
    reference: Option<Reference<'_>>,
    balance: &mut NodalBalance,
    (cuts, read): &mut Reading<'_>,
) -> EResult<MemberResult> {
    size(m.nodes.len(), m.element.n_nodes())?;
    size(m.committed.len(), m.element.state_len())?;
    finite(m.committed)?;
    if m.nodes.is_empty() || m.element.dofs_per_node().is_empty() {
        return Err(error("ENG-E-0010", "Member has no nodes or DOFs."));
    }
    let mut coords = Vec::new();
    let mut u = Vec::new();
    let mut u_ref = Vec::new();
    let mut seen = BTreeSet::new();
    for &node in m.nodes {
        coords.push(map.coordinates(node)?);
        for &dof in m.element.dofs_per_node() {
            let index = map.global_index(node, dof)?;
            if !seen.insert(index) {
                return Err(error(
                    "ENG-E-0002",
                    "Duplicate connectivity or element DOF.",
                ));
            }
            let value = global
                .get(index.0 as usize)
                .ok_or_else(|| error("ENG-E-0010", "Element DOF is outside the global vector."))?;
            u.push(*value);
            if let Some((global, _)) = reference {
                u_ref.push(global[index.0 as usize]);
            }
        }
    }
    let reference = reference.map(|(_, loads)| (u_ref.as_slice(), loads));
    let ctx = ElementCtx {
        dim: m.dim,
        coords: &coords,
        params: m.params,
    };
    let span = m.element.span(&ctx)?;
    if let [a, b] = span.as_slice() {
        let length = math::hypot(math::hypot(b[0] - a[0], b[1] - a[1]), b[2] - a[2]);
        finite(&[length])?;
        balance.length = balance.length.max(length);
    }
    let loads = m
        .loads
        .iter()
        .map(|load| load.scaled(factor))
        .collect::<EResult<Vec<_>>>()?;
    let mut stations = m.stations.unwrap_or(&DEFAULT_STATIONS).to_vec();
    finite(&stations)?;
    if stations.iter().any(|s| !(0.0..=1.0).contains(s)) {
        return Err(error("ENG-E-0010", "Station is outside [0,1]."));
    }
    stations.extend([0.0, 1.0]);
    // The closed form of a plane beam under uniform loads.
    let closed = reference.is_none()
        && m.element.kind() == "frame2d.euler_elastic"
        && loads.iter().all(|load| {
            matches!(
                load,
                MemberLoad::Uniform { .. } | MemberLoad::InitialStrain { .. }
            )
        });
    if !closed {
        stations.extend(match reference {
            None => critical_stations(m.element, &ctx, &u, m.committed, &loads)?,
            Some(_) => turning_stations(m.element, &ctx, &loads, |samples| {
                second_order_output(m, &ctx, &u, &loads, reference, samples)
            })?,
        });
    }
    sort_stations(&mut stations);
    let (mut output, _) = second_order_output(m, &ctx, &u, &loads, reference, &stations)?;
    if closed {
        let first = output
            .stations
            .first()
            .ok_or_else(|| error("ENG-E-0012", "Recovery has no ends."))?;
        let v_i = first.forces_local[1];
        let [a, b] = span.as_slice() else {
            return Err(error("ENG-E-0012", "Frame2d must have two nodes."));
        };
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let length = math::hypot(dx, dy);
        finite(&[dx, dy, length])?;
        if length <= 0.0 {
            return Err(error("ENG-E-0005", "Zero-length member."));
        }
        let mut qy = 0.0;
        let mut mz = 0.0;
        for load in &loads {
            // An initial strain applies no force along the member.
            let MemberLoad::Uniform {
                force_per_length: force,
                moment_per_length: moment,
            } = load
            else {
                continue;
            };
            qy += -(dy / length) * force[0] + (dx / length) * force[1];
            mz += moment[2];
            finite(&[qy, mz])?;
        }
        if qy != 0.0 {
            // V(x)=Vi−qy*x. M′=−V−mz: with mz=0 the two roots coincide.
            let denominator = qy * length;
            finite(&[denominator, v_i + mz])?;
            if denominator == 0.0 {
                return Err(error("ENG-E-0010", "Transverse load per length underflow."));
            }
            for numerator in [v_i, v_i + mz] {
                // Checking the interior before dividing avoids overflow of an exterior root.
                if (denominator > 0.0 && numerator > 0.0 && numerator < denominator)
                    || (denominator < 0.0 && numerator < 0.0 && numerator > denominator)
                {
                    let position = numerator / denominator;
                    finite(&[position])?;
                    if position > 0.0 && position < 1.0 {
                        stations.push(position);
                    }
                }
            }
            sort_stations(&mut stations);
            output = recover_output(m, &ctx, &u, &loads, &stations)?;
        }
    }
    let stations: Vec<_> = output
        .stations
        .into_iter()
        .map(|s| StationResult {
            position: canonical_station(s.position),
            forces_local: s.forces_local,
        })
        .collect();
    let mut internal = m.element.respond(&ctx, &u, m.committed)?.internal_force;
    output_size(internal.len(), u.len())?;
    if let Some((u_ref, loads)) = reference {
        // From the matrix that was assembled, not from the recovered actions: the balance
        // compares both.
        let kg = m
            .element
            .loaded_geometric_stiffness(&ctx, u_ref, m.committed, loads)?
            .ok_or_else(no_geometric)?;
        add_product(&mut internal, &kg, &u)?;
    }
    finite(&internal)?;
    let mut global_loads = Vec::new();
    for load in &loads {
        let values = m.element.load_vector(&ctx, load)?;
        output_size(values.len(), u.len())?;
        finite(&values)?;
        global_loads.push(values);
    }
    let dofs = m.element.dofs_per_node();
    balance.add_element(map, m.nodes, dofs, &internal, &global_loads)?;
    if cuts.crosses(m.id) {
        // For the balance they are nodal loads of the model.
        global_loads.extend(m.element.initial_loads(&ctx)?);
        cuts.add(read, m.id, dofs, &internal, &global_loads)?;
        if cuts.splits(m.id) {
            cuts.add_loads(read, m.id, &span, [0.0; 3], &loads)?;
        }
    }
    Ok(MemberResult {
        id: m.id,
        end_forces_local: output.end_forces_local,
        extremes: station_extremes(&stations)?,
        stations,
    })
}

/// Forces `[N, Vy, Vz, T, My, Mz]` of a member at some places, x/L, from the displacements of
/// every global DOF, without the places that a case adds by itself. [`MemberRecovery::stations`]
/// is not read.
/// ENG-E-0010 for a place outside `[0, 1]`; propagates element errors.
pub fn recover_at(
    m: &MemberRecovery<'_>,
    map: &engine_assembly::DofMap,
    global: &[Real],
    places: &[Real],
) -> EResult<Vec<[Real; 6]>> {
    if places.iter().any(|s| !(0.0..=1.0).contains(s)) {
        return Err(error("ENG-E-0010", "Station is outside [0,1]."));
    }
    size(global.len(), map.len())?;
    let mut coords = Vec::with_capacity(m.nodes.len());
    let mut u = Vec::with_capacity(m.nodes.len() * m.element.dofs_per_node().len());
    for &node in m.nodes {
        coords.push(map.coordinates(node)?);
        for &dof in m.element.dofs_per_node() {
            u.push(global[map.global_index(node, dof)?.0 as usize]);
        }
    }
    let ctx = ElementCtx {
        dim: m.dim,
        coords: &coords,
        params: m.params,
    };
    let output = recover_output(m, &ctx, &u, m.loads, places)?;
    Ok(output.stations.iter().map(|s| s.forces_local).collect())
}

/// Adds to every member of a combination the stations where its own diagrams turn.
///
/// The extrema of a sum are not at those of its terms. `results` holds the combined
/// displacements; `members` the same elements with the loads of all the terms, each
/// one already multiplied by its factor. Existing stations keep their values, and the
/// extrema are taken again over all of them.
/// ENG-E-0010 if the members do not match the results; propagates element errors.
pub fn add_critical_stations(
    results: &mut CaseResults,
    map: &engine_assembly::DofMap,
    members: &[MemberRecovery<'_>],
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<()> {
    let nodes: BTreeMap<_, _> = results.nodes.iter().map(|n| (n.id, n)).collect();
    let loaded: BTreeMap<_, _> = members
        .iter()
        .filter(|m| !m.loads.is_empty())
        .map(|m| (m.id, m))
        .collect();
    for result in &mut results.members {
        check()?;
        let Some(m) = loaded.get(&result.id) else {
            continue;
        };
        let mut coords = Vec::new();
        let mut u = Vec::new();
        for node in m.nodes {
            coords.push(map.coordinates(*node)?);
            let node = nodes
                .get(node)
                .ok_or_else(|| error("ENG-E-0010", "Combined results lack a member node."))?;
            u.extend(
                m.element
                    .dofs_per_node()
                    .iter()
                    .map(|dof| node.displacements[dof.index()]),
            );
        }
        let ctx = ElementCtx {
            dim: m.dim,
            coords: &coords,
            params: m.params,
        };
        let mut added = critical_stations(m.element, &ctx, &u, m.committed, m.loads)?;
        added.retain(|p| result.stations.iter().all(|s| s.position != *p));
        if added.is_empty() {
            continue;
        }
        let output = recover_output(m, &ctx, &u, m.loads, &added)?;
        result
            .stations
            .extend(output.stations.into_iter().map(|s| StationResult {
                position: s.position,
                forces_local: s.forces_local,
            }));
        result
            .stations
            .sort_by(|a, b| a.position.total_cmp(&b.position));
        result.extremes = station_extremes(&result.stations)?;
    }
    Ok(())
}

// Scale per DOF: retains the terms before canceling f_int − f_carga, to allow
// rounding at ends with zero moment. `length` is the longest member: it relates
// forces and moments when comparing a residual with the whole case.
struct NodalBalance {
    residual: Vec<Real>,
    scale: Vec<Real>,
    length: Real,
}

impl NodalBalance {
    fn new(size: usize) -> Self {
        Self {
            residual: vec![0.0; size],
            scale: vec![0.0; size],
            length: 0.0,
        }
    }

    fn add(&mut self, index: usize, value: Real) -> EResult<()> {
        self.residual[index] += value;
        self.scale[index] += value.abs();
        finite(&[self.residual[index], self.scale[index]])
    }

    /// Subtracts the end actions of an element and adds its loads.
    fn add_element(
        &mut self,
        map: &engine_assembly::DofMap,
        nodes: &[NodeId],
        dofs: &[engine_core::Dof],
        internal: &[Real],
        loads: &[Vec<Real>],
    ) -> EResult<()> {
        let labels = nodes
            .iter()
            .flat_map(|node| dofs.iter().map(move |dof| (node, dof)));
        for (i, (&node, &dof)) in labels.enumerate() {
            let index = map.global_index(node, dof)?.0 as usize;
            self.add(index, -internal[i])?;
            for load in loads {
                self.add(index, load[i])?;
            }
        }
        Ok(())
    }

    fn verify(
        &self,
        map: &engine_assembly::DofMap,
        case: &CaseRef,
        elements: &[(MemberId, &[NodeId], &[engine_core::Dof])],
    ) -> EResult<()> {
        let mut force: Real = 0.0;
        let mut moment: Real = 0.0;
        let mut labels = Vec::with_capacity(self.scale.len());
        for (i, &scale) in self.scale.iter().enumerate() {
            let index = DofIndex(
                u32::try_from(i).map_err(|_| error("ENG-E-0010", "Global index exceeds u32."))?,
            );
            let (node, dof) = map.label(index)?;
            let largest = if dof.index() < 3 {
                &mut force
            } else {
                &mut moment
            };
            *largest = largest.max(scale);
            labels.push((index, node, dof));
        }
        // End forces come from k·u, so their rounding follows the forces of the whole
        // case and not those of the node: a tower has nodes with almost no moment.
        // Without a length (springs alone) forces and moments stay separate.
        if self.length > 0.0 {
            (force, moment) = (
                force.max(moment / self.length),
                moment.max(force * self.length),
            );
        }
        for ((&residual, &scale), (index, node, dof)) in
            self.residual.iter().zip(&self.scale).zip(labels)
        {
            let case_scale = if dof.index() < 3 { force } else { moment };
            let relative = residual.abs() / scale.max(case_scale).max(1.0);
            if relative > 1e-9 {
                let mut e = error(
                    "ENG-E-0010",
                    &format!(
                        "Inconsistent recovery at node {} / {dof:?}: relative residual {relative:e} > 1e-9.",
                        node.0
                    ),
                );
                e.entities.extend([
                    EntityRef::Case(case.0.clone()),
                    EntityRef::Node(node),
                    EntityRef::Dof(index),
                ]);
                for (id, nodes, dofs) in elements {
                    if nodes.contains(&node) && dofs.contains(&dof) {
                        e.entities.push(EntityRef::Member(*id));
                    }
                }
                return Err(e);
            }
        }
        Ok(())
    }
}

/// Algebraic extrema of the stations, retaining the first on ties.
pub(crate) fn station_extremes(stations: &[StationResult]) -> EResult<Vec<FieldExtremes>> {
    let first = stations
        .first()
        .ok_or_else(|| error("ENG-E-0010", "Member has no stations."))?;
    Ok(FORCE_FIELDS
        .iter()
        .enumerate()
        .map(|(i, &field)| {
            let start = Extreme {
                value: first.forces_local[i],
                at_station: first.position,
            };
            let mut max = start;
            let mut min = start;
            for s in stations {
                let candidate = Extreme {
                    value: s.forces_local[i],
                    at_station: s.position,
                };
                if candidate.value > max.value {
                    max = candidate;
                }
                if candidate.value < min.value {
                    min = candidate;
                }
            }
            FieldExtremes { field, max, min }
        })
        .collect())
}

fn recover_output(
    m: &MemberRecovery<'_>,
    ctx: &ElementCtx<'_>,
    u: &[Real],
    loads: &[MemberLoad],
    stations: &[Real],
) -> EResult<ElementOutput> {
    let output = m.element.recover(ctx, u, m.committed, loads, stations)?;
    if output.end_forces_local.len() != end_actions(m.element)
        || output.stations.len() != stations.len()
    {
        return Err(error("ENG-E-0012", "Inconsistent element recovery size."));
    }
    finite(&output.end_forces_local)?;
    for (s, &position) in output.stations.iter().zip(stations) {
        finite(&[s.position])?;
        finite(&s.forces_local)?;
        if s.position != position {
            return Err(error(
                "ENG-E-0012",
                "Recovered station differs from the requested station.",
            ));
        }
    }
    Ok(output)
}

/// Length of the end actions: the joints inside a member have none.
fn end_actions(element: &dyn Element) -> usize {
    (element.n_nodes() - element.joints().len()) * element.dofs_per_node().len()
}

/// `force += matrix u`.
fn add_product(force: &mut [Real], matrix: &DMat, u: &[Real]) -> EResult<()> {
    output_size(matrix.values().len(), u.len() * u.len())?;
    for (force, row) in force.iter_mut().zip(matrix.values().chunks_exact(u.len())) {
        *force += row.iter().zip(u).map(|(k, u)| k * u).sum::<Real>();
    }
    finite(force)
}

fn no_geometric() -> EngineError {
    error("ENG-E-0013", "Element does not recover its Kg.")
}

/// [`recover_output`] plus what Kg adds, and the `[N v′, N w′]` of each station.
fn second_order_output(
    m: &MemberRecovery<'_>,
    ctx: &ElementCtx<'_>,
    u: &[Real],
    loads: &[MemberLoad],
    reference: Option<Reference<'_>>,
    stations: &[Real],
) -> EResult<Sampled> {
    let mut output = recover_output(m, ctx, u, loads, stations)?;
    let Some(reference) = reference else {
        return Ok((output, vec![[0.0; 2]; stations.len()]));
    };
    let geometric = m
        .element
        .geometric_recover(ctx, reference, u, m.committed, stations)?
        .ok_or_else(no_geometric)?;
    let added = geometric.added;
    output_size(added.end_forces_local.len(), end_actions(m.element))?;
    output_size(added.stations.len(), stations.len())?;
    output_size(geometric.inclined_axial.len(), stations.len())?;
    for (sum, value) in output
        .end_forces_local
        .iter_mut()
        .zip(added.end_forces_local)
    {
        *sum += value;
    }
    for (sum, value) in output.stations.iter_mut().zip(added.stations) {
        for (sum, value) in sum.forces_local.iter_mut().zip(value.forces_local) {
            *sum += value;
        }
        finite(&sum.forces_local)?;
    }
    finite(&output.end_forces_local)?;
    finite(geometric.inclined_axial.as_flattened())?;
    Ok((output, geometric.inclined_axial))
}

/// Stations where a diagram can jump or turn under the span loads.
///
/// Empty without loads or with initial strains only. Otherwise: the ends, the
/// sections where a load starts, ends, or acts, and the interior extrema of N, V and M.
/// A point load adds two sections: its own, with the values before the jump, and the
/// next `f64`, with the values after it. Between loads N and V are quadratic in x and
/// M′ is V plus a constant, so three samples per interval locate every extremum;
/// on an elastic foundation that is an approximation of the location only.
pub fn critical_stations(
    element: &dyn Element,
    ctx: &ElementCtx<'_>,
    u: &[Real],
    committed: &[Real],
    loads: &[MemberLoad],
) -> EResult<Vec<Real>> {
    if loads
        .iter()
        .all(|load| matches!(load, MemberLoad::InitialStrain { .. }))
    {
        return Ok(vec![]);
    }
    turning_stations(element, ctx, loads, |samples| {
        let output = element.recover(ctx, u, committed, loads, samples)?;
        output_size(output.stations.len(), samples.len())?;
        Ok((output, vec![[0.0; 2]; samples.len()]))
    })
}

/// Recovery at some stations and the `[N v′, N w′]` of each one.
pub(crate) type Sampled = (ElementOutput, Vec<[Real; 2]>);

/// Body of [`critical_stations`] for any recovery. The moment turns where the shear
/// normal to the deflected axis vanishes: the transverse force minus N v′.
pub(crate) fn turning_stations(
    element: &dyn Element,
    ctx: &ElementCtx<'_>,
    loads: &[MemberLoad],
    recover: impl Fn(&[Real]) -> EResult<Sampled>,
) -> EResult<Vec<Real>> {
    // The deflection that the axial force acts on changes its expression at the joints.
    let mut breaks = element.joints();
    for load in loads {
        match *load.on_axis().0 {
            MemberLoad::Uniform { .. }
            | MemberLoad::Eccentric { .. }
            | MemberLoad::Weight { .. }
            | MemberLoad::InitialStrain { .. }
            | MemberLoad::Surface { .. }
            | MemberLoad::Pressure { .. }
            | MemberLoad::SurfaceNodal { .. }
            | MemberLoad::SurfaceStrain { .. } => {}
            MemberLoad::Trapezoidal { start, end, .. } => breaks.extend([start, end]),
            // Next f64: a point load is strictly inside, so its position is positive.
            MemberLoad::Point { position, .. } => {
                breaks.extend([position, Real::from_bits(position.to_bits() + 1)]);
            }
        }
    }
    let span = element.span(ctx)?;
    let [a, b] = span.as_slice() else {
        return Ok(vec![]);
    };
    let length = math::hypot(math::hypot(b[0] - a[0], b[1] - a[1]), b[2] - a[2]);
    if length == 0.0 {
        // A spring between coincident nodes: constant actions.
        return Ok(vec![]);
    }
    breaks.extend([0.0, 1.0]);
    finite(&breaks)?;
    sort_stations(&mut breaks);
    let samples: Vec<_> = breaks
        .windows(2)
        .flat_map(|w| [w[0], w[0] + (w[1] - w[0]) / 2.0, w[1]])
        .collect();
    let (output, inclined) = recover(&samples)?;
    let largest = |fields: [usize; 3]| {
        output
            .stations
            .iter()
            .flat_map(|s| fields.map(|i| s.forces_local[i].abs()))
            .fold(0.0_f64, Real::max)
    };
    let scale = largest([0, 1, 2]).max(largest([3, 4, 5]) / length);
    let mut found = breaks.clone();
    for (part, inclined) in output
        .stations
        .chunks_exact(3)
        .zip(inclined.chunks_exact(3))
    {
        let (start, width) = (part[0].position, part[2].position - part[0].position);
        if part[1].position <= start || part[1].position >= part[2].position {
            continue;
        }
        // Moment paired with each force: Mz′ = −Vy − mz, My′ = Vz − my.
        for (force, moment) in [(0, None), (1, Some((5, -1.0))), (2, Some((4, 1.0)))] {
            let transverse = [0, 1, 2].map(|i| part[i].forces_local[force]);
            let (c, b) = parabola(transverse, scale);
            let mut roots = Vec::new();
            if c != 0.0 {
                roots.push(-b / (2.0 * c));
            }
            if let Some((moment, sign)) = moment {
                let [v0, vm, v1] = [0, 1, 2].map(|i| transverse[i] - inclined[i][force - 1]);
                let (c, b) = parabola([v0, vm, v1], scale);
                roots.extend(quadratic_roots(c, b, v0));
                let rise = part[2].forces_local[moment] - part[0].forces_local[moment];
                let shift = sign * rise / (width * length) - (v0 + 4.0 * vm + v1) / 6.0;
                if shift.abs() > 1e-9 * scale {
                    roots.extend(quadratic_roots(c, b, v0 + shift));
                }
            }
            for t in roots {
                let position = start + t * width;
                // At a turning point 1e-9 of the span changes nothing: rounding must
                // not add a second station next to a default one.
                let position = DEFAULT_STATIONS
                    .into_iter()
                    .find(|s| (s - position).abs() < 1e-9)
                    .unwrap_or(position);
                if position > start && position < part[2].position {
                    found.push(position);
                }
            }
        }
    }
    sort_stations(&mut found);
    Ok(found)
}

/// `(c, b)` of `v0 + b t + c t²` through samples at t = 0, 1/2, 1.
fn parabola([v0, vm, v1]: [Real; 3], scale: Real) -> (Real, Real) {
    let c = 2.0 * (v0 - 2.0 * vm + v1);
    let b = v1 - v0 - c;
    // Rounding of the samples must not pass for curvature.
    (if c.abs() <= 1e-12 * scale { 0.0 } else { c }, b)
}

/// Real roots of `c t² + b t + a`, without canceling the small one.
fn quadratic_roots(c: Real, b: Real, a: Real) -> Vec<Real> {
    if c == 0.0 {
        return if b == 0.0 { vec![] } else { vec![-a / b] };
    }
    let square = b * b - 4.0 * a * c;
    if square < 0.0 {
        return vec![];
    }
    let q = -0.5 * (b + math::sqrt(square).copysign(b));
    if q == 0.0 {
        return vec![0.0];
    }
    vec![q / c, a / q]
}

fn sort_stations(stations: &mut Vec<Real>) {
    for position in stations.iter_mut() {
        *position = canonical_station(*position);
    }
    stations.sort_by(Real::total_cmp);
    stations.dedup_by(|a, b| *a == *b);
}

fn canonical_station(position: Real) -> Real {
    if position == 0.0 {
        0.0
    } else {
        position
    }
}

fn output_size(actual: usize, expected: usize) -> EResult<()> {
    if actual != expected {
        return Err(error("ENG-E-0012", "Inconsistent element output size."));
    }
    Ok(())
}

fn size(actual: usize, expected: usize) -> EResult<()> {
    if actual != expected {
        return Err(error("ENG-E-0010", "Incompatible size in postprocessing."));
    }
    Ok(())
}

fn error(code: &'static str, message: &str) -> EngineError {
    EngineError::new(code, message)
}

fn with_member(mut e: EngineError, id: MemberId) -> EngineError {
    e.entities.push(EntityRef::Member(id));
    e
}
