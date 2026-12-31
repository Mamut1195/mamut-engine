//! Members that crack with a slab: their curvature at some places, from the forces there, and
//! the matrix and the loads that it leaves them.
use super::deflections::{balance, opened, past, turning, Base};
use super::*;
use crate::concrete_deflections::curves;
use crate::concrete_line::{axes, changes, section_at};
use crate::concrete_slab_deflections::State;
use engine_contracts::MemberLoad;
use engine_core::math;
use engine_design::section::{Section, Stiffening};
use engine_elements_frame::{AddedCurvature, BentEnds};
use engine_linalg::DMat;

/// Two places of Gauss in each cell, no longer than the section is deep up to `CELLS`.
const GAUSS: f64 = 0.577_350_269_189_625_8;
const CELLS: f64 = 12.0;
/// Values of each place in a round: two curvatures and its axial force.
pub(super) const CURVATURES: usize = 2;

/// Member as the analysis has it, with the places where it is looked at.
pub(super) struct Beam<'a> {
    pub id: u32,
    member: &'a Member,
    /// Place in the list of contributions.
    index: usize,
    axes: [[f64; 3]; 2],
    arms: [[f64; 3]; 2],
    /// Curvature for a unit moment about local y and z.
    elastic: [f64; 2],
    /// Position of each place, x/L, in order.
    positions: Vec<f64>,
    /// Length, m, and check of `members` of each one.
    places: Vec<(f64, usize)>,
}

/// Section of a check at the time of a state.
pub(super) struct Fiber {
    section: Section,
    /// Without creep: the cracks open when the load comes.
    fresh: Section,
    stiffening: Stiffening,
    /// Curvatures without cracks for a unit moment about each axis, in rows.
    whole: [[f64; 2]; 2],
}

/// How a member bends at a place.
#[derive(Clone, Copy)]
pub(super) struct Bent {
    secant: [[f64; 2]; 2],
    free: [f64; 2],
    /// Share of the cracks of each face: +y κ, −y κ, +z κ, −z κ.
    pub cracked: [f64; 4],
}

/// Forces at a place: bending, and axial.
pub(super) type Seen = ([f64; 2], f64);

/// A member in a round, and what its forces come from.
pub(super) struct Softened {
    ends: BentEnds,
    pub contribution: ElementContribution,
}

/// Adds where the moments of a load change their expression.
fn corners(load: &MemberLoad, cuts: &mut Vec<f64>) {
    match load {
        MemberLoad::Point { position, .. } => cuts.push(*position),
        MemberLoad::Trapezoidal { start, end, .. } => cuts.extend([*start, *end]),
        MemberLoad::Eccentric { load, .. } => corners(load, cuts),
        _ => {}
    }
}

fn size([a, b]: [f64; 2]) -> f64 {
    math::hypot(a, b)
}

fn times(k: [[f64; 2]; 2], v: [f64; 2]) -> [f64; 2] {
    k.map(|row| row[0] * v[0] + row[1] * v[1])
}

impl Bent {
    /// Its curvature along a moment, without what bends it with none.
    pub fn along(&self, moment: [f64; 2]) -> [f64; 2] {
        let size = size(moment);
        if size == 0.0 {
            return [0.0; 2];
        }
        let bent = times(self.secant, moment);
        let work = (bent[0] * moment[0] + bent[1] * moment[1]) / size;
        moment.map(|m| work * m / size)
    }
}

