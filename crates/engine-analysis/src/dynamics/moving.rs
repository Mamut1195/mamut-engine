//! Forces that travel along a line of members at constant speed.
//!
//! [`LoadPath`] places a unit force at many positions of the line. Their static responses are
//! the influence lines of every value of the model:
//!
//! - [`LoadPath::influence`] solves them once for any number of trains,
//! - [`PathResponses::train`] finds the envelope of a train of forces, and
//! - [`PathResponses::cross`] adds the inertia: each position is a load whose function of time
//!   says when the forces pass, and [`super::modal_history`] integrates it.
//!
//! Between two positions the load is shared by both, in proportion. The response at the
//! positions is exact; between them the error is of the second order in the spacing. In the
//! shear of a section next to the force, whose influence line jumps, the jump takes one
//! spacing.
//!
//! The forces do not depend on the vibration: the mass and the suspension of the vehicle are
//! not in the model. That is right for vehicles much lighter than the structure, and for
//! long light spans it is usually, but not always, on the safe side.

use super::excitation::{self, Force, TimeFunction};
use super::grid::Grid;
use super::history::InitialMotion;
use super::modal_history::{self, Core, ModalHistoryResults};
use super::modes::{elastic, ModeOptions};
use super::{damping::ModalDamping, invalid};
use crate::finite;
use crate::patterns::resultant;
use crate::results::{station_extremes, CaseResults, MemberRecovery, DEFAULT_STATIONS};
use crate::static_state::StaticState;
use crate::superposition::{LoadedPattern, ModelParts, Responses, Superposition};
use engine_assembly::LinearSystem;
use engine_contracts::{CaseRef, ElementCtx, MassKind, MemberLoad};
use engine_core::math;
use engine_core::{Dof, EResult, EntityRef, MemberId, NodeId, Real};
use engine_linalg::LinAlgBackend;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Force of a train.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axle {
    /// Distance behind the first one, m.
    pub offset: Real,
    /// Force along the direction of the path, N.
    pub force: Real,
}

/// Where a unit force stands.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Node(NodeId),
    /// Position of the member in the line, and x/L.
    Member(usize, Real),
}

/// Positions of a unit force along a line of members.
#[derive(Clone, Debug)]
pub struct LoadPath {
    members: Vec<MemberId>,
    direction: [Real; 3],
    /// Distance from the start of the line, m.
    positions: Vec<Real>,
    places: Vec<Place>,
    /// Global force of each position.
    forces: Vec<Vec<Real>>,
    /// More sections where the response is read, with their x/L.
    read: Vec<(MemberId, Real)>,
}

/// Modes that move when a train crosses with a speed.
#[derive(Clone, Debug)]
pub struct PathVibration {
    /// Modes that respond dynamically.
    pub modes: ModeOptions,
    /// Damping of each mode.
    pub damping: ModalDamping,
}

/// Response of the whole model to the unit force at each position, and to its modes.
#[derive(Clone, Debug)]
pub struct PathResponses {
    positions: Vec<Real>,
    /// First the modes and then the positions.
    responses: Arc<Responses>,
    core: Option<Core>,
}

/// Static envelope of a train, a sum of the responses of its forces.
#[derive(Clone, Debug)]
pub struct TrainEnvelope {
    /// Places of the first force, m from the start of the line, ascending.
    pub fronts: Vec<Real>,
    responses: Arc<Responses>,
    /// The modes do not move.
    weights: Vec<Vec<Real>>,
}

/// Options of a dynamic crossing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrossingOptions {
    /// Speed of the forces, m/s.
    pub speed: Real,
    /// Time between the steps where the response is read, s.
    pub time_step: Real,
    /// Time after the last force leaves, s.
    pub tail: Real,
}

