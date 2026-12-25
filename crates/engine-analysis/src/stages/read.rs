//! Results of a stage or combination, in the same form as those of a load case.
use super::hosts::END;
use super::parts::{product, Body, Fixed, Part};
use super::solve::{Outcome, PartState, StageState, Track};
use crate::cuts::{CutResults, Cuts};
use crate::finite;
use crate::results::{
    critical_stations, station_extremes, CaseResults, MemberResult, NodeResult, StationResult,
    SurfaceResult, DEFAULT_STATIONS,
};
use engine_contracts::{CaseRef, Element, MemberLoad};
use engine_core::{DofIndex, EResult, Real};
use engine_linalg::{DMat, LinAlgBackend, ReferenceBackend};
use std::collections::BTreeMap;

/// Inside the loads that a tendon puts at the very ends of a member.
const INSIDE: Real = 2.0 * END;

impl Outcome<'_> {
    /// Displacements and forces accumulated at the end of a stage. Only what exists then has
    /// results. `None` if there is no such stage.
    ///
    /// The forces of a member with a tendon are those of its own section, without the tendon:
    /// their sum balances the loads. Its end actions leave out the anchorages on that end.
    ///
    /// # Errors
    /// Those of the recovery of the elements.
    pub fn stage(&self, index: usize, cuts: &Cuts) -> EResult<Option<CaseResults>> {
        let Some(state) = self.stages.get(index) else {
            return Ok(None);
        };
        let id = &self.job.stages[index].id;
        self.read(id, state, &state.total, true, cuts).map(Some)
    }

    /// What changes in a stage, with the time since the one before. A part that has gone is
    /// not in it.
    ///
    /// # Errors
    /// Those of [`Self::stage`].
    pub fn change(&self, index: usize, cuts: &Cuts) -> EResult<Option<CaseResults>> {
        let Some(state) = self.stages.get(index) else {
            return Ok(None);
        };
        let mut change = state.total.clone();
        let mut held = StageState {
            total: change.clone(),
            prestress: None,
            arrived: vec![],
            equilibrium: state.equilibrium.clone(),
            reactions: state.reactions.clone(),
            held: state.held.clone(),
        };
        if let Some(before) = index.checked_sub(1).and_then(|i| self.stages.get(i)) {
            let mut earlier = before.total.clone();
            for (part, now) in earlier.parts.iter_mut().zip(&change.parts) {
                if now.is_none() {
                    *part = None;
                }
            }
            change.add(&earlier, -1.0)?;
            for r in &mut held.reactions {
                let same =
                    |old: &&engine_assembly::Reaction| old.node == r.node && old.dof == r.dof;
                r.value -= before
                    .reactions
                    .iter()
                    .find(same)
                    .map_or(0.0, |old| old.value);
            }
        }
        let id = &self.job.stages[index].id;
        self.read(id, &held, &change, true, cuts).map(Some)
    }

    /// Results of the combinations given to [`super::run`], in their order.
    ///
    /// # Errors
    /// Those of [`Self::stage`].
    pub fn combinations(
        &self,
        combinations: &[super::Combination],
        cuts: &Cuts,
    ) -> EResult<Vec<CaseResults>> {
        let each = self.combined.iter().zip(combinations);
        each.map(|(state, c)| self.read(&c.id, state, &state.total, c.primary, cuts))
            .collect()
    }

    fn read(
        &self,
        name: &str,
        state: &StageState,
        track: &Track,
        primary: bool,
        cuts: &Cuts,
    ) -> EResult<CaseResults> {
        let map = &self.constant.map;
        let mut nodes = BTreeMap::new();
        for (i, &value) in track.u.iter().enumerate() {
            let (id, dof) = map.label(DofIndex(i as u32))?;
            let node = nodes.entry(id).or_insert(NodeResult {
                id,
                displacements: [0.0; 6],
                prescribed_displacements: [None; 6],
                reactions: [0.0; 6],
            });
            node.displacements[dof.index()] = value;
            if state.held[i] {
                node.prescribed_displacements[dof.index()] = Some(value);
            }
        }
        for r in &state.reactions {
            if let Some(node) = nodes.get_mut(&r.node) {
                node.reactions[r.dof.index()] = r.value;
            }
        }
        let mut found: CutResults = cuts.start(|id| nodes.get(&id).map(|n| n.displacements))?;
        let (mut members, mut surfaces) = (BTreeMap::new(), BTreeMap::new());
        let mut pushed: Vec<Vec<MemberLoad>> = vec![vec![]; self.job.parts.len()];
        for (placed, forces) in self.constant.placed.iter().zip(&track.tendons) {
            for (segment, force) in placed.iter().zip(forces.iter().flatten()) {
                for load in &segment.loads {
                    pushed[segment.part].push(load.scaled(*force)?);
                }
            }
        }
        for (p, state) in track.parts.iter().enumerate() {
            let Some(state) = state else { continue };
            let (part, fixed) = (&self.job.parts[p], &self.constant.fixed[p]);
            let mut read = || -> EResult<()> {
                match part.body {
                    Body::Member(e) => {
                        let result = member(part, e, fixed, state, &pushed[p], primary)?;
                        members.insert(part.id, result);
                    }
                    Body::Surface(e) => {
                        let mut loads = state.loads.clone();
                        loads.extend(part.strain_load(&state.strain));
                        let points =
                            e.recover_loaded_surface(&part.ctx(&fixed.coords), &state.w, &loads)?;
                        surfaces.insert(
                            part.id,
                            SurfaceResult {
                                id: part.id,
                                points,
                            },
                        );
                    }
                }
                let mut internal = product(&fixed.stiffness, &state.w);
                let ctx = part.ctx(&fixed.coords);
                if let Some(load) = part.strain_load(&state.strain) {
                    for (f, v) in internal.iter_mut().zip(part.body.load_vector(&ctx, &load)?) {
                        *f -= v;
                    }
                }
                let mut loads = vec![state.nodal.clone()];
                if !primary {
                    // The tendon and what it does to the section balance across a cut.
                    for load in &pushed[p] {
                        loads.push(part.body.load_vector(&ctx, load)?);
                    }
                }
                cuts.add(&mut found, part.id, part.body.dofs(), &internal, &loads)
            };
            read().map_err(|e| part.named(e))?;
        }
        Ok(CaseResults {
            case: CaseRef(name.into()),
            factor: 1.0,
            nodes: nodes.into_values().collect(),
            members: members.into_values().collect(),
            surfaces: surfaces.into_values().collect(),
            stories: found.stories,
            strips: found.strips,
            beds: found.beds,
        })
    }
}

