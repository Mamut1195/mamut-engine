//! The whole axial force of a tie that several walls share.
//!
//! Every cracked wall gives the tie a part of the forces of its own cut, and the axial force of
//! the bar of the tie in the analysis is in each cut that has the bar. So the tie takes the parts
//! of its cracked walls, and that axial force as many times as makes it count once:
//! `T = Σ T_w + (1 − k) N`, with `k` cracked walls whose cut has the bar. A wall that is not
//! cracked keeps its own forces, and without cracked walls `T = N`.
//!
//! A spectrum has no signs, and its extremes do not act together, but `T` is linear in the forces
//! once the struts of each wall have a sense: the pull of the tie is the largest over the senses,
//! and its push, no more than with any of them. So each sense is combined mode by mode, as any other
//! response, and nothing adds extremes.
use super::concrete_members::forces::{forces, number, results, Bar, Forces};
use super::*;
use crate::masonry_design::shared::{self, Beside, Stretch, NEAR};
use engine_analysis::spectrum::{Combination, Recovered};
use std::collections::BTreeSet;

/// Something linear in the forces: its value without the earthquake and, with a spectrum, the one
/// for each of its patterns.
type Linear = Vec<f64>;

/// Values at a distance along the tie, in order; two at the same one are both sides of a jump.
type Places<const N: usize> = Vec<(f64, [Linear; N])>;

/// Of a wall: the pull of the tie, its push, and its push at the two ends of the wall, the one
/// closer to the start of the tie first, with the struts that land there.
const PULL: usize = 0;
const PUSH: usize = 1;
const START: usize = 2;
const END: usize = 3;

/// The responses of a spectrum to each of its patterns, as the cases of a document.
pub(crate) struct Modal {
    pub document: Value,
    names: Vec<String>,
    combination: Combination,
}

impl Modal {
    /// `None` if no shared tie reads them.
    pub fn new(e: &input::Execution, recovered: Recovered) -> Result<Option<Self>, Failure> {
        let Some(options) = &e.masonry_design else {
            return Ok(None);
        };
        let stretches = shared::stretches(e, options, &options.masonry.sections()?)?;
        if stretches.is_empty() {
            return Ok(None);
        }
        let bars = stretches.iter().flat_map(|s| &s.bars).map(|bar| bar.id);
        let walls = options.walls.iter().filter_map(|wall| wall.0.member);
        let read: BTreeSet<u32> = bars.chain(walls).collect();
        let (mut names, mut cases) = (Vec::new(), Vec::new());
        for (i, case) in recovered.patterns().enumerate() {
            let mut case = case?;
            case.case = CaseRef(i.to_string());
            case.nodes.clear();
            case.surfaces.clear();
            case.beds.clear();
            case.members.retain(|m| read.contains(&m.id.0));
            names.push(i.to_string());
            cases.push(case_json(&case));
        }
        Ok(Some(Self {
            document: json!({"cases": cases}),
            names,
            combination: recovered.combination,
        }))
    }
}

/// The earthquake of a combination.
struct Quake<'m> {
    modal: &'m Modal,
    factor: f64,
}

impl Quake<'_> {
    fn greatest(&self, value: &Linear) -> Result<f64, EngineError> {
        Ok(self.factor * self.modal.combination.greatest(&value[1..])?)
    }
}

/// A cracked wall beside the tie.
struct Cracked<'a> {
    wall: &'a Wall,
    beside: &'a Beside,
    part: Part<'a>,
    /// Its forces in each pattern.
    modal: Option<Part<'a>>,
}

/// The records of every shared tie. `walls` are those of the walls.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    (sections, walls): (&Sections, &[Value]),
    modal: Option<&Modal>,
    cancel: &CancelToken,
    document: &Value,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::new();
    for stretch in shared::stretches(e, options, sections)? {
        cancel.check()?;
        let own = whole((e, options), &stretch, (sections, walls), modal, document);
        let place = format!("masonry_design: shared tie {}", stretch.name);
        found.push(own.map_err(|error| place_failure(error, &place))?);
    }
    Ok(found)
}