impl LoadPath {
    /// Line of `members`, each one joined to the next by a node, with a unit force along
    /// `direction`, global. Each member is divided so that two positions are not farther
    /// apart than `spacing`, m: a twentieth of the span gives an error of about 0.4 % in
    /// the deflection between them.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for a line with a gap, a repeated member, a zero direction, or a spacing
    /// that is not positive; ENG-E-0003 for a missing member; otherwise those of the loads
    /// of the elements.
    pub fn new<B: LinAlgBackend>(
        system: &LinearSystem<B>,
        members: &[MemberRecovery<'_>],
        line: &[MemberId],
        direction: [Real; 3],
        spacing: Real,
    ) -> EResult<Self> {
        finite(&direction)?;
        finite(&[spacing])?;
        let size = math::hypot(math::hypot(direction[0], direction[1]), direction[2]);
        finite(&[size])?;
        if size == 0.0 || spacing <= 0.0 || line.is_empty() {
            return Err(invalid(
                "a load path needs members, a direction, and a positive spacing.",
            ));
        }
        let direction = direction.map(|d| d / size);
        let map = system.dof_map();
        let known: BTreeMap<_, _> = members.iter().map(|m| (m.id, m)).collect();
        let found = |id: &MemberId| {
            known.get(id).copied().ok_or_else(|| {
                let mut error = invalid("a member of the load path does not exist.");
                error.code = "ENG-E-0003";
                error.entities.push(EntityRef::Member(*id));
                error
            })
        };
        let line_members = line.iter().map(found).collect::<EResult<Vec<_>>>()?;
        let mut at = start_node(&line_members)?;
        let mut path = Self {
            members: line.to_vec(),
            direction,
            positions: vec![0.0],
            places: vec![Place::Node(at)],
            forces: Vec::new(),
            read: Vec::new(),
        };
        let mut done: Real = 0.0;
        for (index, member) in line_members.iter().enumerate() {
            if line[..index].contains(&member.id) {
                return Err(gap(member.id));
            }
            let ends = ends(member)?;
            let forward = ends[0] == at;
            if !forward && ends[1] != at {
                return Err(gap(member.id));
            }
            let coordinates = member.nodes.iter().map(|n| map.coordinates(*n));
            let coordinates = coordinates.collect::<EResult<Vec<_>>>()?;
            let context = ElementCtx {
                dim: member.dim,
                coords: &coordinates,
                params: member.params,
            };
            let span = member.element.span(&context)?;
            let [a, b] = span.as_slice() else {
                return Err(gap(member.id));
            };
            let length = math::hypot(math::hypot(b[0] - a[0], b[1] - a[1]), b[2] - a[2]);
            finite(&[length])?;
            if length == 0.0 {
                return Err(gap(member.id));
            }
            let parts = (length / spacing - 1e-9).ceil().max(1.0);
            if parts > 10_000.0 {
                return Err(invalid("the spacing of the load path is too small."));
            }
            for k in 1..parts as usize {
                let part = k as Real / parts;
                path.positions.push(done + part * length);
                let own = if forward { part } else { 1.0 - part };
                path.places.push(Place::Member(index, own));
            }
            done += length;
            at = if forward { ends[1] } else { ends[0] };
            path.positions.push(done);
            path.places.push(Place::Node(at));
        }
        for place in &path.places {
            let mut force = vec![0.0; map.len()];
            match *place {
                Place::Node(node) => {
                    let axes = [Dof::Ux, Dof::Uy, Dof::Uz].into_iter().zip(direction);
                    for (dof, value) in axes.filter(|(_, d)| *d != 0.0) {
                        force[map.global_index(node, dof)?.0 as usize] = value;
                    }
                }
                Place::Member(index, position) => {
                    let member = line_members[index];
                    let coordinates = member.nodes.iter().map(|n| map.coordinates(*n));
                    let coordinates = coordinates.collect::<EResult<Vec<_>>>()?;
                    let context = ElementCtx {
                        dim: member.dim,
                        coords: &coordinates,
                        params: member.params,
                    };
                    let values = member
                        .element
                        .load_vector(&context, &point(position, direction))?;
                    let dofs = member.element.dofs_per_node();
                    let labels = member.nodes.iter();
                    let labels = labels.flat_map(|n| dofs.iter().map(move |d| (*n, *d)));
                    for ((node, dof), value) in labels.zip(values) {
                        force[map.global_index(node, dof)?.0 as usize] += value;
                    }
                }
            }
            path.forces.push(force);
        }
        Ok(path)
    }

    /// Positions of the unit force, m from the start of the line.
    pub fn positions(&self) -> &[Real] {
        &self.positions
    }

    /// Reads the response also at the section `position`, x/L, of any member.
    pub fn read_at(&mut self, member: MemberId, position: Real) {
        self.read.push((member, position));
    }

    /// Sections of some members where the response is read: those of [`Self::read_at`], and in
    /// the line, the positions, just before and just after the force.
    ///
    /// A constant state for [`Self::influence`] needs them as the `stations` of its members.
    pub fn stations(&self) -> BTreeMap<MemberId, Vec<Real>> {
        let mut sections: BTreeMap<MemberId, Vec<Real>> = BTreeMap::new();
        for id in &self.members {
            sections.insert(*id, DEFAULT_STATIONS.to_vec());
        }
        for place in &self.places {
            if let Place::Member(index, position) = *place {
                let own = sections.entry(self.members[index]).or_default();
                own.extend([position, Real::from_bits(position.to_bits() + 1)]);
            }
        }
        for (id, position) in &self.read {
            let own = sections.entry(*id);
            own.or_insert_with(|| DEFAULT_STATIONS.to_vec())
                .push(*position);
        }
        for own in sections.values_mut() {
            own.sort_by(Real::total_cmp);
            own.dedup();
        }
        sections
    }

    /// Solves the unit force at every position, and the modes if some train crosses with a
    /// speed. `state` is a constant one, such as gravity, that adds to every train.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for imposed displacements, or a state without the sections of
    /// [`Self::stations`]; otherwise those of the modes, the factorization, and
    /// [`CaseResults::recover`].
    pub fn influence<B: LinAlgBackend>(
        &self,
        system: &mut LinearSystem<B>,
        model: ModelParts<'_>,
        state: Option<&StaticState>,
        vibration: Option<&PathVibration>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<PathResponses> {
        // A moving load does not act together with a settlement.
        excitation::forces(system, MassKind::Lumped, &[])?;
        let core = match vibration {
            None => None,
            Some(v) => {
                let forces: Vec<_> = self.forces.iter().map(|f| still(f.clone())).collect();
                let rest = InitialMotion::default();
                Some(modal_history::solve(
                    system, &forces, &rest, v.modes, &v.damping, check,
                )?)
            }
        };
        let inertia = core.as_ref().map_or(&[][..], Core::inertia);
        let responses = self.responses(system, model, state, inertia, check)?;
        Ok(PathResponses {
            positions: self.positions.clone(),
            responses: Arc::new(responses),
            core,
        })
    }

    fn responses<B: LinAlgBackend>(
        &self,
        system: &mut LinearSystem<B>,
        model: ModelParts<'_>,
        state: Option<&StaticState>,
        inertia: &[Vec<Real>],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Responses> {
        let own = self.stations();
        let sections = match state {
            Some(state) => {
                let known = |(id, own): (&MemberId, &Vec<Real>)| {
                    let found = state.sections().get(id);
                    found.is_some_and(|found| own.iter().all(|s| found.contains(s)))
                };
                if !own.iter().all(known) {
                    return Err(invalid(
                        "the constant state must be read at the stations of the load path.",
                    ));
                }
                state.sections()
            }
            None => &own,
        };
        let factor = system.factorize_free()?;
        let mut patterns = inertia.to_vec();
        patterns.extend(self.forces.iter().cloned());
        let mut solved = elastic(system, factor.as_ref(), patterns, check)?;
        drop(factor);
        let units = solved.split_off(inertia.len());
        let mut results = Vec::with_capacity(units.len());
        let none = vec![0.0; system.dof_map().len()];
        for (place, solved) in self.places.iter().zip(&units) {
            let load;
            let (nodal, loaded, loads): (_, _, &[MemberLoad]) = match *place {
                Place::Node(_) => (&solved.force, None, &[]),
                Place::Member(index, position) => {
                    load = [point(position, self.direction)];
                    (&none, Some(self.members[index]), &load)
                }
            };
            let members: Vec<_> = model
                .members
                .iter()
                .map(|m| MemberRecovery {
                    stations: sections.get(&m.id).map(Vec::as_slice).or(m.stations),
                    loads: if Some(m.id) == loaded { loads } else { m.loads },
                    ..*m
                })
                .collect();
            let mut case = CaseResults::recover_force(
                CaseRef(String::new()),
                system,
                &solved.free,
                (nodal, &solved.force),
                &members,
                model.surfaces,
                model.cuts,
                check,
            )?;
            // The loaded member adds its critical sections: all the cases need the same.
            for member in &mut case.members {
                if let Some(own) = sections.get(&member.id) {
                    member.stations.retain(|s| own.contains(&s.position));
                    member.extremes = station_extremes(&member.stations)?;
                }
            }
            results.push((case, resultant(system, &solved.force)?));
        }
        let loaded: Vec<_> = results
            .iter()
            .map(|(results, base)| LoadedPattern {
                results,
                base: *base,
            })
            .collect();
        let members: Vec<_> = model
            .members
            .iter()
            .map(|m| MemberRecovery {
                stations: sections.get(&m.id).map(Vec::as_slice).or(m.stations),
                ..*m
            })
            .collect();
        let model = ModelParts {
            members: &members,
            ..model
        };
        let patterns = solved.iter().map(|p| (&p.free[..], &p.force[..]));
        let state = state.map(LoadedPattern::of);
        Responses::recover(system, patterns, &loaded, state.as_ref(), model, check)
    }
}

impl PathResponses {
    /// Positions of the unit force, m from the start of the line.
    pub fn positions(&self) -> &[Real] {
        &self.positions
    }

    /// Periods of the modes, in descending order, s; none without vibration.
    pub fn periods(&self) -> Vec<Real> {
        self.core.as_ref().map(Core::periods).unwrap_or_default()
    }

    fn length(&self) -> Real {
        self.positions[self.positions.len() - 1]
    }

    /// Influence lines of `[N, Vy, Vz, T, My, Mz]` at the section of a member that was read
    /// nearest to `position`, x/L: one row per position of the unit force.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the member does not exist.
    pub fn section_lines(&self, member: MemberId, position: Real) -> EResult<Vec<[Real; 6]>> {
        Ok(self.six(self.responses.station(member, position)?))
    }

    /// Influence lines of the displacements `[Ux, Uy, Uz, Rx, Ry, Rz]` of a node.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn displacement_lines(&self, node: NodeId) -> EResult<Vec<[Real; 6]>> {
        Ok(self.six(self.responses.node(node)?))
    }

    /// Influence lines of the reactions `[Fx, Fy, Fz, Mx, My, Mz]` of a node.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn reaction_lines(&self, node: NodeId) -> EResult<Vec<[Real; 6]>> {
        Ok(self.six(self.responses.node(node)? + 6))
    }

    fn six(&self, first: usize) -> Vec<[Real; 6]> {
        let rows = [0, 1, 2, 3, 4, 5].map(|k| self.responses.row(first + k).0);
        let modes = rows[0].len() - self.positions.len();
        let line = |i: usize| rows.map(|row| row[modes + i]);
        (0..self.positions.len()).map(line).collect()
    }

    /// Static response to a train, at every place where one of its forces is on a position of
    /// the path. In the last one the train has left the line.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 without axles, or with a negative offset; ENG-E-0008 for nonfinite values.
    pub fn train(&self, axles: &[Axle]) -> EResult<TrainEnvelope> {
        validate(axles)?;
        let length = self.length();
        let mut fronts: Vec<_> = axles
            .iter()
            .flat_map(|a| self.positions.iter().map(|p| p + a.offset))
            .collect();
        fronts.sort_by(Real::total_cmp);
        fronts.dedup_by(|b, a| *b - *a <= 1e-9 * length);
        let end = self.positions.len() - 1;
        let left = fronts[fronts.len() - 1] + length - self.positions[end - 1];
        fronts.push(left);
        let mut weights = vec![vec![0.0; fronts.len()]; self.positions.len()];
        for (step, front) in fronts.iter().enumerate() {
            for axle in axles {
                let s = front - axle.offset;
                if s < -1e-9 * length || s > length * (1.0 + 1e-9) {
                    continue;
                }
                let last = self.positions.len() - 1;
                let next = self.positions.partition_point(|p| *p <= s).clamp(1, last);
                let (a, b) = (self.positions[next - 1], self.positions[next]);
                let part = ((s - a) / (b - a)).clamp(0.0, 1.0);
                weights[next - 1][step] += axle.force * (1.0 - part);
                weights[next][step] += axle.force * part;
            }
        }
        let modes = self.core.as_ref().map_or(0, |c| c.inertia().len());
        let mut all = vec![vec![0.0; fronts.len()]; modes];
        all.append(&mut weights);
        Ok(TrainEnvelope {
            fronts,
            responses: self.responses.clone(),
            weights: all,
        })
    }

    /// Motion of the modes while a train crosses, from rest. Its first force enters the line
    /// at t = 0. [`Self::response`] reads the whole model from it.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for invalid axles or options, or if the path was solved without vibration;
    /// ENG-E-0008 for nonfinite values.
    pub fn cross(
        &self,
        axles: &[Axle],
        options: &CrossingOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<ModalHistoryResults> {
        check()?;
        let Some(core) = &self.core else {
            return Err(invalid(
                "a crossing with a speed needs the vibration of the path.",
            ));
        };
        validate(axles)?;
        finite(&[options.speed, options.tail, options.time_step])?;
        if options.speed <= 0.0 || options.tail < 0.0 || options.time_step <= 0.0 {
            return Err(invalid(
                "a crossing needs a positive speed and time step, and a tail that is not negative.",
            ));
        }
        let longest = axles.iter().fold(0.0, |a: Real, b| a.max(b.offset));
        let duration = (self.length() + longest) / options.speed + options.tail;
        let steps = (duration / options.time_step - 1e-9).ceil() + 1.0;
        finite(&[steps])?;
        if steps > 1e7 {
            return Err(invalid("the crossing has too many steps; use longer ones."));
        }
        // The share of each position while a force passes near it.
        let last = self.positions.len() - 1;
        let time = |i: usize| self.positions[i] / options.speed;
        let functions = (0..=last).map(|i| {
            let mut points = Vec::with_capacity(3);
            if i > 0 {
                points.push([time(i - 1), 0.0]);
            }
            points.push([time(i), 1.0]);
            if i < last {
                points.push([time(i + 1), 0.0]);
            }
            TimeFunction::new(points)
        });
        let functions = functions.collect::<EResult<Vec<_>>>()?;
        let delay = |axle: &Axle| axle.offset / options.speed;
        let breaks = axles
            .iter()
            .flat_map(|axle| (0..=last).map(move |i| time(i) + delay(axle)));
        let mut grid = Grid::new((steps as usize).max(2), options.time_step, breaks)?;
        let mut core = core.clone();
        core.divide(&mut grid);
        let mut samples = Vec::with_capacity(functions.len());
        for function in &functions {
            let terms = axles.iter().map(|a| (function, a.force, delay(a)));
            samples.push(grid.sample(terms)?);
        }
        core.integrate(&grid, &samples, check)?;
        let mut results = core.join(&grid);
        let series = samples.into_iter().map(|s| s.recorded);
        results.history.loaded_series = series.collect();
        Ok(results)
    }

    /// Response of the whole model to a crossing found by [`Self::cross`].
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for a history of another path.
    pub fn response<'a>(&self, history: &'a ModalHistoryResults) -> EResult<Superposition<'a>> {
        let series = history.elastic_series.iter();
        let coefficients: Vec<_> = series
            .chain(&history.loaded_series)
            .map(Vec::as_slice)
            .collect();
        if coefficients.len() != self.responses.columns() {
            return Err(invalid("the history is not of this load path."));
        }
        Ok(Superposition {
            responses: self.responses.clone(),
            coefficients,
            steps: history.steps,
            divisions: history.divisions,
        })
    }
}

