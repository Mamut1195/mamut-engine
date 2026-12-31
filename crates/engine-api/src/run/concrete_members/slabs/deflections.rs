//! Deflections of a slab whose concrete cracks, creeps, and shrinks.
//!
//! Each state solves the structure again with a stiffness of its own in every shell of the
//! slab and of those that crack with it, until the moments that it gives are those that bend its strips as much. The rest of
//! the structure stays linear.
use super::*;
use crate::concrete_slab_deflections::{Chord, Deflections, State};
use engine_contracts::{MemberLoad, SurfaceElement};
use engine_core::{Dof, NodeId};
use engine_design::section::{Section, Stiffening};
use engine_elements_shell::ShellElement;

/// Largest change of a deflection in a round, over the largest deflection. Zones about to crack
/// come closer little by little, so what is left is more than the last change.
const TOLERANCE: f64 = 1e-6;
const ROUNDS: usize = 200;
/// Earlier rounds that help to find the next one.
const MEMORY: usize = 8;
/// Least moment to find how a strip bends, over the one that cracks it.
const LEAST: f64 = 1e-6;
/// Moment that stretches the bottom, and the top.
const SENSES: [f64; 2] = [1.0, -1.0];
/// Tension in the plane that counts, over the one that cracks the slab by itself.
const LITTLE: f64 = 0.01;
/// The first cracks open while the tension of the concrete grows by this part. Without it,
/// a `persistence` under one makes the curvature jump at one moment, and a zone of a slab at
/// that moment has no balance.
const OPENING: f64 = 0.05;
/// Moment, over the one that cracks the slab, under which the shrinkage of a cracked zone goes
/// from bending it to one face to bending it to the other. Without it, that would change at
/// once with the sense of the moment.
const TURN: f64 = 0.2;

/// Model as it was solved, without the changes of each state.
struct Base {
    members: Vec<Member>,
    model: engine_model::Model,
    map: DofMap,
    shells: Vec<crate::shells::Built>,
    contributions: Vec<ElementContribution>,
}

impl Base {
    fn new(e: &input::Execution) -> Result<Self, Failure> {
        let members = build_members(e, e.member_parts())?;
        let model = temperature::model_for_system(&e.model, &members, &e.temperature)?;
        let shells = crate::shells::build(e)?;
        let contributions = assemble_elements(&e.model, &members, &shells)?;
        Ok(Self {
            map: DofMap::new(&e.model.nodes)?,
            model: model.into_owned(),
            members,
            shells,
            contributions,
        })
    }
}

/// Strips of one direction: the section, and how the concrete holds between its cracks.
struct Strip {
    section: Section,
    /// Without creep: the cracks open when the load comes.
    fresh: Section,
    stiffening: Stiffening,
    width: f64,
    thickness: f64,
    /// Curvature for a unit moment per width without cracks.
    whole: f64,
    /// The same with cracks, by the face that it stretches; zero without bars there.
    broken: [f64; 2],
    /// Tension that a unit moment gives to the concrete without cracks, by that face.
    pulled: [f64; 2],
}

/// How a strip bends at a shell.
#[derive(Clone, Copy, Default)]
struct Bent {
    /// Curvature over moment, without what bends it with none.
    secant: f64,
    /// What bends it with none, positive when it stretches the bottom.
    rest: f64,
    /// Share of the cracks that stretch the bottom and the top.
    cracked: [f64; 2],
}

/// Chord with the nodes of the slab on it, each at its distance from the first.
struct Line<'a> {
    chord: &'a Chord,
    places: Vec<(u32, f64)>,
    length: f64,
}

/// Deflection of each node of the slab, and what it says of its shells.
struct Solved {
    nodes: Vec<f64>,
    shells: Vec<[Bent; 2]>,
    rounds: usize,
}

