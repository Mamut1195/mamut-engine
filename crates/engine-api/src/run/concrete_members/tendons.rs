//! Tendons of `stagedConstruction` as steel of the sections of `concrete_design`.
//!
//! The combinations come without the force that each tendon balances inside its section. Here
//! each tendon goes back to its place, with the stress that it would have if the section had
//! no strain: that of its stage, less what the elastic strain of the concrete around it gave.
//! The section then finds by itself how much more it takes. See `provenance/ENG-SEC-012.md`.
use super::forces::{between, jump, number, pair_extremes, Crossing};
use super::*;
use crate::concrete_line::{axes, cross, dot, unit};
use crate::concrete_sections::{Choice, Input, Strand};
use crate::staged::{Combination, Stressed};
use engine_design::section::Bar as SteelBar;

/// Least cosine between a tendon and the axis of what it crosses.
const ALONG: f64 = 0.9;

/// Tendons of the analysis that some check counts.
pub(super) struct Tendons<'e> {
    options: Option<&'e crate::staged::Options>,
    /// Position in the options, and the chords.
    built: Vec<(usize, Stressed)>,
}

/// Line that the stations of a bar follow.
struct Axis<'e> {
    start: [f64; 3],
    axes: [[f64; 3]; 3],
    length: f64,
    /// Members or shells whose chords cross it.
    parts: Vec<u32>,
    shells: &'e [u32],
}

/// Chord where a plane normal to the axis cuts it.
struct Cut {
    /// From the axis, local y and z, m.
    at: [f64; 2],
    /// Its direction, forward.
    along: [f64; 3],
    /// Force in its stage, N.
    force: f64,
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| a[i] - b[i])
}

impl<'e> Axis<'e> {
    fn new(e: &'e input::Execution, bar: Bar<'_>) -> Result<Self, Failure> {
        Ok(match bar {
            Bar::Member(id, index) => {
                let [a, b] = ends(e, index)?;
                Self {
                    start: a,
                    axes: axes(e, index)?,
                    length: unit(minus(b, a)).1,
                    parts: vec![id],
                    shells: &[],
                }
            }
            Bar::Strip(id) => {
                let strip = e.strips.iter().find(|s| s.id == id);
                let strip = strip
                    .ok_or_else(|| EngineError::new("ENG-E-0012", "Validation missed a strip."))?;
                let (x, length) = strip.axis();
                let up = strip.orientation();
                let lean = dot(up, x);
                let (z, _) = unit([0, 1, 2].map(|i| up[i] - lean * x[i]));
                Self {
                    start: strip.from,
                    axes: [x, cross(z, x), z],
                    length,
                    parts: vec![],
                    shells: &strip.shells,
                }
            }
        })
    }

    fn local(&self, v: [f64; 3]) -> [f64; 3] {
        self.axes.map(|axis| dot(axis, v))
    }

    /// Where a tendon crosses the plane at a distance from the start. Of two chords that meet
    /// there, the one with less force.
    fn cut(&self, tendon: &Stressed, forces: &Value, at: f64) -> Result<Option<Cut>, EngineError> {
        let near = 1e-6 * self.length;
        let mut found: Option<Cut> = None;
        for (i, segment) in tendon.tendon.segments.iter().enumerate() {
            if !self.parts.contains(&segment.part.0) && !self.shells.contains(&segment.part.0) {
                continue;
            }
            let [mut a, mut b] = segment.ends.map(|p| self.local(minus(p, self.start)));
            if a[0] > b[0] {
                std::mem::swap(&mut a, &mut b);
            }
            if at < a[0] - near || at > b[0] + near {
                continue;
            }
            let (along, _) = unit(minus(b, a));
            if along[0] < ALONG {
                return Err(EngineError::new(
                    "ENG-E-0010",
                    format!(
                        "tendon {} is too far from the direction of the axis to count as steel of the section: leave it out of `tendons`.",
                        tendon.tendon.id
                    ),
                ));
            }
            let share = ((at - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0);
            let force = number(&forces[i]);
            if found.as_ref().is_none_or(|f| force < f.force) {
                found = Some(Cut {
                    at: [1, 2].map(|k| a[k] + share * (b[k] - a[k])),
                    along,
                    force,
                });
            }
        }
        Ok(found)
    }
}

impl<'e> Tendons<'e> {
    pub fn new(e: &'e input::Execution) -> Result<Self, Failure> {
        let counted = |id: &str| {
            let checks = e.concrete_design.iter().flat_map(|o| &o.members);
            checks.flat_map(|c| &c.0.tendons).any(|t| t.0.id == id)
        };
        let options = match e.analyses.first() {
            Some(Analysis::Staged { options }) => Some(&options.0),
            _ => None,
        };
        let mut built = Vec::new();
        let all = options.iter().flat_map(|o| &o.tendons).enumerate();
        for (i, Object(tendon)) in all.filter(|(_, t)| counted(&t.0.id)) {
            built.push((i, tendon.build(e)?));
        }
        Ok(Self { options, built })
    }

