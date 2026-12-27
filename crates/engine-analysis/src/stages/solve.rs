//! Follows the structure through the stages and the time between them.
use super::ageing::steps;
use super::combine::{add, Combination};
use super::hosts::Placed;
use super::links::{Arm, Link};
use super::parts::{product, Applied, Fixed, Strain};
use super::second_order::{born, unloaded, Factored, Tension};
use super::{invalid, within, Job, Placement, Stage};
use crate::edge_moments::Corners;
use crate::{equilibrium, finite, EquilibriumReport};
use engine_assembly::{
    Constraints, DofMap, LinearSystem, PrescribedDof, Reaction, RigidDiaphragm, RigidLink,
};
use engine_contracts::MemberLoad;
use engine_core::{Dof, DofIndex, EResult, EngineError, MemberId, NodeId, Real};
use engine_linalg::{DMat, LinAlgBackend, SymFactorization};
use engine_model::{Model, Support};
use std::collections::{BTreeMap, BTreeSet};

const PLANE: [Dof; 3] = [Dof::Ux, Dof::Uy, Dof::Rz];

/// Stresses of a part: those of the elastic displacement `w` with the modulus of the model,
/// less a strain, plus those of its loads.
#[derive(Clone)]
pub(super) struct PartState {
    pub w: Vec<Real>,
    pub strain: Strain,
    pub loads: Vec<MemberLoad>,
    /// Nodal forces of `loads`.
    pub nodal: Vec<Real>,
    /// Displacements of the nodes that are not of the part, for the second order; empty
    /// without it.
    pub born: Vec<Real>,
}

/// Response to a group of actions.
#[derive(Clone)]
pub(super) struct Track {
    pub u: Vec<Real>,
    /// Loads on the nodes.
    pub nodal: Vec<Real>,
    pub parts: Vec<Option<PartState>>,
    /// Force of each chord of each tendon; none before it is stressed.
    pub tendons: Vec<Option<Vec<Real>>>,
    /// How each link started, for the second order; none without it or while it does not act.
    pub arms: Vec<Option<Arm>>,
    /// Twists at the corners of each element of [`Job::edges`].
    pub twist: Vec<[Real; 4]>,
    /// Moments that those twists already count.
    pub corners: BTreeMap<MemberId, Corners>,
}

/// Change of the elastic displacement and strain of a part in each step since it appeared.
type History = Vec<Vec<(Vec<Real>, Strain)>>;

/// What does not change: matrices, maps, and tendons.
pub(super) struct Constant {
    pub map: DofMap,
    pub fixed: Vec<Fixed>,
    pub placed: Vec<Vec<Placed>>,
    /// One for each slave.
    pub links: Vec<Link>,
    /// Parts that the correction of the edges reads.
    pub edged: Vec<usize>,
}

/// The structure at the end of a stage.
pub struct StageState {
    /// All the actions.
    pub(super) total: Track,
    /// Only the forces of the tendons, since each one was stressed.
    pub(super) prestress: Option<Track>,
    /// Displacements just before the instant of the stage.
    pub(super) arrived: Vec<Real>,
    pub(super) equilibrium: EquilibriumReport,
    pub(super) reactions: Vec<Reaction>,
    pub(super) held: Vec<bool>,
    /// Force of each link on its slave; none if it does not act.
    pub(super) links: Vec<Option<[Real; 6]>>,
    pub(super) long_term: Option<Real>,
}

impl StageState {
    /// Part of the axial forces that the structure can hold for ever, below one, if it cannot
    /// hold them all: with second order, the critical load with the stiffness that is left when
    /// the creep of a load of this moment ends, over the load. A combination counts the stages
    /// up to its own, without its sudden loads.
    ///
    /// None before the last stage that changes the structure, which does not have to last.
    pub fn long_term(&self) -> Option<Real> {
        self.long_term
    }

    /// Balance of all the loads and reactions.
    pub fn equilibrium(&self) -> &EquilibriumReport {
        &self.equilibrium
    }

    /// Force of each segment of a tendon, N; none if it is not stressed yet.
    pub fn tendon(&self, index: usize) -> Option<&[Real]> {
        self.total.tendons.get(index)?.as_deref()
    }
}

/// The structure after each stage and under each combination.
pub struct Outcome<'a> {
    pub(super) job: Job<'a>,
    pub(super) constant: Constant,
    /// In the order of the stages, each with the action of its own instant.
    pub stages: Vec<StageState>,
    pub(super) combined: Vec<StageState>,
}

impl Outcome<'_> {
    /// [`StageState::long_term`] of a combination whose factors follow the construction again;
    /// the others have that of the stages.
    pub fn combination_long_term(&self, index: usize) -> Option<Real> {
        self.combined.get(index)?.long_term
    }
}

/// Structure that acts between two changes.
pub(super) struct Config<B: LinAlgBackend> {
    pub(super) system: LinearSystem<B>,
    /// Ones in the degrees of freedom of a rigid floor that no part holds.
    pub(super) idle: Vec<DofIndex>,
    /// Links that act, by position: those of the system, in the same order.
    pub(super) on: Vec<usize>,
    /// Imposed movements of the instant.
    settled: Vec<Real>,
    factor: Option<(Vec<u64>, Box<dyn SymFactorization>)>,
    /// The one of the second order.
    pub(super) bent: Option<Factored>,
}

/// Factors of a combination that follows the construction again.
struct Scale {
    /// Of loads, settlements, and shrinkage.
    factor: Real,
    /// Forces of the tendons after each step: those of the run without factors by their own.
    pulls: Vec<Pulls>,
}

/// Force of each segment of each tendon; none before it is stressed.
type Pulls = Vec<Option<Vec<Real>>>;

/// How a part deforms in a step.
#[derive(Clone)]
struct Softness {
    /// Divides the modulus.
    ratio: Real,
    /// What each past change of stress creeps, by step of the run.
    creep: Vec<Real>,
    shrinkage: Real,
}

struct Runner<'a, B> {
    job: Job<'a>,
    backend: fn() -> B,
    constant: Constant,
    total: Track,
    prestress: Option<Track>,
    history: [History; 2],
    /// Time when each part was cast, and the step of the run where it appeared.
    cast: Vec<Option<(Real, usize)>>,
    spans: Vec<[Real; 2]>,
    active: Vec<bool>,
    /// Links that act.
    on: Vec<bool>,
    supports: Vec<bool>,
    stressed: Vec<Real>,
    scale: Option<Scale>,
    /// Forces of the tendons after each step, with second order.
    pulls: Vec<Pulls>,
}

