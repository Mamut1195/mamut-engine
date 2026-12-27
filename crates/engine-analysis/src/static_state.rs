//! Static response, such as factored gravity, that accompanies an earthquake.
//!
//! The analyses in time and by spectrum recover their own responses at the sections of a
//! [`StaticState`], so that both add value by value.

use crate::cuts::Cuts;
use crate::patterns::resultant;
use crate::results::{CaseResults, MemberRecovery, SurfaceRecovery};
use engine_assembly::LinearSystem;
use engine_contracts::CaseRef;
use engine_core::{EResult, EngineError, MemberId, Real};
use engine_linalg::LinAlgBackend;
use std::collections::BTreeMap;

/// Load cases that act together.
pub struct StaticLoads<'a> {
    /// Each case with its factor, without repeating any.
    pub terms: Vec<(CaseRef, Real)>,
    /// Every member with the loads of all the terms, already multiplied by their factors.
    pub members: Vec<MemberRecovery<'a>>,
    /// Every surface, with the same rule.
    pub surfaces: Vec<SurfaceRecovery<'a>>,
}

/// Response of the whole model to a [`StaticLoads`].
#[derive(Clone, Debug)]
pub struct StaticState {
    pub(crate) results: CaseResults,
    /// Force on the ground, global `[X, Y, Z]`.
    pub(crate) base: [Real; 3],
    sections: BTreeMap<MemberId, Vec<Real>>,
}

/// Free displacements and global forces, before reading any member.
struct Solved {
    free: Vec<Real>,
    nodal: Vec<Real>,
    force: Vec<Real>,
}

impl StaticState {
    /// Solves each of `loads` with one factorization.
    ///
    /// Loaded members are read at 17 sections besides the critical ones, because the ground
    /// motion moves the section of the greatest moment, and at their `stations`. All the
    /// states have the same sections. The system has no imposed displacements but those of
    /// [`LinearSystem::set_settlements`], which act with the factor of their case.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for a repeated case; otherwise those of the static solution and of
    /// [`CaseResults::recover`].
    pub fn solve_with_check<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        loads: &[StaticLoads<'_>],
        cuts: &Cuts,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<Self>> {
        let mut cases: Vec<(CaseRef, Real)> = Vec::new();
        for load in loads {
            for (i, (case, _)) in load.terms.iter().enumerate() {
                if load.terms[..i].iter().any(|(earlier, _)| earlier == case) {
                    return Err(EngineError::new(
                        "ENG-E-0010",
                        "Duplicate case in analysis.",
                    ));
                }
                if cases.iter().all(|(known, _)| known != case) {
                    cases.push((case.clone(), 1.0));
                }
            }
        }
        if cases.is_empty() {
            return Ok(Vec::new());
        }
        let units = system.solve_cases_with_check(&cases, check)?;
        let mut solved = Vec::with_capacity(loads.len());
        for load in loads {
            check()?;
            let size = system.dof_map().len();
            let mut sum = Solved {
                free: vec![0.0; system.constraints().free_dofs().len()],
                nodal: vec![0.0; size],
                force: vec![0.0; size],
            };
            for (case, factor) in &load.terms {
                let unit = cases.iter().zip(&units).find(|((c, _), _)| c == case);
                for (sum, value) in sum.free.iter_mut().zip(unit.into_iter().flat_map(|u| u.1)) {
                    *sum += factor * value;
                }
                add(&mut sum.nodal, &system.global_nodal_force(case, *factor)?);
                add(&mut sum.force, &system.global_force(case, *factor)?);
            }
            solved.push(sum);
        }
        let mut sections = BTreeMap::new();
        for load in loads {
            for m in load.members.iter().filter(|m| !m.loads.is_empty()) {
                let sixteenths = || (0..=16).map(|i| Real::from(i) / 16.0).collect::<Vec<_>>();
                let own: &mut Vec<Real> = sections.entry(m.id).or_insert_with(sixteenths);
                own.extend(m.stations.into_iter().flatten());
                own.sort_by(Real::total_cmp);
                own.dedup();
            }
        }
        let mut states = Vec::with_capacity(loads.len());
        for (load, solved) in loads.iter().zip(&solved) {
            system.settle(&load.terms)?;
            states.push(Self::read(system, load, solved, cuts, &sections, check)?);
        }
        // Every state adds its own critical sections: read again those that lack some.
        for member in states.iter().flat_map(|s| &s.results.members) {
            let known: &mut Vec<Real> = sections.entry(member.id).or_default();
            known.extend(member.stations.iter().map(|s| s.position));
            known.sort_by(Real::total_cmp);
            known.dedup();
        }
        for ((state, load), solved) in states.iter_mut().zip(loads).zip(&solved) {
            let complete = |m: &crate::results::MemberResult| {
                sections.get(&m.id).map(Vec::len) == Some(m.stations.len())
            };
            if !state.results.members.iter().all(complete) {
                system.settle(&load.terms)?;
                *state = Self::read(system, load, solved, cuts, &sections, check)?;
            }
            state.sections.clone_from(&sections);
        }
        system.settle(&[])?;
        Ok(states)
    }

    fn read<B: LinAlgBackend>(
        system: &LinearSystem<B>,
        load: &StaticLoads<'_>,
        solved: &Solved,
        cuts: &Cuts,
        sections: &BTreeMap<MemberId, Vec<Real>>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        let results = CaseResults::recover_force(
            CaseRef("static".into()),
            system,
            &solved.free,
            (&solved.nodal, &solved.force),
            &at_sections(sections, &load.members),
            &load.surfaces,
            cuts,
            check,
        )?;
        Ok(Self {
            results,
            base: resultant(system, &solved.force)?,
            sections: BTreeMap::new(),
        })
    }

    /// Nodes, members, surfaces, stories, strips, and ground under these loads alone.
    pub fn results(&self) -> &CaseResults {
        &self.results
    }

    /// Sections of every member.
    pub(crate) fn sections(&self) -> &BTreeMap<MemberId, Vec<Real>> {
        &self.sections
    }

    /// The same members, read at the sections of this state.
    pub fn at_sections<'a>(&'a self, members: &[MemberRecovery<'a>]) -> Vec<MemberRecovery<'a>> {
        at_sections(&self.sections, members)
    }
}

fn at_sections<'a>(
    sections: &'a BTreeMap<MemberId, Vec<Real>>,
    members: &[MemberRecovery<'a>],
) -> Vec<MemberRecovery<'a>> {
    members
        .iter()
        .map(|m| MemberRecovery {
            stations: sections.get(&m.id).map(Vec::as_slice).or(m.stations),
            ..*m
        })
        .collect()
}

fn add(sum: &mut [Real], values: &[Real]) {
    for (sum, value) in sum.iter_mut().zip(values) {
        *sum += value;
    }
}