pub(super) fn execute(
    e: &input::Execution,
    slab: &Slab,
    asked: &Deflections,
    options: &Options,
    taken: &[Taken<'_>],
    cancel: &CancelToken,
) -> Result<Vec<Value>, Failure> {
    let base = Base::new(e)?;
    let slabs = asked.slabs(slab, options)?;
    let on = Deflections::nodes(e, &slabs)?;
    let nodes: Vec<u32> = on.iter().copied().collect();
    let mut panels = Vec::new();
    // Slab of each panel, in the order of `slabs`.
    let mut owners = Vec::new();
    for (k, own) in slabs.iter().enumerate() {
        panels.append(&mut own.panels(e)?);
        owners.resize(panels.len(), k);
    }
    let solver = Solver {
        e,
        base: &base,
        panels: &panels,
        names: owners.iter().map(|k| slabs[*k].id.as_str()).collect(),
        nodes: &nodes,
        up: slab.view(e, nodes[0])?.axes[2],
        cancel,
    };
    let mut lines = Vec::with_capacity(asked.chords.len());
    for Object(chord) in &asked.chords {
        let (places, length) = chord.places(e, slab, &on)?;
        lines.push(Line {
            chord,
            places,
            length,
        });
    }
    let mut solved: Vec<(&str, Solved)> = Vec::with_capacity(asked.states.len());
    let mut found = Vec::with_capacity(asked.states.len() + asked.sums.len());
    for Object(state) in &asked.states {
        let place = |f: Failure| f.with("state", &json!(state.id));
        let mut sections = Vec::with_capacity(slabs.len());
        for own in &slabs {
            let mut all = options.slabs.iter().zip(taken);
            let (_, taken) = all
                .find(|(s, _)| s.0.id == own.id)
                .ok_or_else(|| EngineError::new("ENG-E-0012", "A slab has no sections."))?;
            sections.push(strips(options, taken, state).map_err(place)?);
        }
        let strips: Vec<&[Strip]> = owners.iter().map(|k| sections[*k].as_slice()).collect();
        let mut open = vec![[[0.0_f64; 2]; 2]; panels.len()];
        for (_, before) in solved
            .iter()
            .filter(|(id, _)| state.cracked_by.iter().any(|n| n == id))
        {
            for (open, bent) in open.iter_mut().zip(&before.shells) {
                for (open, bent) in open.iter_mut().zip(bent) {
                    *open = [0, 1].map(|face| open[face].max(bent.cracked[face]));
                }
            }
        }
        let own = solver.solve(state, &strips, open).map_err(place)?;
        let mut record = solver.record(&state.id, &own.nodes, &lines);
        let shells = panels.iter().zip(&own.shells).map(|(panel, bent)| {
            let share = bent.map(|b| b.cracked[0].max(b.cracked[1]));
            (e.shells[panel.index].id, share)
        });
        let shells: Vec<_> = shells.collect();
        let most = shells
            .iter()
            .flat_map(|(_, s)| s)
            .fold(0.0, |m: f64, s| m.max(*s));
        record["load"] = json!(state.load);
        record["cracked"] = json!(most);
        record["iterations"] = json!(own.rounds);
        let shells = shells.iter().map(|(id, s)| json!({"id": id, "cracked": s}));
        record["shells"] = json!(shells.collect::<Vec<_>>());
        found.push(record);
        solved.push((&state.id, own));
    }
    for Object(sum) in &asked.sums {
        let mut total = vec![0.0; nodes.len()];
        for Object(term) in &sum.terms {
            for (_, own) in solved.iter().filter(|(id, _)| *id == term.state) {
                for (total, value) in total.iter_mut().zip(&own.nodes) {
                    *total += term.factor * value;
                }
            }
        }
        found.push(solver.record(&sum.id, &total, &lines));
    }
    Ok(found)
}

/// Sections of both directions at the time of a state.
fn strips(
    options: &Options,
    sections: &[(&Input, Choice)],
    state: &State,
) -> Result<Vec<Strip>, Failure> {
    let mut strips = Vec::with_capacity(2);
    for (input, choice) in sections {
        let fresh = choice;
        let choice = Choice {
            creep: state.creep,
            ..fresh.clone()
        };
        let parts = options.build(input, &choice)?;
        let stiffening = input.service.as_ref().and_then(|s| s.0.stiffening());
        let width = width(&parts);
        let thickness = parts
            .strength
            .as_ref()
            .map_or(0.0, |s| s.height(std::f64::consts::FRAC_PI_2));
        let (Some(section), Some(mut stiffening)) = (parts.service, stiffening) else {
            let text = "A slab section has nothing to deflect.";
            return Err(EngineError::new("ENG-E-0012", text).into());
        };
        if let Some(shrinkage) = state.shrinkage {
            stiffening.shrinkage = shrinkage;
        }
        if let Some(persistence) = state.persistence {
            stiffening.persistence = persistence;
        }
        let Some(fresh) = options.build(input, fresh)?.service else {
            return Err(EngineError::new("ENG-E-0012", "A slab section has no service.").into());
        };
        let mut strip = Strip {
            section,
            fresh,
            stiffening,
            width,
            thickness,
            whole: 0.0,
            broken: [0.0; 2],
            pulled: [0.0; 2],
        };
        let still = strip.curvature(0.0, 0.0, false)?;
        strip.whole = strip.curvature(1.0, 0.0, false)? - still;
        for (face, sense) in SENSES.into_iter().enumerate() {
            strip.pulled[face] = strip.fresh.whole_tension(strip.force(sense, 0.0))?;
            // Without bars there it finds no balance, and whoever cracks it says so.
            if let Ok(bent) = strip.curvature(sense, 1.0, false) {
                strip.broken[face] = (sense * bent).max(strip.whole);
            }
        }
        strips.push(strip);
    }
    Ok(strips)
}

impl Strip {
    /// Forces `[N, My, Mz]` for a moment and a tension per width at mid depth. A positive
    /// moment stretches the bottom.
    fn force(&self, moment: f64, tension: f64) -> [f64; 3] {
        let pull = tension * self.width;
        [
            pull,
            pull * self.section.middle() - moment * self.width,
            0.0,
        ]
    }

    /// Mean curvature, positive when it stretches the bottom.
    fn curvature(&self, moment: f64, cracked: f64, shrinks: bool) -> Result<f64, EngineError> {
        let mut stiffening = self.stiffening;
        if !shrinks {
            stiffening.shrinkage = 0.0;
        }
        let force = self.force(moment, 0.0);
        let state = self.section.mean_state_with(force, &stiffening, cracked)?;
        Ok(-state.strains[1])
    }

    /// Share of the cracks of a face under a moment, that already had those of `open`.
    fn cracks(&self, face: usize, m: f64, tension: f64, open: f64) -> Result<f64, EngineError> {
        let pulled = if tension > 0.0 {
            self.fresh
                .whole_tension(self.force(SENSES[face] * m, tension))?
        } else {
            self.pulled[face] * m
        };
        let past = pulled / self.stiffening.tensile_strength - 1.0;
        let own = self
            .stiffening
            .cracked(pulled)
            .min((past / OPENING).max(0.0));
        Ok(own.max(open))
    }

    /// Curvature over moment with some cracks, when the moment stretches `face`.
    fn secant(&self, face: usize, cracked: f64) -> Result<f64, EngineError> {
        if cracked == 0.0 {
            return Ok(self.whole);
        }
        let mut most = self.broken[face];
        if most == 0.0 {
            let sense = SENSES[face];
            most = (sense * self.curvature(sense, 1.0, false)?).max(self.whole);
        }
        Ok(self.whole + cracked * (most - self.whole))
    }

    /// Moment too small to matter.
    fn least(&self) -> f64 {
        LEAST * self.stiffening.tensile_strength * self.thickness * self.thickness
    }

    /// How it bends with the curvature that a moment gives it, the one that its torsion would
    /// give it as a moment, and a tension. `open` has the cracks that it already had.
    /// The tension only opens cracks: what it would bend a strip with its bars off the middle
    /// changes its sense at once where the moment does, and no balance would settle there.
    fn bend(&self, [bent, turned, tension]: [f64; 3], open: [f64; 2]) -> Result<Bent, EngineError> {
        let tension = if tension > LITTLE * self.stiffening.tensile_strength * self.thickness {
            tension
        } else {
            0.0
        };
        let faces = self.faces(bent, turned.abs());
        let line = |m: f64| -> Result<([f64; 2], [f64; 2]), EngineError> {
            let (mut secants, mut cracked) = ([self.whole; 2], open);
            for face in (0..2).filter(|face| faces[*face] > 0.0) {
                cracked[face] = self.cracks(face, m, tension, open[face])?;
                secants[face] = self.secant(face, cracked[face])?;
            }
            Ok((secants, cracked))
        };
        // Rounding never leaves it stiffer than whole.
        let mean = |secants: [f64; 2]| {
            let added = secants.map(|s| s - self.whole);
            self.whole + faces[0] * added[0] + faces[1] * added[1]
        };
        let asked = bent.abs() + turned.abs();
        let mut m = 0.0;
        if asked > 0.0 {
            // Cracks only add curvature, so it lies under that of the whole section.
            let (mut low, mut high) = (0.0, asked / self.whole);
            m = high;
            for _ in 0..50 {
                let more = mean(line(m)?.0) * m - asked;
                if more.abs() <= 1e-9 * asked {
                    break;
                }
                if more > 0.0 {
                    high = m;
                } else {
                    low = m;
                }
                m = 0.5 * (low + high);
            }
        }
        let (secants, cracked) = line(m)?;
        let face = usize::from(bent < 0.0);
        let mut sides = faces;
        if self.broken.iter().all(|broken| *broken > 0.0) {
            let turn = TURN * self.stiffening.tensile_strength / self.pulled[face];
            sides[1 - face] = faces[1 - face].max(0.5 * (1.0 - m / turn));
            sides[face] = 1.0 - sides[1 - face];
        }
        let mut rest = 0.0;
        for face in (0..2).filter(|face| sides[*face] > 0.0) {
            let cracked = self.cracks(face, m, tension, open[face])?;
            let at = SENSES[face] * m.max(self.least());
            let bent = self.curvature(at, cracked, true)?;
            rest += sides[face] * (bent - self.secant(face, cracked)? * at);
        }
        Ok(Bent {
            secant: mean(secants),
            rest,
            cracked,
        })
    }

    /// Part of each face in how it bends. A moment stretches one, and a torsion both, so they
    /// come to count the same as the torsion grows over the moment.
    fn faces(&self, bent: f64, turned: f64) -> [f64; 2] {
        let face = usize::from(bent < 0.0);
        let mut faces = [0.0; 2];
        if turned > bent.abs() {
            faces[1 - face] = 0.5 * (1.0 - bent.abs() / turned);
            // A face without bars leaves the torsion to the other.
            for face in 0..2 {
                if self.broken[face] == 0.0 {
                    faces[face] = 0.0;
                    faces[1 - face] = 1.0;
                }
            }
        }
        faces[face] = 1.0 - faces[1 - face];
        faces
    }
}

struct Solver<'a> {
    e: &'a input::Execution,
    base: &'a Base,
    panels: &'a [Panel],
    /// Slab of each panel.
    names: Vec<&'a str>,
    nodes: &'a [u32],
    up: [f64; 3],
    cancel: &'a CancelToken,
}