fn whole(
    (e, options): (&input::Execution, &Options),
    stretch: &Stretch,
    (sections, records): (&Sections, &[Value]),
    modal: Option<&Modal>,
    document: &Value,
) -> Result<Value, Failure> {
    let missing = |what: &'static str| EngineError::new("ENG-E-0012", what);
    let mut entries = Vec::with_capacity(stretch.walls.len());
    // None while the wall is not cracked.
    let mut walls = Vec::with_capacity(stretch.walls.len());
    let mut least = 0.0_f64;
    for beside in &stretch.walls {
        let wall = &options.walls[beside.wall].0;
        // The records of a wall follow its parts.
        let mut own = records.iter().filter(|r| r["wall"] == *wall.id);
        let record = own.nth(beside.part).unwrap_or(&Value::Null);
        // Where it has cuts of its own, they are those of the group and some more.
        let cut = beside.cut(options);
        let cut = e.strips.iter().find(|s| s.id == cut);
        let part = |names, document: &Value| -> Result<Part<'_>, Failure> {
            if let Some(strip) = cut {
                return whole_bar(Bar::Strip(&strip.id), strip.axis().1, names, document);
            }
            let mut parts = parts(e, wall, names, document)?.into_iter();
            Ok(parts
                .nth(beside.part)
                .ok_or_else(|| missing("A story is missing."))?)
        };
        let own = part(&wall.strength, document)?;
        let rounding = ROUNDING * own.largest(wall);
        least = least.max(rounding);
        let mut state = &record["confinement"]["state"];
        // The cuts that the record does not have may crack it too.
        let more;
        if cut.is_some() && state == UNCRACKED {
            let height = wall.height(own.length);
            let found = &options.masonry;
            let (section, masonry, _) =
                found.section_of(&wall.masonry, wall.length, wall.thickness, height)?;
            let local = wall.in_plane.unwrap_or(Local::Y);
            more = json!(own.state(local, rounding, section, &masonry)?.0);
            state = &more;
        }
        let mut entry =
            json!({"wall": wall.id, "tie": beside.tie(options).map(|tie| &tie.id), "state": state});
        if let Some(story) = record.get("story") {
            entry["story"] = story.clone();
        }
        entries.push(entry);
        let cracked = state != UNCRACKED;
        let modal = modal.filter(|_| cracked);
        let modal = modal.map(|m| part(&m.names, &m.document)).transpose()?;
        walls.push(cracked.then_some(Cracked {
            wall,
            beside,
            part: own,
            modal,
        }));
    }
    let section = stretch.section.as_ref();
    let section = section.map(|id| section_named(sections, id)).transpose()?;
    let mut worst = <[Worst; 2]>::default();
    let mut cases = Vec::new();
    for name in &options.walls[stretch.walls[0].wall].0.strength {
        let quake = if results(document, name)?.len() > 1 {
            let mut all = document["seismic_combinations"].as_array().into_iter();
            let own = all.find_map(|all| all.iter().find(|c| c["id"] == *name));
            Some(Quake {
                modal: modal.ok_or_else(|| missing("The modal response is missing."))?,
                factor: number(
                    &own.ok_or_else(|| missing("A combination is missing."))?["spectrum_factor"],
                ),
            })
        } else {
            None
        };
        let found = in_case(stretch, &walls, name, quake.as_ref(), least, document)?;
        let mut case = json!({"from": name});
        for ((own, worst), (key, load)) in found.into_iter().zip(&mut worst).zip(LOADS) {
            let Some((force, mut record)) = own.0 else {
                continue;
            };
            resist(&mut record, section, load)?;
            worst.add(force, || record.clone());
            case[key] = record;
        }
        cases.push(case);
    }
    let mut record = json!({"tie": stretch.name, "ends": stretch.ends, "walls": entries});
    if !stretch.bars.is_empty() {
        record["members"] = stretch.bars.iter().map(|bar| bar.id).collect();
    }
    for (worst, (key, _)) in worst.into_iter().zip(LOADS) {
        worst.write(&mut record, key);
    }
    if options.shared_ties_detail {
        record["cases"] = json!(cases);
    }
    Ok(record)
}