fn member(
    part: &Part<'_>,
    element: &dyn Element,
    fixed: &Fixed,
    state: &PartState,
    pushed: &[MemberLoad],
    primary: bool,
) -> EResult<MemberResult> {
    let ctx = part.ctx(&fixed.coords);
    let mut loads = state.loads.clone();
    loads.extend(part.strain_load(&state.strain));
    let mut places = DEFAULT_STATIONS.to_vec();
    places.extend(critical_stations(element, &ctx, &state.w, &[], &loads)?);
    for load in pushed {
        if let MemberLoad::Point { position, .. } = load {
            if (INSIDE..=1.0 - INSIDE).contains(position) {
                places.push(*position);
            }
        }
    }
    places.sort_by(Real::total_cmp);
    // Two chords meet at positions that rounding makes different.
    places.dedup_by(|b, a| *b == *a || (*b - *a < 1e-9 && !pushed.is_empty()));
    let inner = |s: Real| {
        if pushed.is_empty() {
            s
        } else {
            s.clamp(INSIDE, 1.0 - INSIDE)
        }
    };
    let asked: Vec<_> = places.iter().map(|s| inner(*s)).collect();
    loads.extend(pushed.iter().cloned());
    let output = element.recover(&ctx, &state.w, &[], &loads, &asked)?;
    finite(&output.end_forces_local)?;
    let mut stations: Vec<_> = places
        .iter()
        .zip(output.stations)
        .map(|(&position, s)| StationResult {
            position,
            forces_local: s.forces_local,
        })
        .collect();
    if !primary && !pushed.is_empty() {
        let still = held_ends(part, element, fixed, pushed)?;
        remove_primary(element, &ctx, &still, pushed, &asked, &mut stations)?;
    }
    for s in &stations {
        finite(&s.forces_local)?;
    }
    Ok(MemberResult {
        id: part.id,
        end_forces_local: output.end_forces_local,
        extremes: station_extremes(&stations)?,
        stations,
    })
}

/// Displacements of a member with its ends held under some loads: only its joints move.
fn held_ends(
    part: &Part<'_>,
    element: &dyn Element,
    fixed: &Fixed,
    loads: &[MemberLoad],
) -> EResult<Vec<Real>> {
    let size = fixed.location.len();
    let mut moved = vec![0.0; size];
    let free = element.joints().len() * element.dofs_per_node().len();
    if free == 0 {
        return Ok(moved);
    }
    let first = size - free;
    let ctx = part.ctx(&fixed.coords);
    let mut force = vec![0.0; free];
    for load in loads {
        for (sum, v) in force
            .iter_mut()
            .zip(&element.load_vector(&ctx, load)?[first..])
        {
            *sum += v;
        }
    }
    let rows = fixed.stiffness.values().chunks_exact(size).skip(first);
    let inner = rows.flat_map(|row| row[first..].iter().copied()).collect();
    let solved = ReferenceBackend
        .solve_dense(&DMat::new(free, free, inner)?, &DMat::new(free, 1, force)?)?;
    moved[first..].copy_from_slice(solved.values());
    Ok(moved)
}

/// Takes from each station the forces that tendons balance inside the member: what their
/// loads give there with the ends held, less what those ends give along the member.
fn remove_primary(
    element: &dyn Element,
    ctx: &engine_contracts::ElementCtx<'_>,
    still: &[Real],
    pushed: &[MemberLoad],
    asked: &[Real],
    stations: &mut [StationResult],
) -> EResult<()> {
    let mut at = vec![0.0];
    at.extend(asked);
    let alone = element.recover(ctx, still, &[], pushed, &at)?.stations;
    let span = element.span(ctx)?;
    let length = match span.as_slice() {
        [a, b] => {
            let d = [0, 1, 2].map(|i| b[i] - a[i]);
            engine_core::math::hypot(engine_core::math::hypot(d[0], d[1]), d[2])
        }
        _ => 0.0,
    };
    let [n, vy, vz, t, my, mz] = alone[0].forces_local;
    for ((station, x), inside) in stations.iter_mut().zip(asked).zip(&alone[1..]) {
        let x = x * length;
        // My' = Vz and Mz' = −Vy without loads.
        let ends = [n, vy, vz, t, my + vz * x, mz - vy * x];
        let own = inside.forces_local.iter().zip(ends);
        for (force, (inside, end)) in station.forces_local.iter_mut().zip(own) {
            *force -= inside - end;
        }
    }
    Ok(())
}
