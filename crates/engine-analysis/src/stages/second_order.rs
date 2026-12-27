//! Second order: the axial forces of each moment act on the displaced structure.
//!
//! A part adds `Kg(N) d` to its forces on the nodes. `N` is the axial force of the part and of
//! the tendons inside it, and `d` the displacement of its nodes from the design position, less
//! the rotations that a straight new member did not take from them. In a spatial member the
//! moments, shears, and torsion of both also act, so that it can turn over sideways. A spring
//! between two separated nodes pulls along the line that joins them.
use super::combine::add;
use super::hosts::{dot, minus, Bending};
use super::parts::{product, Body, Fixed, Part, Strain};
use super::read::held_ends;
use super::solve::{Config, Constant, Known, PartState, Track};
use super::{invalid, Placement};
use crate::cuts::cross;
use crate::finite;
use engine_contracts::{Element, GeometricOutput, MemberLoad, SectionReference};
use engine_core::math;
use engine_core::{Dof, DofIndex, EResult, EngineError, Real};
use engine_linalg::{DMat, LinAlgBackend, SymFactorization};

/// Greatest change of a term of Kg, over the greatest one, that keeps a factor.
const STALE: Real = 0.01;
const CORRECTIONS: usize = 200;

/// Factor of `Σ r K₀ + Kg` and what it was made with.
pub(super) struct Factored {
    ratios: Vec<u64>,
    kg: Vec<Real>,
    factor: Box<dyn SymFactorization>,
    /// Directions in which the structure is unstable.
    negative: usize,
}

/// Geometric stiffness on some displacements.
pub(super) struct Geometric<'c> {
    /// The part, if they are its own ones.
    pub(super) part: Option<usize>,
    pub(super) location: &'c [DofIndex],
    pub(super) kg: DMat,
    /// Its forces there.
    pub(super) force: Vec<Real>,
}

/// What the second order of a part needs.
pub(super) struct Bend {
    /// Displacements and loads whose axial force is that of the part with its tendons.
    reference: Vec<Real>,
    loads: Vec<MemberLoad>,
    /// Displacements of the part alone, and what its tendons push on it.
    own: Vec<Real>,
    inside: Vec<MemberLoad>,
    /// Displacements that it acts on.
    moved: Vec<Real>,
}

/// Displacements of a member whose axial force is one along a segment and zero elsewhere.
/// `loads` are what a unit tension of the segment does to the member.
pub(super) fn along_member(
    part: &Part<'_>,
    element: &dyn Element,
    fixed: &Fixed,
    loads: &[MemberLoad],
) -> EResult<Vec<Real>> {
    let ctx = part.ctx(&fixed.coords);
    let span = element.span(&ctx)?;
    let [a, b] = span[..] else {
        return Err(part.named(invalid("a tendon needs a member with two ends.")));
    };
    let axis = minus(b, a);
    let length = math::sqrt(dot(axis, axis));
    let axis = axis.map(|v| v / length);
    // With the ends held, the pull leaves in the member its share of the length, uniform.
    let mut left = 0.0;
    for load in loads {
        if let MemberLoad::Point {
            position, force, ..
        } = load
        {
            left -= position * dot(*force, axis);
        }
    }
    let unit = product(&fixed.stiffness, &fixed.expansion);
    let dofs = element.dofs_per_node();
    let mut rigidity = 0.0;
    for (force, dof) in unit[dofs.len()..].iter().zip(dofs) {
        if dof.index() < 3 {
            rigidity += force * axis[dof.index()];
        }
    }
    let mut found = held_ends(part, element, fixed, loads)?;
    for (u, x) in found.iter_mut().zip(&fixed.expansion) {
        *u = left / rigidity * x - *u;
    }
    finite(&found)?;
    Ok(found)
}

/// `∫ (∂N/∂s)ᵀ (∂N/∂s) ds` of each translation along a chord, from the shares of the corners at
/// its start, middle, and end. A share is at most quadratic along a chord.
pub(super) fn along_surface(shares: &[Vec<Real>], length: Real, dofs: &[Dof]) -> EResult<DMat> {
    let [start, middle, end] = shares else {
        return Err(invalid("a chord needs three points."));
    };
    let size = start.len() * dofs.len();
    let mut k = vec![0.0; size * size];
    let slope: Vec<_> = start.iter().zip(end).map(|(a, b)| b - a).collect();
    let turn: Vec<_> = (0..start.len())
        .map(|i| 4.0 * (start[i] + end[i] - 2.0 * middle[i]))
        .collect();
    for i in 0..start.len() {
        for j in 0..start.len() {
            let value = (slope[i] * slope[j] + turn[i] * turn[j] / 12.0) / length;
            for (axis, dof) in dofs.iter().enumerate() {
                if dof.index() < 3 {
                    k[(i * dofs.len() + axis) * size + j * dofs.len() + axis] = value;
                }
            }
        }
    }
    DMat::new(size, size, k)
}