const LOADS: [(&str, Load); 2] = [
    ("tension", Load::Tension),
    ("compression", Load::Compression),
];

/// Largest pull and push of a stretch in a case or combination.
fn in_case(
    stretch: &Stretch,
    walls: &[Option<Cracked<'_>>],
    name: &str,
    quake: Option<&Quake<'_>>,
    least: f64,
    document: &Value,
) -> Result<[Worst; 2], Failure> {
    // Of each cracked wall, with its struts as they are or, in a spectrum, in both senses.
    let senses: &[Option<bool>] = match quake {
        Some(_) => &[Some(true), Some(false)],
        None => &[None],
    };
    let mut terms: Vec<Option<Vec<Places<4>>>> = Vec::with_capacity(walls.len());
    let mut count = 0;
    for cracked in walls {
        let own = cracked.as_ref().map(|wall| {
            let own = senses
                .iter()
                .map(|end| wall.on_tie(name, quake, *end, least));
            own.collect::<Result<Vec<_>, Failure>>()
        });
        count += usize::from(own.is_some());
        terms.push(own.transpose()?);
    }
    let mut bars = Vec::with_capacity(stretch.bars.len());
    for bar in &stretch.bars {
        let cuts = bar.held.iter().zip(walls);
        let cuts = cuts.filter(|(held, wall)| **held && wall.is_some()).count();
        let member = Bar::Member(bar.id, bar.index);
        let own = forces(document, name, member)?;
        let mut modal = Vec::new();
        for name in quake.map_or(&[][..], |q| &q.modal.names) {
            modal.push(forces(
                quake.map_or(document, |q| &q.modal.document),
                name,
                member,
            )?);
        }
        bars.push((1.0 - cuts as f64, axial(&own, &modal, bar.ends)));
    }
    // Walls that meet push each other along the tie from node to node, so what one of them
    // gives between two of its cuts is not known: only places where all have a cut count.
    let places = |own: &Vec<Places<4>>| own[0].iter().map(|p| p.0).collect::<Vec<_>>();
    let mut cuts = terms.iter().flatten().map(places);
    let mut inner = cuts.next().unwrap_or_else(|| {
        let bars = bars.iter().flat_map(|(_, places)| places);
        bars.map(|p| p.0).collect()
    });
    for cuts in cuts {
        inner.retain(|at| cuts.iter().any(|other| (at - other).abs() <= NEAR));
    }
    inner.retain(|at| *at > stretch.from + NEAR && *at < stretch.to - NEAR);
    let inner = inner.into_iter().flat_map(|at| [(at, false), (at, true)]);
    let ends = [(stretch.from, true), (stretch.to, false)];
    let mut worst = <[Worst; 2]>::default();
    for (at, after) in ends.into_iter().chain(inner) {
        for (load, worst) in [PULL, PUSH].into_iter().zip(&mut worst) {
            let size = 1 + quake.map_or(0, |q| q.modal.names.len());
            let mut once = vec![0.0; size];
            for (times, places) in &bars {
                let Some([axial]) = read(places, at, after).filter(|_| *times != 0.0) else {
                    continue;
                };
                let times = if load == PULL { *times } else { -times };
                for (sum, axial) in once.iter_mut().zip(axial) {
                    *sum += times * axial;
                }
            }
            let mut most: Option<(f64, Vec<Linear>, Linear)> = None;
            let mut still: Option<f64> = None;
            // The real pull is the largest over the senses, and the real push, the least one.
            let governs = |new: f64, old: Option<f64>| {
                old.is_none_or(|old| if load == PULL { new > old } else { new < old })
            };
            for senses in 0..if quake.is_some() { 1_usize << count } else { 1 } {
                let mut left = senses;
                let shares = stretch.walls.iter().zip(&terms).map(|(beside, own)| {
                    let Some(own) = own else {
                        return vec![0.0; size];
                    };
                    let sense = left & 1;
                    left >>= 1;
                    let found = read(&own[sense], at, after);
                    found.map_or(vec![0.0; size], |mut t| {
                        std::mem::take(&mut t[landing(beside, at, load)])
                    })
                });
                let shares: Vec<Linear> = shares.collect();
                let sum = |i: usize| shares.iter().map(|s| s[i]).sum::<f64>() + once[i];
                let total: Linear = (0..size).map(sum).collect();
                let force = total[0] + quake.map_or(Ok(0.0), |q| q.greatest(&total))?;
                if governs(total[0], still) {
                    still = Some(total[0]);
                }
                if governs(force, most.as_ref().map(|m| m.0)) {
                    most = Some((force, shares, total));
                }
            }
            let (Some((force, shares, total)), Some(still)) = (most, still) else {
                continue;
            };
            if force <= least || worst.0.as_ref().is_some_and(|(most, _)| force <= *most) {
                continue;
            }
            // Each part when the whole has that value.
            let mut given: Vec<f64> = shares.iter().map(|s| s[0]).collect();
            let mut own = once[0];
            if let Some(quake) = quake {
                for (given, share) in given.iter_mut().zip(&shares) {
                    let all = [&total, share, &once].map(|v| &v[1..]);
                    let [_, part, bars] = quake.modal.combination.together(all)?;
                    *given += quake.factor * part;
                    own = once[0] + quake.factor * bars;
                }
            }
            let mut record = json!({"from": name, "force": force,
                "position": (at - stretch.from) / (stretch.to - stretch.from),
                "walls": given, "bars": own});
            if quake.is_some() {
                // The largest axial force is the largest pull, and the least one the push.
                record["side"] = json!(["maximum", "minimum"][load]);
                record["seismic"] = json!(force - still);
            }
            worst.0 = Some((force, record));
        }
    }
    Ok(worst)
}

/// The term of a wall at a place: the strut of a wall lands at its ends and not between them.
fn landing(beside: &Beside, at: f64, load: usize) -> usize {
    let [a, b] = beside.ends;
    match load {
        PUSH if at <= a.min(b) + NEAR => START,
        PUSH if at >= a.max(b) - NEAR => END,
        load => load,
    }
}

/// The values just before or after a place, or between its neighbors; none outside.
fn read<const N: usize>(places: &Places<N>, at: f64, after: bool) -> Option<[Linear; N]> {
    let (low, high) = if after {
        let low = places.iter().rposition(|p| p.0 <= at + NEAR)?;
        (low, low + 1)
    } else {
        let high = places.iter().position(|p| p.0 >= at - NEAR)?;
        (high.checked_sub(1)?, high)
    };
    let ((a, low), (b, high)) = (places.get(low)?, places.get(high)?);
    let share = ((at - a) / (b - a)).clamp(0.0, 1.0);
    let near = if after {
        at - a <= NEAR
    } else {
        b - at <= NEAR
    };
    Some(match (near, after) {
        (true, true) => low.clone(),
        (true, false) => high.clone(),
        _ => std::array::from_fn(|i| {
            let pairs = low[i].iter().zip(&high[i]);
            pairs.map(|(a, b)| a + share * (b - a)).collect()
        }),
    })
}

/// Distance along the tie of a position in something that goes between two of them.
fn along([a, b]: [f64; 2], position: f64) -> f64 {
    a + position * (b - a)
}

/// Axial force of a bar of the tie, from its start to its end, and in each pattern.
fn axial(own: &[Forces<'_>], modal: &[Vec<Forces<'_>>], ends: [f64; 2]) -> Places<1> {
    let modal: Vec<_> = modal.iter().map(|found| still(found)).collect();
    let places = still(own).into_iter().enumerate().map(|(i, f)| {
        let waves = modal.iter().map(|found| found[i].bending[0][0]);
        let all = std::iter::once(f.bending[0][0]).chain(waves).collect();
        (along(ends, f.position), [all])
    });
    let mut places: Places<1> = places.collect();
    if ends[0] > ends[1] {
        places.reverse();
    }
    places
}

/// Places of a case without the earthquake, which is half way between its extremes.
fn still<'a>(found: &[Forces<'a>]) -> Vec<Forces<'a>> {
    let (most, least) = if found.iter().any(|f| f.side.is_some()) {
        found.split_at(found.len() / 2)
    } else {
        (found, found)
    };
    let middle = |(a, b): (&Forces<'a>, &Forces<'a>)| Forces {
        side: None,
        // Each row of an extreme has its opposite in the other one.
        bending: vec![[0, 1, 2].map(|i| (a.bending[0][i] + b.bending[0][i]) / 2.0)],
        shear: [0, 1].map(|i| (a.shear[i] + b.shear[i]) / 2.0),
        ..a.clone()
    };
    most.iter().zip(least).map(middle).collect()
}