impl<'a> Beam<'a> {
    pub fn new(
        e: &input::Execution,
        options: &Options,
        base: &'a Base,
        built: &[Built],
        id: u32,
    ) -> Result<Self, Failure> {
        let missing = || EngineError::new("ENG-E-0012", "Validation missed a member.");
        let at = base.members.iter().position(|m| m.id.0 == id);
        let at = at.ok_or_else(missing)?;
        let member = &base.members[at];
        let [_, y, z] = axes(e, at)?;
        let value = |name: &str| member.params.scalars.get(name).copied();
        let (Some(modulus), Some(iy), Some(iz)) = (value("E"), value("Iy"), value("Iz")) else {
            return Err(missing().into());
        };
        let length = length(e, Bar::Member(id, at))?;
        // Moments have a corner under a point load.
        let mut cuts = changes(options, id);
        for load in member.loads.iter().flatten() {
            corners(load, &mut cuts);
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        let (mut positions, mut places) = (vec![], vec![]);
        for cut in cuts.windows(2) {
            let [from, to] = [cut[0], cut[1]];
            let check = section_at(options, id, (from + to) / 2.0, curves).ok_or_else(missing)?;
            let section = built[check].service.as_ref().ok_or_else(missing)?;
            let shape = section.shape().properties();
            let depth = math::sqrt(12.0 * shape.iy.max(shape.iz) / shape.area);
            let cells = ((to - from) * length / depth).ceil().clamp(1.0, CELLS);
            let half = (to - from) / cells / 2.0;
            for cell in 0..cells as usize {
                let middle = from + half * (2.0 * cell as f64 + 1.0);
                for side in [-GAUSS, GAUSS] {
                    positions.push(middle + side * half);
                    places.push((half * length, check));
                }
            }
        }
        Ok(Self {
            id,
            member,
            // Those of the members go first, in their order.
            index: base.members[..at].iter().filter(|m| assembled(m)).count(),
            axes: [y, z],
            arms: e.elements[at].offsets,
            elastic: [1.0 / (modulus * iy), 1.0 / (modulus * iz)],
            positions,
            places,
        })
    }

    pub fn checks(&self) -> impl Iterator<Item = usize> + '_ {
        self.places.iter().map(|(_, check)| *check)
    }

    pub fn index(&self) -> usize {
        self.index
    }

    /// Its loads and their equivalent on the nodes, under the terms of a load.
    pub fn loads(
        &self,
        e: &input::Execution,
        base: &Base,
        terms: &[(usize, f64)],
    ) -> Result<(Vec<MemberLoad>, Vec<f64>), Failure> {
        let mut inside = Vec::new();
        let mut nodes = vec![0.0; 12];
        for &(case, factor) in terms {
            for load in &self.member.loads[case] {
                inside.push(load.scaled(factor)?);
            }
            let name = &e.model.cases[case].name;
            let own = base.contributions[self.index].loads.iter();
            for load in own.filter(|load| load.case.0 == *name) {
                for (sum, value) in nodes.iter_mut().zip(&load.values) {
                    *sum += factor * value;
                }
            }
        }
        Ok((inside, nodes))
    }

    /// The member with its cracks. `loaded` are the moments that its loads would give it
    /// between two hinges, and `case` the one that takes the free curvature, with its factor.
    pub fn softened(
        &self,
        base: &Base,
        bent: &[Bent],
        loaded: &[[f64; 2]],
        case: (&str, f64),
    ) -> Result<Softened, EngineError> {
        let mut added = AddedCurvature::default();
        let places = self.positions.iter().zip(&self.places);
        for ((&at, (length, _)), (bent, loaded)) in places.zip(bent.iter().zip(loaded)) {
            let mut secant = bent.secant;
            for (axis, elastic) in self.elastic.into_iter().enumerate() {
                secant[axis][axis] -= elastic;
            }
            added.add((at, *length), secant, bent.free, *loaded);
        }
        let own = &base.contributions[self.index];
        let ends = BentEnds::new(&own.stiffness, self.axes, self.arms, &added)?;
        let mut contribution = own.clone();
        contribution.stiffness = ends.stiffness(&own.stiffness)?;
        for load in &mut contribution.loads {
            load.values = ends.load(&load.values);
        }
        let (name, factor) = case;
        contribution.loads.push(ElementLoad {
            case: CaseRef(name.into()),
            values: ends.free_load().iter().map(|v| v / factor).collect(),
        });
        Ok(Softened { ends, contribution })
    }

    /// Moments and axial force at some places for some displacements of its element.
    fn forces(
        &self,
        base: &Base,
        moved: &[f64],
        loads: &[MemberLoad],
        positions: &[f64],
    ) -> Result<Vec<Seen>, EngineError> {
        let coords = self.member.nodes.iter().map(|n| base.map.coordinates(*n));
        let coords = coords.collect::<Result<Vec<_>, _>>()?;
        let ctx = ElementCtx {
            dim: self.member.dim,
            coords: &coords,
            params: &self.member.params,
        };
        let element = &self.member.element;
        let found = element.recover(&ctx, moved, &[], loads, positions)?;
        let places = found.stations.iter().map(|s| {
            let f = &s.forces_local;
            ([f[4], f[5]], f[0])
        });
        Ok(places.collect())
    }