/// What separates the displacements of the nodes of a new part from its own position. A member
/// at the design position is straight between its ends, so it does not take the rotations that
/// its nodes had, and its joints start on that line.
pub(super) fn born(
    part: &Part<'_>,
    fixed: &Fixed,
    placement: Placement,
    u: &[Real],
) -> EResult<Vec<Real>> {
    let mut born = vec![0.0; fixed.location.len()];
    let Body::Member(element) = part.body else {
        return Ok(born);
    };
    let [a, b, ..] = fixed.coords[..] else {
        return Ok(born);
    };
    let axis = minus(b, a);
    let square = dot(axis, axis);
    if placement == Placement::Deformed || square == 0.0 {
        return Ok(born);
    }
    let dofs = element.dofs_per_node();
    let shift = |node: usize| {
        let mut shift = [0.0; 3];
        for (index, dof) in fixed.location[node * dofs.len()..].iter().zip(dofs) {
            if dof.index() < 3 {
                shift[dof.index()] = u[index.0 as usize];
            }
        }
        shift
    };
    let first = shift(0);
    let apart = minus(shift(1), first);
    let turn = cross(axis, apart).map(|v| v / square);
    let stretch = dot(apart, axis) / square;
    for (node, place) in fixed.coords.iter().enumerate() {
        let arm = minus(*place, a);
        let turned = cross(turn, arm);
        for (k, dof) in dofs.iter().enumerate() {
            let i = dof.index();
            let own = if i < 3 {
                first[i] + turned[i] + stretch * arm[i]
            } else {
                turn[i - 3]
            };
            let entry = node * dofs.len() + k;
            born[entry] = u[fixed.location[entry].0 as usize] - own;
        }
    }
    // The ends are where their nodes are, without rounding.
    for node in 0..2 {
        for (k, dof) in dofs.iter().enumerate() {
            if dof.index() < 3 {
                born[node * dofs.len() + k] = 0.0;
            }
        }
    }
    Ok(born)
}

impl Bend {
    /// Of a part in a state; none if it is not there.
    pub(super) fn of(
        constant: &Constant,
        part: &Part<'_>,
        p: usize,
        track: &Track,
    ) -> EResult<Option<Self>> {
        let Some(state) = &track.parts[p] else {
            return Ok(None);
        };
        let (mut reference, mut inside) = (state.w.clone(), vec![]);
        for (placed, forces) in constant.placed.iter().zip(&track.tendons) {
            for (segment, force) in placed.iter().zip(forces.iter().flatten()) {
                if let (true, Bending::Member(unit)) = (segment.part == p, &segment.bend) {
                    for (sum, v) in reference.iter_mut().zip(unit) {
                        *sum += force * v;
                    }
                    for load in &segment.loads {
                        inside.push(load.scaled(*force)?);
                    }
                }
            }
        }
        let mut loads = state.loads.clone();
        loads.extend(part.strain_load(&state.strain));
        let location = constant.fixed[p].location.iter();
        let moved = location
            .zip(&state.born)
            .map(|(i, born)| track.u[i.0 as usize] - born);
        Ok(Some(Self {
            reference,
            loads,
            own: state.w.clone(),
            inside,
            moved: moved.collect(),
        }))
    }

    fn sections(&self) -> SectionReference<'_> {
        SectionReference {
            displacements: &self.own,
            loads: &self.loads,
            inside: &self.inside,
        }
    }

    /// What the second order adds to the ends and stations of a member.
    pub(super) fn recover(
        &self,
        part: &Part<'_>,
        element: &dyn Element,
        fixed: &Fixed,
        stations: &[Real],
    ) -> EResult<GeometricOutput> {
        let reference = (self.reference.as_slice(), self.loads.as_slice());
        let ctx = part.ctx(&fixed.coords);
        let mut found = element
            .geometric_recover(&ctx, reference, &self.moved, &[], stations)?
            .ok_or_else(|| no_geometric(part))?;
        let lateral = element.lateral_recover(&ctx, &self.sections(), &self.moved, stations)?;
        if let Some(more) = lateral {
            add(
                &mut found.added.end_forces_local,
                &more.end_forces_local,
                1.0,
            );
            for (sum, more) in found.added.stations.iter_mut().zip(more.stations) {
                add(&mut sum.forces_local, &more.forces_local, 1.0);
            }
        }
        Ok(found)
    }
}