impl TrainEnvelope {
    /// Responses: the steps are the places of the first force, and their extremes are the
    /// envelope.
    pub fn responses(&self) -> Superposition<'_> {
        Superposition {
            responses: self.responses.clone(),
            coefficients: self.weights.iter().map(Vec::as_slice).collect(),
            steps: self.fronts.len(),
            divisions: 1,
        }
    }
}

/// A force that does not move the ground.
fn still(global: Vec<Real>) -> Force {
    Force {
        global,
        ground: None,
        ground_mass: None,
    }
}

fn point(position: Real, force: [Real; 3]) -> MemberLoad {
    MemberLoad::Point {
        position,
        force,
        moment: [0.0; 3],
    }
}

fn validate(axles: &[Axle]) -> EResult<()> {
    for axle in axles {
        finite(&[axle.offset, axle.force])?;
    }
    if axles.is_empty() || axles.iter().any(|a| a.offset < 0.0) {
        return Err(invalid(
            "a train needs forces whose offset behind the first one is not negative.",
        ));
    }
    Ok(())
}

fn gap(member: MemberId) -> engine_core::EngineError {
    let mut error = invalid(
        "the members of a load path are different, straight, and each one starts where the one before ends.",
    );
    error.entities.push(EntityRef::Member(member));
    error
}

fn ends(member: &MemberRecovery<'_>) -> EResult<[NodeId; 2]> {
    match member.nodes {
        [a, b, ..] => Ok([*a, *b]),
        _ => Err(gap(member.id)),
    }
}

/// The node of the first member that the second one does not have.
fn start_node(line: &[&MemberRecovery<'_>]) -> EResult<NodeId> {
    let [a, b] = ends(line[0])?;
    let Some(second) = line.get(1) else {
        return Ok(a);
    };
    let second = ends(second)?;
    Ok(if second.contains(&b) { a } else { b })
}