    /// The same under the displacements of all the model, with its cracks.
    pub fn cracked_forces(
        &self,
        base: &Base,
        softened: &Softened,
        moved: &[f64],
        (inside, nodes): &(Vec<MemberLoad>, Vec<f64>),
    ) -> Result<Vec<Seen>, EngineError> {
        let own = &softened.contribution.location;
        let own: Vec<_> = own.iter().map(|d| moved[d.0 as usize]).collect();
        let seen = softened.ends.seen(&own, nodes);
        self.forces(base, &seen, inside, &self.positions)
    }

    /// Moments at each place that its loads would give it between two hinges.
    pub fn between_hinges(
        &self,
        base: &Base,
        inside: &[MemberLoad],
    ) -> Result<Vec<[f64; 2]>, EngineError> {
        let still = [0.0; 12];
        let own = self.forces(base, &still, inside, &self.positions)?;
        let ends = self.forces(base, &still, inside, &[0.0, 1.0])?;
        let line = |at: f64, axis: usize| ends[0].0[axis] * (1.0 - at) + ends[1].0[axis] * at;
        let places = own.iter().zip(&self.positions);
        Ok(places
            .map(|((moment, _), at)| [0, 1].map(|axis| moment[axis] - line(*at, axis)))
            .collect())
    }
}

impl Fiber {
    pub fn new(
        options: &Options,
        input: &Input,
        choice: &Choice,
        state: &State,
    ) -> Result<Self, Failure> {
        let missing = || EngineError::new("ENG-E-0012", "A member has no section to bend.");
        let late = Choice {
            creep: state.creep,
            ..choice.clone()
        };
        let service = |choice: &Choice| options.build(input, choice)?.service.ok_or_else(missing);
        let (section, fresh) = (service(&late)?, service(choice)?);
        let stiffening = input.service.as_ref().and_then(|s| s.0.stiffening());
        let stiffening = state.stiffening(stiffening.ok_or_else(missing)?);
        let mut own = Self {
            section,
            fresh,
            stiffening,
            whole: [[0.0; 2]; 2],
        };
        let still = own.curvature([0.0; 3], 0.0, false)?;
        let [y, z] = [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|f| own.curvature(f, 0.0, false));
        let (y, z) = (y?, z?);
        own.whole = [0, 1].map(|i| [y[i] - still[i], z[i] - still[i]]);
        Ok(own)
    }

    fn curvature(
        &self,
        force: [f64; 3],
        cracked: f64,
        shrinks: bool,
    ) -> Result<[f64; 2], EngineError> {
        let mut stiffening = self.stiffening;
        if !shrinks {
            stiffening.shrinkage = 0.0;
        }
        let state = self.section.mean_state_with(force, &stiffening, cracked)?;
        Ok([state.strains[1], state.strains[2]])
    }