/// Runs every stage in order, each structure with a new `backend`, and the combinations at the end of theirs.
///
/// # Errors
/// ENG-E-0008 for nonfinite values; ENG-E-0010 for a stage that adds a part twice, removes one
/// that is not there, goes back in time, or loads nothing, and for parts that age without an
/// age; ENG-E-0006 with the stage when the structure of that moment is a mechanism; ENG-E-0013
/// for elements with history; ENG-E-0007 if the forces of the tendons do not settle. With second
/// order, ENG-E-0006 says also the stage or combination and the time when the structure buckles.
pub fn run<'a, B: LinAlgBackend>(
    backend: fn() -> B,
    job: Job<'a>,
    combinations: &[Combination],
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Outcome<'a>> {
    let mut runner = Runner::new(backend, job)?;
    runner.validate(combinations)?;
    let mut states = Vec::with_capacity(job.stages.len());
    let mut combined: Vec<Option<StageState>> = combinations.iter().map(|_| None).collect();
    runner.follow_stages(
        job.stages.len(),
        check,
        &mut |runner, now, index, arrived| {
            let stage = &job.stages[index];
            let mut state = within(&stage.id, runner.snapshot(now))?;
            state.arrived = arrived;
            state.long_term = within(&stage.id, runner.long_term(now, index))?;
            for (found, combination) in combined.iter_mut().zip(combinations) {
                if combination.stage == index && (!job.second_order || combination.plain()) {
                    let result = runner.combined(now, &state, combination, stage.time);
                    *found = Some(of(combination, result)?);
                }
            }
            states.push(state);
            Ok(())
        },
    )?;
    if let Some(part) = runner.cast.iter().position(Option::is_none) {
        return Err(job.parts[part].named(invalid("no stage builds this part: add it to one.")));
    }
    // Second order does not add up: the construction runs again once for each pair of factors.
    while let Some(first) = combined.iter().position(Option::is_none) {
        let pair = combinations[first].pair();
        let [factor, prestress] = pair;
        let mut pulls = runner.pulls.clone();
        let forces = pulls.iter_mut().flatten().flatten().flatten();
        forces.for_each(|f| *f *= prestress);
        let same = |c: &Combination| c.pair() == pair;
        let alike = combinations.iter().filter(|c| same(c)).map(|c| c.stage);
        let last = alike.max().unwrap_or(0);
        let mut again = Runner::new(backend, job)?;
        again.scale = Some(Scale { factor, pulls });
        let mut worst: Option<Real> = None;
        let result = again.follow_stages(last + 1, check, &mut |again, now, index, _| {
            let share = within(&job.stages[index].id, again.long_term(now, index))?;
            worst = match (worst, share) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            for (found, combination) in combined.iter_mut().zip(combinations) {
                if combination.stage == index && same(combination) {
                    let time = job.stages[index].time;
                    let state = again.snapshot(now)?;
                    let result = again.combined(now, &state, combination, time);
                    let mut result = of(combination, result)?;
                    result.long_term = worst;
                    *found = Some(result);
                }
            }
            Ok(())
        });
        of(&combinations[first], result)?;
    }
    Ok(Outcome {
        job,
        constant: runner.constant,
        stages: states,
        combined: combined.into_iter().flatten().collect(),
    })
}
/// Called with the runner, the structure of a stage, its position, and the displacements before it.
type After<'f, 'a, B> =
    dyn FnMut(&mut Runner<'a, B>, &mut Config<B>, usize, Vec<Real>) -> EResult<()> + 'f;

fn of<T>(combination: &Combination, result: EResult<T>) -> EResult<T> {
    result.map_err(|mut e| {
        e.message = format!("Combination {}: {}", combination.id, e.message);
        e
    })
}

/// What a message says of the time of a step.
fn moment([from, to]: [Real; 2]) -> String {
    if from == to {
        format!("at time {to}")
    } else {
        format!("in the wait before it, between times {from} and {to}")
    }
}

/// Actions of a step.
struct Changes {
    parts: Vec<Applied>,
    /// Tendons stressed now that lose nothing in this instant.
    jacked: Vec<usize>,
}

impl Changes {
    fn none(parts: usize) -> Self {
        Self {
            parts: vec![Applied::default(); parts],
            jacked: vec![],
        }
    }
}

impl<'a, B: LinAlgBackend> Runner<'a, B> {
    fn new(backend: fn() -> B, job: Job<'a>) -> EResult<Self> {
        let map = DofMap::new(&job.model.nodes)?;
        let fixed = job
            .parts
            .iter()
            .map(|p| p.fixed(&map))
            .collect::<EResult<Vec<_>>>()?;
        let mut placed = Vec::with_capacity(job.tendons.len());
        for tendon in job.tendons {
            tendon.check()?;
            placed.push(tendon.place(job.parts, &fixed, job.second_order)?);
        }
        let links = Link::all(&job, &map)?;
        let takes = job.edges.takes();
        let edged = job.parts.iter().enumerate();
        let edged: Vec<_> = edged
            .filter(|(_, part)| takes.contains(&part.id))
            .map(|(p, _)| p)
            .collect();
        let (parts, size) = (job.parts.len(), map.len());
        let empty = Track {
            u: vec![0.0; size],
            nodal: vec![0.0; size],
            parts: vec![None; parts],
            tendons: vec![None; job.tendons.len()],
            arms: vec![None; links.len()],
            twist: job.edges.twists(&BTreeMap::new()),
            corners: BTreeMap::new(),
        };
        // A support holds from the start unless some stage adds it.
        let later = |s: &Support| job.stages.iter().any(|t| t.add_supports.contains(&s.id));
        Ok(Self {
            job,
            backend,
            on: vec![false; links.len()],
            constant: Constant {
                map,
                fixed,
                placed,
                links,
                edged,
            },
            prestress: (!job.tendons.is_empty() && !job.second_order).then(|| empty.clone()),
            total: empty,
            history: [vec![vec![]; parts], vec![vec![]; parts]],
            cast: vec![None; parts],
            spans: vec![],
            active: vec![false; size],
            supports: job.model.supports.iter().map(|s| !later(s)).collect(),
            stressed: vec![0.0; job.tendons.len()],
            scale: None,
            pulls: vec![],
        })
    }

    /// Runs the first `count` stages and calls `after` at the end of each one with its position
    /// and the displacements just before it.
    fn follow_stages(
        &mut self,
        count: usize,
        check: &mut dyn FnMut() -> EResult<()>,
        after: &mut After<'_, 'a, B>,
    ) -> EResult<()> {
        let stages = &self.job.stages[..count];
        let mut config: Option<Config<B>> = None;
        for (index, stage) in stages.iter().enumerate() {
            check()?;
            if let Some(config) = &mut config {
                let from = stages[index - 1].time;
                let length = stage.time - from;
                if length > 0.0 {
                    let ends = steps(length, self.job.steps);
                    let mut last = from;
                    for (i, end) in ends.iter().enumerate() {
                        check()?;
                        let to = if i + 1 == ends.len() {
                            stage.time
                        } else {
                            from + end
                        };
                        let none = Changes::none(self.job.parts.len());
                        within(&stage.id, self.step(config, [last, to], &none))?;
                        last = to;
                    }
                }
            }
            let arrived = self.total.u.clone();
            let mut now = within(&stage.id, self.change(stage))?;
            after(self, &mut now, index, arrived)?;
            config = Some(now);
        }
        Ok(())
    }

    fn validate(&self, combinations: &[Combination]) -> EResult<()> {
        let job = &self.job;
        if job.stages.is_empty() || job.steps == 0 {
            return Err(invalid("a run needs at least one stage and one step."));
        }
        let mut ids = BTreeSet::new();
        for part in job.parts {
            if !ids.insert(part.id) {
                return Err(part.named(EngineError::new("ENG-E-0002", "Duplicate part.")));
            }
            if part.loads.len() != job.model.cases.len() {
                return Err(part.named(EngineError::new(
                    "ENG-E-0012",
                    "The loads of a part do not match the cases.",
                )));
            }
            if let Some(ageing) = part.ageing {
                if ageing >= job.ageing.len() {
                    return Err(part.named(invalid("the ageing of a part does not exist.")));
                }
                if part.founded() {
                    return Err(part.named(EngineError::new(
                        "ENG-E-0013",
                        "Stages: a member on its own foundation cannot age, because the ground would age too: put the ground in springs.",
                    )));
                }
            }
        }
        for ageing in job.ageing {
            ageing.check()?;
            if ageing.coefficient.is_some() && job.steps != 1 {
                return Err(invalid(
                    "the age-adjusted modulus solves each interval in one step: use steps = 1.",
                ));
            }
        }
        let mut last = Real::NEG_INFINITY;
        for stage in job.stages {
            finite(&[stage.time])?;
            if stage.time < last {
                return Err(invalid(format!("stage {} goes back in time.", stage.id)));
            }
            last = stage.time;
        }
        for (i, tendon) in job.tendons.iter().enumerate() {
            let uses = job.stages.iter().flat_map(|s| &s.tendons);
            if uses.filter(|t| **t == i).count() != 1 {
                return Err(invalid(format!(
                    "tendon {} must be stressed in exactly one stage.",
                    tendon.id
                )));
            }
        }
        for combination in combinations {
            combination.check(job)?;
        }
        Ok(())
    }

    /// Changes the structure in an instant and finds its response.
    fn change(&mut self, stage: &Stage) -> EResult<Config<B>> {
        let job = self.job;
        let find = |id| {
            let place = job.parts.iter().position(|p| p.id == id);
            place.ok_or_else(|| invalid(format!("part {} does not exist.", id.0)))
        };
        for &id in &stage.remove {
            let part = find(id)?;
            if self.total.parts[part].take().is_none() {
                return Err(job.parts[part].named(invalid("this part cannot go: it is not there.")));
            }
            if let Some(track) = &mut self.prestress {
                track.parts[part] = None;
            }
            for history in &mut self.history {
                history[part].clear();
            }
            for (t, placed) in self.constant.placed.iter().enumerate() {
                if self.total.tendons[t].is_some() && placed.iter().any(|p| p.part == part) {
                    let tendon = &job.tendons[t].id;
                    return Err(job.parts[part].named(invalid(format!(
                        "this part cannot go: it holds the stressed tendon {tendon}."
                    ))));
                }
            }
        }
        let mut new_parts = Vec::with_capacity(stage.add.len());
        for &id in &stage.add {
            let part = find(id)?;
            if self.cast[part].is_some() {
                return Err(job.parts[part].named(invalid(
                    "this part appears twice: give another id to the one that replaces it.",
                )));
            }
            let age = match (stage.age, job.parts[part].ageing) {
                (Some(age), _) => age,
                (None, None) => 0.0,
                (None, Some(_)) => {
                    return Err(job.parts[part].named(invalid(
                        "this part ages, so its stage needs the age it has.",
                    )))
                }
            };
            finite(&[age])?;
            if age < 0.0 {
                return Err(invalid("the age of a stage cannot be negative."));
            }
            self.cast[part] = Some((stage.time - age, self.spans.len()));
            new_parts.push(part);
        }
        self.supports(stage)?;
        let before = self.active.clone();
        for &part in &new_parts {
            let size = self.constant.fixed[part].location.len();
            let state = unloaded(size, vec![]);
            if let Some(track) = &mut self.prestress {
                track.parts[part] = Some(state.clone());
            }
            self.total.parts[part] = Some(state);
        }
        self.active = vec![false; before.len()];
        for (part, fixed) in self.total.parts.iter().zip(&self.constant.fixed) {
            if part.is_some() {
                for index in &fixed.location {
                    self.active[index.0 as usize] = true;
                }
            }
        }
        if job.second_order {
            // A support holds also what a spring pushes sideways.
            let held = job.model.supports.iter().zip(&self.supports);
            for (support, _) in held.filter(|(_, on)| **on) {
                for &dof in &support.restrained {
                    let index = self.constant.map.global_index(support.node, dof)?;
                    let parts = self.total.parts.iter().zip(&self.constant.fixed);
                    let mut lines =
                        parts.filter_map(|(part, f)| part.as_ref().and(f.line.as_ref()));
                    if lines.any(|line| line.location.contains(&index)) {
                        self.active[index.0 as usize] = true;
                    }
                }
            }
        }
        let floors = self.join()?;
        let new: Vec<_> = self
            .active
            .iter()
            .zip(&before)
            .map(|(a, b)| *a && !b)
            .collect();
        for (i, (active, new)) in self.active.iter().zip(&new).enumerate() {
            if !active || *new {
                for track in [Some(&mut self.total), self.prestress.as_mut()]
                    .into_iter()
                    .flatten()
                {
                    track.u[i] = 0.0;
                    track.nodal[i] = 0.0;
                }
            }
        }
        if stage.placement == Placement::Deformed && new_parts.len() < job.parts.len() {
            self.follow(&new_parts, &before, &new)?;
        }
        let links = self.constant.links.iter().zip(&self.on);
        for (arm, (link, on)) in self.total.arms.iter_mut().zip(links) {
            *arm = match (on, *arm) {
                (true, None) if job.second_order => Some(link.arm(stage.placement, &self.total.u)),
                (true, arm) => arm,
                (false, _) => None,
            };
        }
        if job.second_order {
            for &p in &new_parts {
                let fixed = &self.constant.fixed[p];
                let born = born(&job.parts[p], fixed, stage.placement, &self.total.u)?;
                if let Some(state) = &mut self.total.parts[p] {
                    state.born = born;
                }
            }
        }
        let mut config = self.config(&floors)?;
        config.settled = self.settlements(stage, config.system.constraints())?;
        if let Some(scale) = &self.scale {
            config.settled.iter_mut().for_each(|v| *v *= scale.factor);
        }
        let mut changes = Changes::none(job.parts.len());
        for load in &stage.loads {
            let mut load = load.clone();
            load.factor *= self.scale.as_ref().map_or(1.0, |s| s.factor);
            self.load(&load, &new, &new_parts, &mut changes)?;
        }
        for &t in &stage.tendons {
            let tendon = job
                .tendons
                .get(t)
                .ok_or_else(|| invalid("a tendon does not exist."))?;
            for placed in &self.constant.placed[t] {
                if self.total.parts[placed.part].is_none() {
                    return Err(job.parts[placed.part].named(invalid(format!(
                        "tendon {} is stressed before this part exists.",
                        tendon.id
                    ))));
                }
            }
            self.total.tendons[t] = Some(tendon.segments.iter().map(|s| s.force).collect());
            self.stressed[t] = stage.time;
            if !tendon.pretensioned {
                changes.jacked.push(t);
            }
        }
        self.step(&mut config, [stage.time; 2], &changes)?;
        Ok(config)
    }

    fn supports(&mut self, stage: &Stage) -> EResult<()> {
        for (list, hold) in [(&stage.add_supports, true), (&stage.remove_supports, false)] {
            for id in list {
                let place = self.job.model.supports.iter().position(|s| s.id == *id);
                let place =
                    place.ok_or_else(|| invalid(format!("support {id} does not exist.")))?;
                if self.supports[place] == hold {
                    let what = if hold {
                        "already holds"
                    } else {
                        "does not hold"
                    };
                    return Err(invalid(format!("support {id} {what}.")));
                }
                self.supports[place] = hold;
            }
        }
        Ok(())
    }

    /// Rigid floors with the nodes that some part reaches.
    fn floors(&self) -> EResult<Vec<RigidDiaphragm>> {
        let mut reached = BTreeSet::new();
        for (i, active) in self.active.iter().enumerate() {
            if *active {
                reached.insert(self.constant.map.label(DofIndex(i as u32))?.0);
            }
        }
        let mut floors = Vec::new();
        for floor in self.job.diaphragms {
            let mut slaves = Vec::new();
            for &node in &floor.slaves {
                if reached.contains(&node) {
                    slaves.push(node);
                }
            }
            if !slaves.is_empty() {
                floors.push(RigidDiaphragm {
                    master: floor.master,
                    slaves,
                });
            }
        }
        Ok(floors)
    }

    /// Rigid floors and links that act, with the components that they need. A master often has no
    /// parts of its own.
    fn join(&mut self) -> EResult<Vec<RigidDiaphragm>> {
        loop {
            let before = self.active.clone();
            let floors = self.floors()?;
            for floor in &floors {
                for dof in PLANE {
                    let index = self.constant.map.global_index(floor.master, dof)?;
                    self.active[index.0 as usize] = true;
                }
            }
            for (link, on) in self.constant.links.iter().zip(&mut self.on) {
                *on = link.join(&mut self.active);
            }
            if self.constant.links.is_empty() || self.active == before {
                return Ok(floors);
            }
        }
    }

    fn model(&self, supports: Vec<Support>) -> Model {
        let mut model = Model::new();
        model.nodes.clone_from(&self.job.model.nodes);
        model.supports = supports;
        model
    }

    fn config(&self, floors: &[RigidDiaphragm]) -> EResult<Config<B>> {
        let map = &self.constant.map;
        let held = self.job.model.supports.iter().zip(&self.supports);
        let supports = held
            .filter(|(_, held)| **held)
            .map(|(s, _)| s.clone())
            .collect();
        let slaves: BTreeSet<_> = floors
            .iter()
            .flat_map(|f| f.slaves.iter().copied())
            .collect();
        let on: Vec<_> = (0..self.on.len()).filter(|&l| self.on[l]).collect();
        let links: Vec<_> = on
            .iter()
            .map(|&l| self.constant.links[l].rigid.clone())
            .collect();
        let mut tied = vec![false; self.active.len()];
        for &l in &on {
            for (slave, _) in &self.constant.links[l].follows {
                tied[slave.0 as usize] = true;
            }
        }
        let (mut idle, mut prescribed) = (vec![], vec![]);
        for (i, active) in self.active.iter().enumerate() {
            // A tied component is not in the system: it is what its master makes it.
            if !active && !tied[i] {
                let index = DofIndex(i as u32);
                let (node, dof) = map.label(index)?;
                if !slaves.contains(&node) {
                    prescribed.push(PrescribedDof {
                        node,
                        dof,
                        value: 0.0,
                    });
                } else if !PLANE.contains(&dof) {
                    idle.push(index);
                }
            }
        }
        let system = LinearSystem::from_model_with_links(
            (self.backend)(),
            &self.model(supports),
            &[],
            &prescribed,
            floors,
            &links,
        )?;
        Ok(Config {
            system,
            idle,
            on,
            settled: vec![0.0; map.len()],
            factor: None,
            bent: None,
        })
    }

    /// Moves the new nodes with the structure they continue: the new parts, without stress,
    /// take the shape of least energy that joins the nodes that were there.
    fn follow(&mut self, new_parts: &[usize], before: &[bool], new: &[bool]) -> EResult<()> {
        let map = &self.constant.map;
        let mut known = Vec::with_capacity(new.len());
        for (i, new) in new.iter().enumerate() {
            let (node, dof) = map.label(DofIndex(i as u32))?;
            let held = self.job.model.supports.iter().zip(&self.supports);
            let mut held = held.filter(|(s, on)| **on && s.node == node);
            known.push(!new || held.any(|(s, _)| s.restrained.contains(&dof)));
        }
        // What follows nodes that were there goes with them; the rest, with the new parts.
        let links = self.constant.links.iter().zip(&self.on);
        let links: Vec<_> = links.filter(|(_, on)| **on).map(|(link, _)| link).collect();
        while links
            .iter()
            .any(|link| link.follow(&mut known, &mut self.total.u))
        {}
        let mut prescribed = Vec::new();
        for (i, _) in known.iter().enumerate().filter(|(_, known)| **known) {
            let (node, dof) = map.label(DofIndex(i as u32))?;
            prescribed.push(PrescribedDof {
                node,
                dof,
                value: if before[i] || new[i] {
                    self.total.u[i]
                } else {
                    0.0
                },
            });
        }
        let links: Vec<_> = links
            .iter()
            .filter_map(|link| link.unknown(&known))
            .collect::<Vec<RigidLink>>();
        if prescribed.len() == new.len() {
            return Ok(());
        }
        let mut system = LinearSystem::from_model_with_links(
            (self.backend)(),
            &self.model(vec![]),
            &[],
            &prescribed,
            &[],
            &links,
        )?;
        let blocks: Vec<_> = new_parts
            .iter()
            .map(|&p| {
                let fixed = &self.constant.fixed[p];
                (fixed.location.as_slice(), &fixed.stiffness)
            })
            .collect();
        let start = system
            .constraints()
            .expand(&vec![0.0; system.constraints().free_dofs().len()])?;
        let mut force = vec![0.0; new.len()];
        for (location, stiffness) in &blocks {
            let local: Vec<_> = location.iter().map(|i| start[i.0 as usize]).collect();
            for (i, f) in location.iter().zip(product(stiffness, &local)) {
                force[i.0 as usize] -= f;
            }
        }
        let rhs = system.constraints().project_force(&force)?;
        let matrix = system.tangent_with_blocks(&blocks)?;
        let free = system.solve_correction(&matrix, &rhs).map_err(|mut e| {
            e.message = format!(
                "The new nodes cannot follow the deformed structure, because their parts do not join them to it; use the design position. {}",
                e.message
            );
            e
        })?;
        for (i, u) in system.constraints().expand(&free)?.into_iter().enumerate() {
            if new[i] {
                self.total.u[i] = u;
            }
        }
        Ok(())
    }

    /// Movements that a stage imposes, with those of what follows them.
    fn settlements(&self, stage: &Stage, constraints: &Constraints) -> EResult<Vec<Real>> {
        let map = &self.constant.map;
        let mut settled = vec![0.0; map.len()];
        for s in &stage.settlements {
            finite(&[s.value])?;
            let index = map.global_index(s.node, s.dof)?.0 as usize;
            let held = self.job.model.supports.iter().zip(&self.supports);
            let mut held = held.filter(|(support, on)| **on && support.node == s.node);
            if !held.any(|(support, _)| support.restrained.contains(&s.dof)) || !self.active[index]
            {
                return Err(invalid(format!(
                    "node {} settles in {} without a support that holds it.",
                    s.node.0, s.dof
                )));
            }
            settled[index] += s.value;
        }
        constraints.dependent(&settled)
    }

    fn load(
        &mut self,
        load: &super::StageLoad,
        new: &[bool],
        new_parts: &[usize],
        changes: &mut Changes,
    ) -> EResult<()> {
        let case = self.job.model.cases.get(load.case);
        let case = case.ok_or_else(|| invalid("a load case does not exist."))?;
        finite(&[load.factor])?;
        let mut acts = false;
        for nodal in &case.loads {
            for value in &nodal.values {
                let i = self.constant.map.global_index(nodal.node, value.dof)?.0 as usize;
                if self.active[i] && (new[i] || !load.only_new) {
                    self.total.nodal[i] += load.factor * value.value;
                    acts = true;
                }
            }
        }
        for (p, part) in self.job.parts.iter().enumerate() {
            let there = if load.only_new {
                new_parts.contains(&p)
            } else {
                self.total.parts[p].is_some()
            };
            if there && !part.loads[load.case].is_empty() {
                part.apply(&part.loads[load.case], load.factor, &mut changes.parts[p])
                    .map_err(|e| part.named(e))?;
                acts = true;
            }
        }
        if !acts {
            return Err(invalid(format!(
                "case {} loads nothing that exists in this stage.",
                case.name
            )));
        }
        Ok(())
    }

    /// Softness of every part in a step. Parts of one material and date share it.
    fn softness(&self, [from, to]: [Real; 2]) -> EResult<Vec<Option<Softness>>> {
        let mut known: Vec<((usize, u64, usize), Softness)> = Vec::new();
        let mut found = Vec::with_capacity(self.job.parts.len());
        for (p, part) in self.job.parts.iter().enumerate() {
            let (Some(_), Some((cast, first)), Some(index)) =
                (&self.total.parts[p], self.cast[p], part.ageing)
            else {
                found.push(None);
                continue;
            };
            let key = (index, cast.to_bits(), first);
            if let Some((_, softness)) = known.iter().find(|(k, _)| *k == key) {
                found.push(Some(softness.clone()));
                continue;
            }
            let ageing = &self.job.ageing[index];
            let make = || -> EResult<Softness> {
                let (start, end) = (from - cast, to - cast);
                let mut creep = Vec::new();
                if to > from {
                    for &[a, b] in &self.spans[first..] {
                        let span = [a - cast, b - cast];
                        creep.push(ageing.compliance(end, span)? - ageing.compliance(start, span)?);
                    }
                }
                let ratio = 1.0 / ageing.compliance(end, [start, end])?;
                finite(&[ratio])?;
                Ok(Softness {
                    ratio,
                    creep,
                    shrinkage: ageing.shrinkage_at(end)? - ageing.shrinkage_at(start)?,
                })
            };
            let softness = make().map_err(|e| part.named(e))?;
            known.push((key, softness.clone()));
            found.push(Some(softness));
        }
        Ok(found)
    }

    /// Equilibrium after a time or a sudden change.
    fn step(&mut self, config: &mut Config<B>, span: [Real; 2], changes: &Changes) -> EResult<()> {
        let softness = self.softness(span)?;
        let ratios: Vec<_> = softness
            .iter()
            .map(|s| s.as_ref().map_or(1.0, |s| s.ratio))
            .collect();
        for (p, applied) in changes.parts.iter().enumerate() {
            let Some(state) = &mut self.total.parts[p] else {
                continue;
            };
            let part = &self.job.parts[p];
            let ctx = part.ctx(&self.constant.fixed[p].coords);
            for load in &applied.loads {
                let values = part
                    .body
                    .load_vector(&ctx, load)
                    .map_err(|e| part.named(e))?;
                for (sum, v) in state.nodal.iter_mut().zip(values) {
                    *sum += v;
                }
                state.loads.push(load.clone());
            }
        }
        let relaxed = self.relaxed(span)?;
        let still = Changes::none(self.job.parts.len());
        let mut tracks = vec![(&mut self.total, changes, true)];
        if let Some(track) = &mut self.prestress {
            tracks.push((track, &still, false));
        }
        let mut forces = vec![];
        for ((track, changes, whole), history) in tracks.into_iter().zip(&mut self.history) {
            let mut added = Vec::with_capacity(track.parts.len());
            for (p, state) in track.parts.iter().enumerate() {
                let Some(state) = state else {
                    added.push(None);
                    continue;
                };
                let fixed = &self.constant.fixed[p];
                let mut uniform = changes.parts[p].axial;
                let mut strain = changes.parts[p].strain;
                let mut w = vec![0.0; state.w.len()];
                if let Some(s) = &softness[p] {
                    if whole {
                        uniform += s.shrinkage * self.scale.as_ref().map_or(1.0, |s| s.factor);
                    }
                    for (creep, (past, turned)) in s.creep.iter().zip(&history[p]) {
                        for (w, v) in w.iter_mut().zip(past) {
                            *w -= creep * v;
                        }
                        for (sum, v) in strain.iter_mut().zip(turned) {
                            *sum -= creep * v;
                        }
                    }
                }
                for (w, x) in w.iter_mut().zip(&fixed.expansion) {
                    *w = ratios[p] * (*w - uniform * x);
                }
                added.push(Some((w, strain.map(|v| ratios[p] * v))));
            }
            let settled = if whole {
                config.settled.clone()
            } else {
                vec![0.0; track.u.len()]
            };
            if !whole {
                track.tendons.clone_from(&forces);
            }
            let known = Known {
                job: &self.job,
                constant: &self.constant,
                ratios: &ratios,
                settled: &settled,
            };
            if self.job.second_order {
                let tension = match &self.scale {
                    Some(scale) => Tension::Known(&scale.pulls[self.spans.len()]),
                    None => Tension::Follows(&relaxed, &changes.jacked),
                };
                known.advance_bent(config, track, &mut added, &tension, &moment(span))?;
            } else {
                let coupled = whole.then_some((relaxed.as_slice(), changes.jacked.as_slice()));
                known.advance(config, track, &mut added, coupled)?;
            }
            known.turn(track)?;
            if whole {
                forces = track.tendons.clone();
            }
            for ((p, added), softness) in added.into_iter().enumerate().zip(&softness) {
                if let (Some(added), Some(_)) = (added, softness) {
                    history[p].push(added);
                }
            }
        }
        self.spans.push(span);
        if self.job.second_order {
            self.pulls.push(self.total.tendons.clone());
        }
        config.settled.iter_mut().for_each(|v| *v = 0.0);
        Ok(())
    }

    /// Force that each segment loses by relaxation in a step.
    fn relaxed(&self, [from, to]: [Real; 2]) -> EResult<Vec<Vec<Real>>> {
        let mut all = Vec::with_capacity(self.job.tendons.len());
        for (t, tendon) in self.job.tendons.iter().enumerate() {
            let mut lost = vec![0.0; tendon.segments.len()];
            if let (Some(relaxation), Some(forces)) = (&tendon.relaxation, &self.total.tendons[t]) {
                let span = [from - self.stressed[t], to - self.stressed[t]];
                for (lost, force) in lost.iter_mut().zip(forces) {
                    *lost = tendon.area * relaxation.step(force / tendon.area, span)?;
                }
            }
            if !tendon.bonded {
                let lengths = self.constant.placed[t].iter().map(|p| p.length);
                let length: Real = lengths.clone().sum();
                let mean = lost.iter().zip(lengths).map(|(f, l)| f * l).sum::<Real>() / length;
                lost.fill(mean);
            }
            all.push(lost);
        }
        Ok(all)
    }

    fn snapshot(&self, config: &mut Config<B>) -> EResult<StageState> {
        self.state(config, self.total.clone(), self.prestress.clone())
    }

    fn state(
        &self,
        config: &mut Config<B>,
        total: Track,
        prestress: Option<Track>,
    ) -> EResult<StageState> {
        let known = Known {
            job: &self.job,
            constant: &self.constant,
            ratios: &[],
            settled: &[],
        };
        let Balance {
            mut reactions,
            equilibrium,
            links,
        } = known.balance(config, &total)?;
        let map = &self.constant.map;
        reactions.retain(|r| {
            let index = map.global_index(r.node, r.dof);
            index.is_ok_and(|i| self.active[i.0 as usize])
        });
        let mut held = vec![false; self.active.len()];
        for r in &reactions {
            held[self.constant.map.global_index(r.node, r.dof)?.0 as usize] = true;
        }
        Ok(StageState {
            total,
            prestress,
            arrived: vec![],
            equilibrium,
            reactions,
            held,
            links,
            long_term: None,
        })
    }

    /// [`StageState::long_term`] of the state of now.
    fn long_term(&self, config: &mut Config<B>, index: usize) -> EResult<Option<Real>> {
        let job = self.job;
        let changes = |s: &Stage| {
            !(s.add.is_empty()
                && s.remove.is_empty()
                && s.add_supports.is_empty()
                && s.remove_supports.is_empty())
        };
        if !job.second_order || job.stages[index + 1..].iter().any(changes) {
            return Ok(None);
        }
        let mut ratios = vec![1.0; job.parts.len()];
        let mut creeps = false;
        for (p, part) in job.parts.iter().enumerate() {
            let (Some(_), Some((cast, _)), Some(ageing)) =
                (&self.total.parts[p], self.cast[p], part.ageing)
            else {
                continue;
            };
            let age = job.stages[index].time - cast;
            let end = job.ageing[ageing].final_compliance(age);
            let end = end.map_err(|e| part.named(e))?;
            // A formula without an end at this age says nothing of the long term.
            if !end.is_finite() {
                return Ok(None);
            }
            ratios[p] = 1.0 / end;
            creeps |= job.ageing[ageing].creep.is_some();
        }
        if !creeps {
            return Ok(None);
        }
        let known = Known {
            job: &self.job,
            constant: &self.constant,
            ratios: &ratios,
            settled: &[],
        };
        known.held_share(config, &self.total)
    }

    /// State of a combination: the stage, its prestress apart, and sudden loads.
    fn combined(
        &mut self,
        config: &mut Config<B>,
        state: &StageState,
        combination: &Combination,
        time: Real,
    ) -> EResult<StageState> {
        if self.job.second_order {
            return self.combined_bent(config, state, combination, time);
        }
        let mut live = Track {
            u: vec![0.0; self.active.len()],
            nodal: vec![0.0; self.active.len()],
            parts: self.total.parts.clone(),
            tendons: self.total.tendons.clone(),
            arms: self.total.arms.clone(),
            twist: vec![[0.0; 4]; self.total.twist.len()],
            corners: BTreeMap::new(),
        };
        for part in live.parts.iter_mut().flatten() {
            part.w.fill(0.0);
            part.nodal.fill(0.0);
            part.strain = [0.0; 6];
            part.loads.clear();
        }
        for forces in live.tendons.iter_mut().flatten() {
            forces.fill(0.0);
        }
        if !combination.loads.is_empty() {
            // The same steps as the stage, on a state that starts from nothing.
            let total = std::mem::replace(&mut self.total, live);
            let prestress = self.prestress.take();
            let history = std::mem::replace(
                &mut self.history,
                [
                    vec![vec![]; total.parts.len()],
                    vec![vec![]; total.parts.len()],
                ],
            );
            let none = vec![false; self.active.len()];
            let mut changes = Changes::none(total.parts.len());
            let result = combination
                .loads
                .iter()
                .try_for_each(|&(case, factor)| {
                    let load = super::StageLoad {
                        case,
                        factor,
                        only_new: false,
                    };
                    self.load(&load, &none, &[], &mut changes)
                })
                .and_then(|()| self.step(config, [time; 2], &changes));
            self.spans
                .truncate(self.spans.len() - usize::from(result.is_ok()));
            live = std::mem::replace(&mut self.total, total);
            self.prestress = prestress;
            self.history = history;
            result?;
        }
        let track = combination.track(state, live)?;
        self.state(config, track, None)
    }

    /// With second order the loads act on the structure as it is, with its axial forces.
    fn combined_bent(
        &mut self,
        config: &mut Config<B>,
        state: &StageState,
        combination: &Combination,
        time: Real,
    ) -> EResult<StageState> {
        // Its factors are already in the state, and the tendons follow these loads.
        let scale = self.scale.take();
        let recorded = self.pulls.len();
        let none = vec![false; self.active.len()];
        let mut changes = Changes::none(self.job.parts.len());
        for &(case, factor) in &combination.loads {
            let load = super::StageLoad {
                case,
                factor,
                only_new: false,
            };
            self.load(&load, &none, &[], &mut changes)?;
        }
        if !combination.loads.is_empty() {
            self.step(config, [time; 2], &changes)?;
            self.spans.pop();
            self.pulls.truncate(recorded);
            for (p, state) in self.total.parts.iter().enumerate() {
                if state.is_some() && self.job.parts[p].ageing.is_some() {
                    self.history[0][p].pop();
                }
            }
        }
        let track = std::mem::replace(&mut self.total, state.total.clone());
        self.scale = scale;
        self.state(config, track, None)
    }
}

/// What holds a state.
struct Balance {
    reactions: Vec<Reaction>,
    equilibrium: EquilibriumReport,
    links: Vec<Option<[Real; 6]>>,
}

/// What one track needs to advance.
pub(super) struct Known<'k, 'a> {
    pub(super) job: &'k Job<'a>,
    pub(super) constant: &'k Constant,
    pub(super) ratios: &'k [Real],
    pub(super) settled: &'k [Real],
}

impl Known<'_, '_> {
    /// Adds to the twists at the corners what the moments have changed since the last time,
    /// between the elements that exist.
    fn turn(&self, track: &mut Track) -> EResult<()> {
        let mut now = BTreeMap::new();
        for &p in &self.constant.edged {
            if let Some(found) = self.constant.surface(self.job, p, track)? {
                let moments = found.points[1..].iter().map(|point| {
                    let [_, _, _, x, y, xy, ..] = point.resultants;
                    [x, y, xy]
                });
                let mut corners = [[0.0; 3]; 4];
                for (corner, moments) in corners.iter_mut().zip(moments) {
                    *corner = moments;
                }
                now.insert(found.id, corners);
            }
        }
        if now.is_empty() {
            track.corners = now;
            return Ok(());
        }
        let mut change = now.clone();
        for (id, corners) in &mut change {
            let Some(before) = track.corners.get(id) else {
                continue;
            };
            for (now, before) in corners.iter_mut().zip(before) {
                add(now, before, -1.0);
            }
        }
        let twists = self.job.edges.twists(&change);
        for (sum, more) in track.twist.iter_mut().zip(twists) {
            add(sum, &more, 1.0);
        }
        track.corners = now;
        Ok(())
    }

    /// Forces of the elements on the nodes, less all the loads: zero in equilibrium. The
    /// `added` displacements and strains count too.
    pub(super) fn unbalanced(
        &self,
        track: &Track,
        added: &[Option<(Vec<Real>, Strain)>],
    ) -> EResult<Vec<Real>> {
        let mut force: Vec<_> = track.nodal.iter().map(|f| -f).collect();
        for (p, state) in track.parts.iter().enumerate() {
            let Some(state) = state else { continue };
            let (part, fixed) = (&self.job.parts[p], &self.constant.fixed[p]);
            let (mut w, mut strain) = (state.w.clone(), state.strain);
            if let Some(Some((more, turned))) = added.get(p) {
                for ((w, more), index) in w.iter_mut().zip(more).zip(&fixed.location) {
                    *w += more + self.ratios[p] * self.settled[index.0 as usize];
                }
                for (sum, v) in strain.iter_mut().zip(turned) {
                    *sum += v;
                }
            }
            let mut internal = product(&fixed.stiffness, &w);
            if let Some(load) = part.strain_load(&strain) {
                let values = part.body.load_vector(&part.ctx(&fixed.coords), &load);
                for (f, v) in internal.iter_mut().zip(values.map_err(|e| part.named(e))?) {
                    *f -= v;
                }
            }
            for ((index, f), load) in fixed.location.iter().zip(internal).zip(&state.nodal) {
                force[index.0 as usize] += f - load;
            }
        }
        Ok(force)
    }

    pub(super) fn push(&self, force: &mut [Real], tendons: &[Option<Vec<Real>>]) {
        for (placed, forces) in self.constant.placed.iter().zip(tendons) {
            for (segment, tension) in placed.iter().zip(forces.iter().flatten()) {
                let location = &self.constant.fixed[segment.part].location;
                for (index, p) in location.iter().zip(&segment.nodal) {
                    force[index.0 as usize] -= tension * p;
                }
            }
        }
    }

    /// Finds the movements of a step. With `coupled`, the force of each stressed tendon follows
    /// them, less its relaxation, except in the tendons being jacked.
    fn advance<B: LinAlgBackend>(
        &self,
        config: &mut Config<B>,
        track: &mut Track,
        added: &mut [Option<(Vec<Real>, Strain)>],
        coupled: Option<(&[Vec<Real>], &[usize])>,
    ) -> EResult<()> {
        self.factorize(config, track)?;
        let Some((_, factor)) = &config.factor else {
            return Err(EngineError::new("ENG-E-0012", "Stages: no factorization."));
        };
        let base = self.unbalanced(track, added)?;
        let start = track.tendons.clone();
        let constraints = config.system.constraints();
        let solve = |tendons: &[Option<Vec<Real>>]| -> EResult<Vec<Real>> {
            let mut force = base.clone();
            self.push(&mut force, tendons);
            force.iter_mut().for_each(|f| *f = -*f);
            let rhs = constraints.project_force(&force)?;
            let rhs = DMat::new(rhs.len(), 1, rhs)?;
            let mut moved = constraints.expand(factor.solve(&rhs)?.values())?;
            for (u, s) in moved.iter_mut().zip(self.settled) {
                *u += s;
            }
            finite(&moved)?;
            Ok(moved)
        };
        let mut moved = solve(&track.tendons)?;
        if let Some((relaxed, jacked)) = coupled {
            let largest = start
                .iter()
                .flatten()
                .flatten()
                .fold(0.0, |m: Real, f| m.max(f.abs()));
            let mut settled = start.iter().all(Option::is_none);
            let mut before = Real::INFINITY;
            for _ in 0..200 {
                if settled {
                    break;
                }
                let mut change: Real = 0.0;
                for (t, forces) in track.tendons.iter_mut().enumerate() {
                    let (Some(forces), Some(first)) = (forces, &start[t]) else {
                        continue;
                    };
                    if jacked.contains(&t) {
                        continue;
                    }
                    let next = self.stretched(t, first, &relaxed[t], &moved);
                    for (force, next) in forces.iter_mut().zip(next) {
                        change = change.max((next - *force).abs());
                        *force = next;
                    }
                }
                moved = solve(&track.tendons)?;
                let size = track.tendons.iter().flatten().flatten();
                let size = size.fold(largest, |m: Real, f| m.max(f.abs()));
                // The last digits may keep moving by rounding.
                settled = change <= 1e-13 * size || (change <= 1e-10 * size && change >= before);
                before = change;
            }
            if !settled {
                return Err(EngineError::new(
                    "ENG-E-0007",
                    "The forces of the tendons do not settle: the structure is more flexible than its tendons. Model them as bars.",
                ));
            }
        }
        for (p, state) in track.parts.iter_mut().enumerate() {
            let (Some(state), Some((w, strain))) = (state, &mut added[p]) else {
                continue;
            };
            let location = &self.constant.fixed[p].location;
            for ((w, sum), index) in w.iter_mut().zip(&mut state.w).zip(location) {
                *w += self.ratios[p] * moved[index.0 as usize];
                *sum += *w;
            }
            for (sum, v) in state.strain.iter_mut().zip(strain) {
                *sum += *v;
            }
        }
        for (u, m) in track.u.iter_mut().zip(&moved) {
            *u += m;
        }
        Ok(())
    }

    /// Force of each segment of a tendon after a movement of the nodes.
    pub(super) fn stretched(
        &self,
        t: usize,
        first: &[Real],
        relaxed: &[Real],
        moved: &[Real],
    ) -> Vec<Real> {
        let tendon = &self.job.tendons[t];
        let placed = &self.constant.placed[t];
        let stretch: Vec<Real> = placed
            .iter()
            .map(|s| {
                let location = &self.constant.fixed[s.part].location;
                let work = location.iter().zip(&s.nodal);
                -work.map(|(i, p)| p * moved[i.0 as usize]).sum::<Real>()
            })
            .collect();
        let stiffness = tendon.area * tendon.modulus;
        let whole = stretch.iter().sum::<Real>() / placed.iter().map(|s| s.length).sum::<Real>();
        let each = first.iter().zip(relaxed).zip(placed.iter().zip(&stretch));
        each.map(|((force, relaxed), (s, stretch))| {
            let strain = if tendon.bonded {
                stretch / s.length
            } else {
                whole
            };
            force + stiffness * strain - relaxed
        })
        .collect()
    }

    fn factorize<B: LinAlgBackend>(&self, config: &mut Config<B>, track: &Track) -> EResult<()> {
        let key: Vec<_> = self.ratios.iter().map(|r| r.to_bits()).collect();
        if config
            .factor
            .as_ref()
            .is_some_and(|(known, _)| *known == key)
        {
            return Ok(());
        }
        let mut scaled = Vec::with_capacity(track.parts.len());
        for (p, state) in track.parts.iter().enumerate() {
            if state.is_some() {
                let k = &self.constant.fixed[p].stiffness;
                let values = k.values().iter().map(|v| v * self.ratios[p]).collect();
                scaled.push((p, DMat::new(k.rows(), k.cols(), values)?));
            }
        }
        let one = DMat::new(1, 1, vec![1.0])?;
        let mut blocks: Vec<(&[DofIndex], &DMat)> = scaled
            .iter()
            .map(|(p, k)| (self.constant.fixed[*p].location.as_slice(), k))
            .collect();
        blocks.extend(config.idle.iter().map(|i| (std::slice::from_ref(i), &one)));
        let matrix = config.system.tangent_with_blocks(&blocks)?;
        let factor = config.system.factorize_reduced(&matrix)?;
        config.factor = Some((key, factor));
        Ok(())
    }

    /// Reactions of the supports, and the balance of the whole structure.
    fn balance<B: LinAlgBackend>(&self, config: &Config<B>, track: &Track) -> EResult<Balance> {
        let map = &self.constant.map;
        let mut left = self.unbalanced(track, &[])?;
        // Moments that the axial forces add on the displaced structure.
        let mut bent = vec![0.0; left.len()];
        if self.job.second_order {
            for (p, (part, fixed)) in self.job.parts.iter().zip(&self.constant.fixed).enumerate() {
                let found = self.constant.bent(part, p, track)?;
                for (index, f) in fixed.location.iter().zip(found) {
                    bent[index.0 as usize] += f;
                }
                if let (Some(line), Some(found)) = (&fixed.line, self.constant.sideways(p, track)?)
                {
                    for (index, place) in line.location.iter().zip(&line.places) {
                        bent[index.0 as usize] += found[*place];
                    }
                }
            }
            for arm in self.arms(config, track, &left)? {
                for (index, f) in arm.location.iter().zip(&arm.force) {
                    bent[index.0 as usize] += f;
                }
            }
            add(&mut left, &bent, 1.0);
        }
        self.push(&mut left, &track.tendons);
        let constraints = config.system.constraints();
        let free = constraints.project_force(&left)?;
        let mut force = track.nodal.clone();
        for (state, fixed) in track.parts.iter().zip(&self.constant.fixed) {
            for (index, f) in fixed
                .location
                .iter()
                .zip(state.iter().flat_map(|s| &s.nodal))
            {
                force[index.0 as usize] += f;
            }
        }
        let mut size = left
            .iter()
            .chain(&force)
            .fold(1.0, |m: Real, f| m.max(f.abs()));
        for (placed, forces) in self.constant.placed.iter().zip(&track.tendons) {
            // A tendon balances itself, and its forces are larger than their sum.
            let forces = placed.iter().zip(forces.iter().flatten());
            for (s, f) in forces {
                size = s.nodal.iter().fold(size, |m, p| m.max((p * f).abs()));
            }
        }
        // Stiff parts leave a rounding of their own forces, larger than the loads.
        for (state, fixed) in track.parts.iter().zip(&self.constant.fixed) {
            if let Some(state) = state {
                let k = fixed.stiffness.values().chunks_exact(state.w.len());
                for row in k {
                    let sum: Real = row.iter().zip(&state.w).map(|(k, w)| (k * w).abs()).sum();
                    size = size.max(sum);
                }
            }
        }
        if let Some(worst) = free.iter().map(|f| f.abs()).reduce(Real::max) {
            if worst > 1e-7 * size {
                return Err(EngineError::new(
                    "ENG-E-0014",
                    format!("Stages: the forces do not balance: {worst:e} N or N·m is left of {size:e}. Check parts with very different stiffness."),
                ));
            }
        }
        let mut links = vec![None; self.constant.links.len()];
        if !config.on.is_empty() {
            // It brings also what the floors carry.
            left = constraints.carry(&left)?;
            for (&l, force) in config.on.iter().zip(config.system.link_forces(&left)?) {
                links[l] = Some(force);
            }
        }
        let floors = constraints.diaphragms().iter();
        for floor in floors.filter(|_| config.on.is_empty()) {
            let origin = map.coordinates(floor.master)?;
            let index = |node: NodeId, dof| -> EResult<usize> {
                Ok(map.global_index(node, dof)?.0 as usize)
            };
            for &node in &floor.slaves {
                let place = map.coordinates(node)?;
                let [x, y, turn] = [
                    left[index(node, Dof::Ux)?],
                    left[index(node, Dof::Uy)?],
                    left[index(node, Dof::Rz)?],
                ];
                left[index(floor.master, Dof::Ux)?] += x;
                left[index(floor.master, Dof::Uy)?] += y;
                left[index(floor.master, Dof::Rz)?] +=
                    turn + (place[0] - origin[0]) * y - (place[1] - origin[1]) * x;
            }
        }
        let mut reactions = Vec::new();
        for (i, value) in constraints.prescribed_values().iter().enumerate() {
            if value.is_some() {
                let (node, dof) = map.label(DofIndex(i as u32))?;
                reactions.push(Reaction {
                    node,
                    dof,
                    value: left[i],
                });
            }
        }
        if self.job.second_order {
            add(&mut force, &bent, -1.0);
        }
        let equilibrium = equilibrium(&config.system, &force, &reactions, [0.0; 3])?;
        Ok(Balance {
            reactions,
            equilibrium,
            links,
        })
    }
}