    /// Puts the tendons of a check in the places of a bar under one combination, and takes from
    /// their shear and torsion what the slope of the tendons carries.
    pub fn count<'a>(
        &self,
        e: &input::Execution,
        options: &Options,
        check: &'a Check,
        bar: Bar<'_>,
        document: &Value,
        found: &mut [Forces<'a>],
    ) -> Result<(), Failure> {
        let (Some(staged), Some(name)) = (self.options, found.first().map(|f| f.from)) else {
            return Ok(());
        };
        if check.tendons.is_empty() {
            return Ok(());
        }
        let place = within(format!("In {bar}, {name}"));
        let combination = staged.combinations.iter().find(|c| c.0.id == name);
        let Some(Object(combination)) = combination else {
            return Err(EngineError::new("ENG-E-0012", "Validation missed a combination.").into());
        };
        let axis = Axis::new(e, bar)?;
        let state = forces(document, &combination.stage, bar)?;
        let stage = staged.stage(&combination.stage)?;
        let tensions = &document["staged"]["stages"][stage]["tendons"];
        let mut steel = Vec::with_capacity(check.tendons.len());
        for Object(counted) in &check.tendons {
            let own = |(i, _): &&(usize, Stressed)| staged.tendons[*i].0.id == counted.id;
            let tendon = self.built.iter().find(own);
            let mut rows = tensions.as_array().into_iter().flatten();
            // A tendon without forces is stressed later.
            if let (Some((i, tendon)), Some(row)) = (tendon, rows.find(|r| r["id"] == *counted.id))
            {
                steel.push((counted, &staged.tendons[*i].0, tendon, &row["forces"]));
            }
        }
        let section = options.section(&check.section)?;
        for f in found.iter_mut() {
            let at = f.position * axis.length;
            let mut cuts = Vec::with_capacity(steel.len());
            for (counted, tendon, built, forces) in &steel {
                if let Some(cut) = axis.cut(built, forces, at).map_err(&place)? {
                    cuts.push((*counted, *tendon, cut));
                }
            }
            add(options, section, combination, &state, axis.length, cuts, f).map_err(&place)?;
        }
        pair_extremes(found);
        Ok(())
    }
}

fn add<'a>(
    options: &Options,
    section: &Input,
    combination: &Combination,
    state: &[Forces<'_>],
    length: f64,
    cuts: Vec<(
        &'a crate::concrete_members::Counted,
        &crate::staged::Tendon,
        Cut,
    )>,
    f: &mut Forces<'a>,
) -> Result<(), EngineError> {
    let factor = combination.prestress_factor;
    let mut strands = Vec::with_capacity(cuts.len());
    let mut bonded = false;
    for (counted, tendon, cut) in &cuts {
        // A tendon that leans gives the section only the part of its force along the axis.
        let area = tendon.area * cut.along[0];
        let [y, z] = cut.at;
        strands.push(Strand {
            bar: SteelBar { y, z, area },
            steel: counted.steel.clone(),
            stress: cut.force / tendon.area,
            bonded: tendon.bonded,
            strength_stress: counted.strength_stress,
        });
        bonded |= tendon.bonded;
        let [_, vy, vz] = cut.along.map(|c| factor * cut.force * c);
        f.shear[0] -= vy;
        f.shear[1] -= vz;
        f.torsion -= y * vz - z * vy;
    }
    if bonded {
        let plane = options.uncracked(section, &strands, at(state, f.position, length)?)?;
        for (strand, (_, tendon, _)) in strands.iter_mut().zip(&cuts) {
            if tendon.bonded {
                let [origin, ky, kz] = plane;
                let strain = origin + ky * strand.bar.z - kz * strand.bar.y;
                strand.stress -= tendon.modulus * strain;
            }
        }
    }
    for (mut strand, (counted, ..)) in strands.into_iter().zip(cuts) {
        strand.stress *= factor;
        // Without prestress a tendon without bond does nothing.
        if strand.bonded || strand.stress > 0.0 {
            let id = &counted.id;
            f.tendons.push(Crossing { id, strand });
        }
    }
    Ok(())
}

/// `[N, My, Mz]` of the concrete in the stage at a position, whose stations can be others.
fn at(state: &[Forces<'_>], position: f64, length: f64) -> Result<[f64; 3], EngineError> {
    let near = |f: &Forces<'_>| (f.position - position).abs() <= 1e-9;
    if let Some(same) = state.iter().find(|f| near(f)) {
        return Ok(same.bending[0]);
    }
    for pair in state.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if a.position < position && position < b.position && !jump(a, b) {
            let distance = b.position - a.position;
            let share = (position - a.position) / distance;
            return Ok(between(a, b, share, distance * length));
        }
    }
    Err(EngineError::new(
        "ENG-E-0010",
        "its stage has no forces there: the part does not exist yet.",
    ))
}

/// The section of a place with its tendons, or none without them.
pub(super) fn section(
    options: &Options,
    input: &Input,
    f: &Forces<'_>,
) -> Result<Option<Built>, EngineError> {
    if f.tendons.is_empty() {
        return Ok(None);
    }
    let strands: Vec<_> = f.tendons.iter().map(|t| t.strand.clone()).collect();
    options
        .build_with(input, &Choice::default(), &strands)
        .map(Some)
}