impl Solver<'_> {
    fn solve(
        &self,
        state: &State,
        strips: &[&[Strip]],
        open: Vec<[[f64; 2]; 2]>,
    ) -> Result<Solved, Failure> {
        let terms = state.load(self.e)?;
        let contributions = self.members(state)?;
        let panels = self.panels.len();
        // Two curvatures of each strip, its tension, and the deflections.
        let mut guess = vec![0.0; 6 * panels + self.nodes.len()];
        let mut last: Option<[Vec<f64>; 2]> = None;
        let mut older: Vec<[Vec<f64>; 2]> = Vec::with_capacity(MEMORY + 1);
        let mut least = f64::INFINITY;
        for round in 1..=ROUNDS {
            self.cancel.check()?;
            let mut shells = Vec::with_capacity(panels);
            for (k, open) in open.iter().enumerate() {
                let mut bent = [Bent::default(); 2];
                for (i, bent) in bent.iter_mut().enumerate() {
                    let shell = self.e.shells[self.panels[k].index].id;
                    let place = |error: EngineError| {
                        let error = error.with("shell_id", shell as usize);
                        let error = error.with("slab_id", self.names[k]);
                        within(format!("shell {shell}, bars {}", DIRECTIONS[i]))(error)
                    };
                    let at = 4 * k + 2 * i;
                    let seen = [guess[at], guess[at + 1], guess[4 * panels + 2 * k + i]];
                    *bent = strips[k][i].bend(seen, open[i]).map_err(place)?;
                }
                shells.push(bent);
            }
            let (nodes, moments) = self.round(&terms, &contributions, strips, &shells)?;
            let mut found = Vec::with_capacity(guess.len());
            for (bent, ([along, across, torsion], _)) in shells.iter().zip(&moments) {
                for (bent, moment) in bent.iter().zip([along, across]) {
                    found.extend([bent.secant * moment, bent.secant * torsion]);
                }
            }
            found.extend(moments.iter().flat_map(|(_, tension)| tension));
            found.extend(&nodes);
            let change: Vec<_> = found.iter().zip(&guess).map(|(a, b)| a - b).collect();
            let most = |all: &[f64]| all.iter().fold(0.0, |m: f64, v| m.max(v.abs()));
            if most(&change[6 * panels..]) <= TOLERANCE * most(&nodes) {
                return Ok(Solved {
                    nodes,
                    shells,
                    rounds: round,
                });
            }
            let size = dot(&change[..4 * panels], &change[..4 * panels]);
            if let Some([before, changed]) = last.take() {
                let less = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a - b).collect();
                older.insert(0, [less(&change, &changed), less(&found, &before)]);
                older.truncate(MEMORY);
            }
            // One round alone never moves away, and starts again.
            if size > 4.0 * least {
                older.clear();
                least = size;
            }
            least = least.min(size);
            guess = mix(&found, &change, &older, 4 * panels);
            last = Some([found, change]);
        }
        let text = format!(
            "The cracks of the slab do not settle after {ROUNDS} analyses: check that it is stable \
             with cracked sections."
        );
        Err(EngineError::new("ENG-E-0007", text).into())
    }

    /// The elements with the stiffness that the members keep.
    fn members(&self, state: &State) -> Result<Vec<ElementContribution>, Failure> {
        let mut all = self.base.contributions.clone();
        // Those of the members go first, in their order.
        let members = self.base.members.iter().filter(|m| assembled(m));
        for (own, member) in all.iter_mut().zip(members) {
            let mut factors = state.member_stiffness.iter();
            if let Some(Object(found)) = factors.find(|s| s.0.members.contains(&member.id.0)) {
                let k = &own.stiffness;
                let kept = k.values().iter().map(|v| v * found.factor).collect();
                own.stiffness = engine_linalg::DMat::new(k.rows(), k.cols(), kept)?;
            }
        }
        Ok(all)
    }

    /// Deflections with some strips, and the moments and tensions at the center of each shell.
    #[allow(clippy::type_complexity)]
    fn round(
        &self,
        terms: &[(usize, f64)],
        contributions: &[ElementContribution],
        strips: &[&[Strip]],
        bent: &[[Bent; 2]],
    ) -> Result<(Vec<f64>, Vec<([f64; 3], [f64; 2])>), Failure> {
        let (e, base) = (self.e, self.base);
        // The free strain goes with the first case of the load, whose factor it undoes.
        let (first, factor) = terms[0];
        let mut soft = Vec::with_capacity(self.panels.len());
        for ((panel, bent), strips) in self.panels.iter().zip(bent).zip(strips) {
            let shell = &base.shells[panel.index];
            let whole = [strips[0].whole, strips[1].whole];
            // Bars at 45° to a crack hold it with half of their stiffness, so a torsion, which is
            // two moments at 45°, turns the slab four times as much as the cracks bend a strip.
            let added = [0, 1].map(|i| 2.0 * (bent[i].secant - whole[i]));
            let softening = panel.softening(bent.map(|b| b.secant), added[0] + added[1], whole);
            let section = shell.element().section().softened(&softening)?;
            let free = panel.free(bent.map(|b| b.rest));
            let free = MemberLoad::SurfaceStrain {
                membrane: free.membrane.map(|v| v / factor),
                curvature: free.curvature.map(|v| v / factor),
            };
            soft.push(shell.softened(section, first, free));
        }
        let own = crate::shells::contributions(&soft, &base.map, &e.model.cases)?;
        let mut all = contributions.to_vec();
        let start = all.len() - base.shells.len();
        for (panel, own) in self.panels.iter().zip(own) {
            all[start + panel.index] = own;
        }
        let mut system = linear_system(e, &base.model, &all)?;
        let requested: Vec<_> = terms
            .iter()
            .map(|(case, _)| (CaseRef(e.model.cases[*case].name.clone()), 1.0))
            .collect();
        let check = &mut || super::super::super::advanced::check_cancel(self.cancel);
        let solved = system.solve_cases_with_check(&requested, check);
        self.cancel.check()?;
        let mut moved = vec![0.0; base.map.len()];
        for ((request, (_, factor)), free) in requested.iter().zip(terms).zip(solved?) {
            system.settle(std::slice::from_ref(request))?;
            let global = system.constraints().expand(&free)?;
            for (sum, value) in moved.iter_mut().zip(global) {
                *sum += factor * value;
            }
        }
        let named: Vec<_> = terms
            .iter()
            .map(|(case, factor)| (e.model.cases[*case].name.as_str(), *factor))
            .collect();
        let loads = crate::shells::scaled_loads(&soft, &e.model.cases, &named)?;
        let mut moments = Vec::with_capacity(soft.len());
        for ((shell, loads), panel) in soft.iter().zip(&loads).zip(self.panels) {
            let location = shell.location(&base.map)?;
            let own: Vec<_> = location.iter().map(|d| moved[d.0 as usize]).collect();
            let points =
                shell.with_ctx(|ctx| shell.element().recover_loaded_surface(ctx, &own, loads))?;
            moments.push(panel.strips(&points[0].resultants));
        }
        let mut nodes = Vec::with_capacity(self.nodes.len());
        for &id in self.nodes {
            let mut down = 0.0;
            for (dof, up) in [Dof::Ux, Dof::Uy, Dof::Uz].into_iter().zip(self.up) {
                let place = base.map.global_index(NodeId(id), dof)?;
                down -= up * moved[place.0 as usize];
            }
            nodes.push(down);
        }
        Ok((nodes, moments))
    }

    /// The largest deflection, that of each node, and those from the chords.
    fn record(&self, id: &str, nodes: &[f64], lines: &[Line]) -> Value {
        let most = |all: &mut dyn Iterator<Item = (u32, f64, f64)>| {
            all.fold((self.nodes[0], 0.0, 0.0), |most: (u32, f64, f64), own| {
                if own.2.abs() > most.2.abs() {
                    own
                } else {
                    most
                }
            })
        };
        let of = |id: u32| self.nodes.binary_search(&id).map_or(0.0, |i| nodes[i]);
        let (node, _, value) = most(&mut self.nodes.iter().map(|id| (*id, 0.0, of(*id))));
        let list = self.nodes.iter().zip(nodes);
        let list = list.map(|(id, value)| json!({"id": id, "deflection": value + 0.0}));
        let mut record = json!({"id": id, "node": node, "deflection": value,
            "nodes": list.collect::<Vec<_>>()});
        if !lines.is_empty() {
            let chords = lines.iter().map(|line| {
                let Line {
                    chord,
                    places,
                    length,
                } = line;
                let [a, b] = chord.nodes.map(of);
                let own = places.iter().map(|(id, at)| {
                    let line = a + (b - a) * at / length;
                    (*id, *at, of(*id) - line)
                });
                let (node, position, value) = most(&mut own.into_iter());
                json!({"id": chord.id, "length": length, "node": node, "position": position,
                    "deflection": value})
            });
            record["chords"] = json!(chords.collect::<Vec<_>>());
        }
        record
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// Next guess, by the method of Anderson: the mean of the last rounds whose changes, in their
/// first `count` values, cancel best. `older` has how much each round moved the change and
/// what it found, the last one first.
fn mix(found: &[f64], change: &[f64], older: &[[Vec<f64>; 2]], count: usize) -> Vec<f64> {
    let mut next = found.to_vec();
    let mut basis: Vec<[Vec<f64>; 2]> = Vec::with_capacity(older.len());
    for moved in older {
        let mut own = moved.clone();
        let whole = dot(&own[0][..count], &own[0][..count]);
        for other in &basis {
            let part = dot(&own[0][..count], &other[0][..count]);
            for (own, other) in own.iter_mut().zip(other) {
                add(own, -part, other);
            }
        }
        let left = dot(&own[0][..count], &own[0][..count]);
        // What only repeats the others says nothing but rounding.
        if left <= 1e-12 * whole {
            continue;
        }
        let size = engine_core::math::sqrt(left);
        for value in own.iter_mut().flatten() {
            *value /= size;
        }
        add(&mut next, -dot(&own[0][..count], &change[..count]), &own[1]);
        basis.push(own);
    }
    next
}

fn add(to: &mut [f64], factor: f64, other: &[f64]) {
    for (to, other) in to.iter_mut().zip(other) {
        *to += factor * other;
    }
}