fn no_geometric(part: &Part<'_>) -> EngineError {
    part.named(EngineError::new(
        "ENG-E-0013",
        "Stages: this part has no geometric stiffness, so it cannot be in a run with second order.",
    ))
}

impl Constant {
    /// Forces of a part on its nodes that come from the second order.
    pub(super) fn bent(&self, part: &Part<'_>, p: usize, track: &Track) -> EResult<Vec<Real>> {
        let Some(bend) = Bend::of(self, part, p, track)? else {
            return Ok(vec![]);
        };
        Ok(product(
            &self.geometric(part, p, track, &bend)?,
            &bend.moved,
        ))
    }

    /// Geometric stiffness of a spring by the line between its nodes, and what moves them.
    fn slanted(&self, p: usize, track: &Track) -> EResult<Option<(DMat, Vec<Real>)>> {
        let fixed = &self.fixed[p];
        let (Some(line), Some(state)) = (&fixed.line, &track.parts[p]) else {
            return Ok(None);
        };
        let forces = product(&fixed.stiffness, &state.w);
        let tension: Real = forces.iter().zip(&line.pull).map(|(f, n)| f * n).sum();
        let values = line.unit.values().iter().map(|v| v * tension).collect();
        let size = line.location.len();
        let moved = line.location.iter().map(|i| track.u[i.0 as usize]);
        Ok(Some((DMat::new(size, size, values)?, moved.collect())))
    }

    /// Forces of a spring on the translations of its two nodes that come from the turn of the
    /// line between them.
    pub(super) fn sideways(&self, p: usize, track: &Track) -> EResult<Option<Vec<Real>>> {
        let (Some(line), Some((kg, moved))) = (&self.fixed[p].line, self.slanted(p, track)?) else {
            return Ok(None);
        };
        let mut all = vec![0.0; 2 * line.dofs.len()];
        for (place, f) in line.places.iter().zip(product(&kg, &moved)) {
            all[*place] = f;
        }
        Ok(Some(all))
    }

    fn geometric(&self, part: &Part<'_>, p: usize, track: &Track, bend: &Bend) -> EResult<DMat> {
        let ctx = part.ctx(&self.fixed[p].coords);
        let found = match part.body {
            Body::Member(e) => {
                e.loaded_geometric_stiffness(&ctx, &bend.reference, &[], &bend.loads)
            }
            Body::Surface(e) => {
                e.loaded_geometric_stiffness(&ctx, &bend.reference, &[], &bend.loads)
            }
        };
        let found = found.map_err(|e| part.named(e))?;
        let found = found.ok_or_else(|| no_geometric(part))?;
        let mut values = found.values().to_vec();
        if let Body::Member(e) = part.body {
            let lateral = e.lateral_stiffness(&ctx, &bend.sections());
            if let Some(more) = lateral.map_err(|e| part.named(e))? {
                add(&mut values, more.values(), 1.0);
            }
        }
        for (placed, forces) in self.placed.iter().zip(&track.tendons) {
            for (segment, force) in placed.iter().zip(forces.iter().flatten()) {
                if let (true, Bending::Surface(unit)) = (segment.part == p, &segment.bend) {
                    for (sum, v) in values.iter_mut().zip(unit.values()) {
                        *sum += force * v;
                    }
                }
            }
        }
        DMat::new(found.rows(), found.cols(), values)
    }
}

/// Where the forces of the tendons come from in a step.
pub(super) enum Tension<'t> {
    /// They follow the strain, less their relaxation, except in the tendons being jacked.
    Follows(&'t [Vec<Real>], &'t [usize]),
    /// Given.
    Known(&'t [Option<Vec<Real>>]),
}