    /// How it bends where the last round gave it a curvature, along its moment, and an axial
    /// force. `open` has the cracks that it already had. As in a slab, a pull only opens
    /// cracks; a compression also closes them. `close` is a moment near the one that balances it.
    pub fn bend(
        &self,
        (seen, axial): Seen,
        open: [f64; 4],
        close: f64,
    ) -> Result<Bent, EngineError> {
        let asked = size(seen);
        let along = if asked > 0.0 {
            seen.map(|v| v / asked)
        } else {
            [1.0, 0.0]
        };
        let pressed = axial.min(0.0);
        let force = |m: f64| [pressed, along[0] * m, along[1] * m];
        let soft = times(self.whole, along);
        let elastic = along[0] * soft[0] + along[1] * soft[1];
        // Faces that each sense of the moment stretches, with how much over the most stretched
        // one. A moment between two axes turns from one face to the other little by little.
        let largest = soft[0].abs().max(soft[1].abs());
        let faces = |m: f64| {
            [0, 1].map(|axis| {
                let place = 2 * axis + usize::from(soft[axis] * m < 0.0);
                (place, soft[axis].abs() / largest)
            })
        };
        let cracks = |m: f64| -> Result<f64, EngineError> {
            let force = [axial, along[0] * m, along[1] * m];
            let pulled = self.fresh.whole_tension(force)?;
            let before = faces(m).map(|(face, part)| part * open[face]);
            let own = opened(&self.stiffening, pulled);
            Ok(own.max(before[0]).max(before[1]))
        };
        let still = self.curvature(force(0.0), 0.0, false)?;
        // What the cracks add to the curvature.
        let added = |m: f64| -> Result<[f64; 2], EngineError> {
            let share = cracks(m)?;
            if share == 0.0 {
                return Ok([0.0; 2]);
            }
            let bent = self.section.service_state(force(m))?.strains;
            Ok([0, 1].map(|i| share * (bent[i + 1] - still[i] - soft[i] * m)))
        };
        let work = |added: [f64; 2]| along[0] * added[0] + along[1] * added[1];
        let m = balance(asked, (close, asked / elastic), |m| match added(m) {
            Ok(added) => Ok(Some(elastic * m + work(added).max(0.0))),
            Err(error) if error.code == "ENG-E-0007" => Ok(None),
            Err(error) => Err(error),
        })?;
        let mut cracked = open;
        let own = cracks(m)?;
        for (face, part) in faces(1.0) {
            cracked[face] = cracked[face].max(part * own);
        }
        let mut more = added(m)?;
        // Past what the section resists, the moment stays there while the curvature grows.
        if work(more) > 0.0 && past(elastic * m + work(more), asked) {
            let grown = (asked - elastic * m) / work(more);
            more = more.map(|v| grown * v);
        }
        let mut secant = self.whole;
        // The least change of the matrix that gives this curvature with this moment.
        if work(more) > 0.0 {
            for (row, a) in secant.iter_mut().zip(more) {
                for (value, b) in row.iter_mut().zip(more) {
                    *value += a * b / (work(more) * m);
                }
            }
        }
        let mut free = still;
        if self.stiffening.shrinkage > 0.0 {
            let cracking = self.fresh.whole_tension([0.0, along[0], along[1]])?;
            let shares = turning(m * cracking / self.stiffening.tensile_strength);
            for (sense, share) in [1.0, -1.0].into_iter().zip(shares) {
                if share == 0.0 {
                    continue;
                }
                let own = self.shrunk(force(sense * m), cracks(sense * m)?)?;
                free = [0, 1].map(|i| free[i] + share * own[i]);
            }
        }
        Ok(Bent {
            secant,
            free,
            cracked,
        })
    }

    /// Curvature that the shrinkage adds, with forces that make no bar yield: past there the
    /// whole curvature grows, but not this part.
    fn shrunk(&self, force: [f64; 3], cracked: f64) -> Result<[f64; 2], EngineError> {
        let mut force = force;
        if cracked > 0.0 {
            let used = self
                .section
                .elastic_use(&self.section.service_state(force)?);
            if used > 1.0 && used.is_finite() {
                force = force.map(|v| v / used);
            }
        }
        let [with, without] = [true, false].map(|s| self.curvature(force, cracked, s));
        let (with, without) = (with?, without?);
        Ok([0, 1].map(|i| with[i] - without[i]))
    }
}

/// Sections of the checks that some beams use, in the order of `members`.
pub(super) fn fibers(
    options: &Options,
    beams: &[Beam<'_>],
    choices: &[Choice],
    state: &State,
) -> Result<Vec<Option<Fiber>>, Failure> {
    let mut found = Vec::with_capacity(options.members.len());
    for (i, (Object(check), choice)) in options.members.iter().zip(choices).enumerate() {
        let used = beams.iter().any(|b| b.checks().any(|c| c == i));
        found.push(if used {
            let input = options.section(&check.section)?;
            Some(Fiber::new(options, input, choice, state)?)
        } else {
            None
        });
    }
    Ok(found)
}

/// `k` times `factor`.
pub(super) fn kept(k: &DMat, factor: f64) -> Result<DMat, EngineError> {
    let values = k.values().iter().map(|v| v * factor).collect();
    DMat::new(k.rows(), k.cols(), values)
}