impl Part<'_> {
    /// Largest axial force or shear in the plane.
    fn largest(&self, wall: &Wall) -> f64 {
        let along = usize::from(wall.in_plane == Some(Local::Z));
        let sizes = self.states.iter().map(|f| {
            let rows = f.bending.iter().map(|row| row[0].abs());
            rows.fold(f.largest[along], f64::max)
        });
        sizes.fold(0.0, f64::max)
    }
}

impl Cracked<'_> {
    /// Its terms for the tie in a case, with struts toward its end, toward its start or, without a
    /// sense, as the shear of each place has them.
    fn on_tie(
        &self,
        name: &str,
        quake: Option<&Quake<'_>>,
        end: Option<bool>,
        least: f64,
    ) -> Result<Places<4>, Failure> {
        let Some(Object(asked)) = &self.wall.confinement else {
            return Ok(Vec::new());
        };
        let local = self.wall.in_plane.unwrap_or(Local::Y);
        let truss = asked.truss(self.part.length)?;
        let turned = self.beside.ends[0] > self.beside.ends[1];
        let values = |part: &Part<'_>, name: &str, least: f64| {
            let own = part.states.iter().filter(|f| f.from == name).cloned();
            let found = still(&own.collect::<Vec<_>>());
            let mut all = Vec::with_capacity(found.len());
            for f in &found {
                for forces in in_plane(f, local, least) {
                    let (position, end) = (f.position.clamp(0.0, 1.0), end);
                    let found = truss.toward(&forces, position, end.unwrap_or(forces.shear >= 0.0));
                    let tie = found?.ties[self.beside.tie];
                    let mut lifts = tie.lifts;
                    if turned {
                        lifts.reverse();
                    }
                    let own = [tie.axial, -tie.axial].into_iter();
                    let own = own.chain(lifts.map(|lift| lift - tie.axial));
                    all.push((f.position, own.collect::<Vec<_>>()));
                }
            }
            Ok::<_, EngineError>(all)
        };
        let mut all = vec![values(&self.part, name, least)?];
        if let (Some(quake), Some(modal)) = (quake, &self.modal) {
            for name in &quake.modal.names {
                all.push(values(modal, name, 0.0)?);
            }
        }
        let places = all[0].iter().enumerate().map(|(i, (position, _))| {
            let own = std::array::from_fn(|k| all.iter().map(|one| one[i].1[k]).collect());
            (along(self.beside.ends, *position), own)
        });
        let mut places: Places<4> = places.collect();
        if turned {
            places.reverse();
        }
        Ok(places)
    }
}