impl Known<'_, '_> {
    /// `Kg` of every part that is there.
    fn geometric(&self, track: &Track) -> EResult<Vec<Geometric<'_>>> {
        let mut found = Vec::with_capacity(self.job.parts.len());
        for (p, part) in self.job.parts.iter().enumerate() {
            let Some(bend) = Bend::of(self.constant, part, p, track)? else {
                continue;
            };
            let fixed = &self.constant.fixed[p];
            let kg = self.constant.geometric(part, p, track, &bend)?;
            found.push(Geometric {
                part: Some(p),
                location: &fixed.location,
                force: product(&kg, &bend.moved),
                kg,
            });
            if let (Some(line), Some((kg, moved))) = (&fixed.line, self.constant.slanted(p, track)?)
            {
                found.push(Geometric {
                    part: None,
                    location: &line.location,
                    force: product(&kg, &moved),
                    kg,
                });
            }
        }
        Ok(found)
    }

    /// Finds the movements of a step with the axial forces at its end, and checks that the
    /// structure is stable then. `when` says the moment.
    pub(super) fn advance_bent<B: LinAlgBackend>(
        &self,
        config: &mut Config<B>,
        track: &mut Track,
        added: &mut [Option<(Vec<Real>, Strain)>],
        tension: &Tension<'_>,
        when: &str,
    ) -> EResult<()> {
        let mut moved = self.settled.to_vec();
        let before = self.energy(track);
        let mut last = Real::INFINITY;
        let mut stale = STALE;
        for _ in 0..CORRECTIONS {
            let next = self.trial(track, added, &moved, tension);
            let mut left = self.unbalanced(&next, &[])?;
            let mut kg = self.geometric(&next)?;
            kg.extend(self.arms(config, &next, &left)?);
            self.renew(config, &kg, stale).map_err(|e| at(when, e))?;
            for found in &kg {
                for (index, f) in found.location.iter().zip(&found.force) {
                    left[index.0 as usize] += f;
                }
            }
            self.push(&mut left, &next.tendons);
            left.iter_mut().for_each(|f| *f = -*f);
            let Some(made) = &config.bent else {
                return Err(EngineError::new("ENG-E-0012", "Stages: no factorization."));
            };
            let constraints = config.system.constraints();
            let rhs = constraints.project_force(&left)?;
            let step = made.factor.solve(&DMat::new(rhs.len(), 1, rhs.clone())?)?;
            let step = step.values();
            let work: Real = step.iter().zip(&rhs).map(|(u, f)| u * f).sum();
            for (u, m) in moved.iter_mut().zip(constraints.expand(step)?) {
                *u += m;
            }
            finite(&moved)?;
            let energy = before.max(self.energy(&next));
            let size = if work == 0.0 {
                0.0
            } else {
                math::sqrt((work / energy).abs())
            };
            // The last digits may keep moving by rounding.
            if size <= 1e-13 || (size <= 1e-9 && size > 0.1 * last) {
                if made.negative > 0 {
                    return Err(buckles(when, made.negative));
                }
                *track = self.trial(track, added, &moved, tension);
                for (p, added) in added.iter_mut().enumerate() {
                    if let Some((w, _)) = added {
                        *w = self.change(p, w, &moved);
                    }
                }
                return Ok(());
            }
            // Slow with an old factor: from here on, always with the forces of the moment.
            if size > 0.5 * last {
                stale = 0.0;
            }
            last = size;
        }
        match &config.bent {
            Some(made) if made.negative > 0 => Err(buckles(when, made.negative)),
            _ => Err(EngineError::new(
                "ENG-E-0007",
                format!(
                    "{when}, the deflections do not settle with the forces that they cause: the structure is about to buckle, or it is more flexible than its tendons. Brace it, stiffen it, or load it less."
                ),
            )),
        }
    }

    /// Elastic energy of the parts, twice.
    fn energy(&self, track: &Track) -> Real {
        let each = track.parts.iter().zip(&self.constant.fixed);
        each.flat_map(|(state, fixed)| {
            let state = state.as_ref()?;
            let force = product(&fixed.stiffness, &state.w);
            Some(force.iter().zip(&state.w).map(|(f, w)| f * w).sum::<Real>())
        })
        .sum()
    }

    /// The state after some movements.
    fn trial(
        &self,
        track: &Track,
        added: &[Option<(Vec<Real>, Strain)>],
        moved: &[Real],
        tension: &Tension<'_>,
    ) -> Track {
        let mut next = track.clone();
        for (u, m) in next.u.iter_mut().zip(moved) {
            *u += m;
        }
        for (p, state) in next.parts.iter_mut().enumerate() {
            let (Some(state), Some((w, strain))) = (state, &added[p]) else {
                continue;
            };
            let change = self.change(p, w, moved);
            for (sum, v) in state.w.iter_mut().zip(change) {
                *sum += v;
            }
            for (sum, v) in state.strain.iter_mut().zip(strain) {
                *sum += v;
            }
        }
        match tension {
            Tension::Known(forces) => next.tendons = forces.to_vec(),
            Tension::Follows(relaxed, jacked) => {
                for (t, forces) in next.tendons.iter_mut().enumerate() {
                    if let (Some(forces), Some(first), false) =
                        (forces, &track.tendons[t], jacked.contains(&t))
                    {
                        *forces = self.stretched(t, first, &relaxed[t], moved);
                    }
                }
            }
        }
        next
    }

    /// Change of the elastic displacement of a part.
    fn change(&self, p: usize, added: &[Real], moved: &[Real]) -> Vec<Real> {
        let location = &self.constant.fixed[p].location;
        let each = added.iter().zip(location);
        each.map(|(w, i)| w + self.ratios[p] * moved[i.0 as usize])
            .collect()
    }

    /// Factors `Σ r K₀ + Kg` unless the last factor still serves.
    fn renew<B: LinAlgBackend>(
        &self,
        config: &mut Config<B>,
        kg: &[Geometric<'_>],
        stale: Real,
    ) -> EResult<()> {
        let ratios: Vec<_> = self.ratios.iter().map(|r| r.to_bits()).collect();
        let terms: Vec<_> = kg
            .iter()
            .flat_map(|g| g.kg.values().iter().copied())
            .collect();
        if let Some(made) = &config.bent {
            if made.ratios == ratios && made.kg.len() == terms.len() {
                let (mut change, mut greatest): (Real, Real) = (0.0, 0.0);
                for (now, old) in terms.iter().zip(&made.kg) {
                    change = change.max((now - old).abs());
                    greatest = greatest.max(now.abs());
                }
                if change <= stale * greatest {
                    return Ok(());
                }
            }
        }
        let (factor, negative) = self.factored(config, kg, 1.0)?;
        config.bent = Some(Factored {
            ratios,
            kg: terms,
            factor,
            negative,
        });
        Ok(())
    }

    /// Factor of `Σ r K₀ + share · Kg` and in how many directions it is unstable.
    fn factored<B: LinAlgBackend>(
        &self,
        config: &mut Config<B>,
        kg: &[Geometric<'_>],
        share: Real,
    ) -> EResult<(Box<dyn SymFactorization>, usize)> {
        let mut sums = Vec::with_capacity(kg.len());
        for found in kg {
            let values = found.kg.values().iter().map(|v| share * v).collect();
            let mut sum = DMat::new(found.kg.rows(), found.kg.cols(), values)?;
            if let Some(p) = found.part {
                let k = &self.constant.fixed[p].stiffness;
                let each = k.values().iter().zip(sum.values());
                let values = each.map(|(k, kg)| self.ratios[p] * k + kg).collect();
                sum = DMat::new(k.rows(), k.cols(), values)?;
            }
            sums.push((found.location, sum));
        }
        let one = DMat::new(1, 1, vec![1.0])?;
        let mut blocks: Vec<(&[DofIndex], &DMat)> =
            sums.iter().map(|(location, k)| (*location, k)).collect();
        blocks.extend(config.idle.iter().map(|i| (std::slice::from_ref(i), &one)));
        let matrix = config.system.tangent_with_blocks(&blocks)?;
        let factor = config.system.factorize_tangent(&matrix, &mut || Ok(()))?;
        let (_, negative, _) = factor.info().inertia.ok_or_else(|| {
            EngineError::new(
                "ENG-E-0013",
                "Stages: second order needs a solver that gives the inertia.",
            )
        })?;
        Ok((factor, negative))
    }

    /// Part of the axial forces of now that this stiffness can hold; none if it is all of them.
    pub(super) fn held_share<B: LinAlgBackend>(
        &self,
        config: &mut Config<B>,
        track: &Track,
    ) -> EResult<Option<Real>> {
        let mut kg = self.geometric(track)?;
        kg.extend(self.arms(config, track, &self.unbalanced(track, &[])?)?);
        let mut stands = |share| match self.factored(config, &kg, share) {
            Ok((_, negative)) => Ok(negative == 0),
            Err(e) if e.code == "ENG-E-0006" => Ok(false),
            Err(e) => Err(e),
        };
        if stands(1.0)? {
            return Ok(None);
        }
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..14 {
            let middle = (low + high) / 2.0;
            *if stands(middle)? { &mut low } else { &mut high } = middle;
        }
        Ok(Some(low))
    }
}

fn at(when: &str, mut e: EngineError) -> EngineError {
    e.message = format!("{when}: {}", e.message);
    e
}

fn buckles(when: &str, modes: usize) -> EngineError {
    EngineError::new(
        "ENG-E-0006",
        format!(
            "{when}, the structure buckles under its own axial forces and moments, in {modes} mode{}. Brace it, stiffen it, or load it later or less.",
            if modes == 1 { "" } else { "s" }
        ),
    )
}

/// A new state without forces.
pub(super) fn unloaded(size: usize, born: Vec<Real>) -> PartState {
    PartState {
        w: vec![0.0; size],
        strain: [0.0; 6],
        loads: vec![],
        nodal: vec![0.0; size],
        born,
    }
}
