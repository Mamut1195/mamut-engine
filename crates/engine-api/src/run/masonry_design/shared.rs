//! The whole axial force of a tie that several walls share.
//!
//! Every cracked wall gives the tie a part of the forces of its own cut, and the axial force of
//! the bar of the tie in the analysis is in each cut that has the bar. So the tie takes the parts
//! of its cracked walls, and that axial force as many times as makes it count once:
//! `T = Σ T_w + (1 − k) N`, with `k` cracked walls whose cut has the bar. A wall that is not
//! cracked keeps its own forces, and without cracked walls `T = N`.
//!
//! The extremes of a spectrum do not act together, so there every term takes its own one.
use super::concrete_members::forces::{forces, results, Bar, Forces};
use super::*;
use crate::masonry_design::shared::{self, Beside, Stretch, NEAR};

/// Largest value of a term, and the one without the earthquake; the same without a spectrum.
type Term = [f64; 2];

/// Terms at a distance along the tie, in order; two at the same one are both sides of a jump.
type Places<const N: usize> = Vec<(f64, [Term; N])>;

/// Of a wall: the pull of the tie, its push, and its push at the two ends of the wall, the one
/// closer to the start of the tie first, with the struts that land there.
const PULL: usize = 0;
const PUSH: usize = 1;
const START: usize = 2;
const END: usize = 3;

/// The records of every shared tie. `walls` are those of the walls.
pub(super) fn execute(
    e: &input::Execution,
    options: &Options,
    sections: &Sections,
    walls: &[Value],
    cancel: &CancelToken,
    document: &Value,
) -> Result<Vec<Value>, Failure> {
    let mut found = Vec::new();
    for stretch in shared::stretches(e, options, sections)? {
        cancel.check()?;
        let own = whole(e, options, &stretch, sections, walls, document);
        let place = format!("masonry_design: shared tie {}", stretch.name);
        found.push(own.map_err(|error| place_failure(error, &place))?);
    }
    Ok(found)
}

fn whole(
    e: &input::Execution,
    options: &Options,
    stretch: &Stretch,
    sections: &Sections,
    records: &[Value],
    document: &Value,
) -> Result<Value, Failure> {
    let mut entries = Vec::with_capacity(stretch.walls.len());
    // None while the wall is not cracked.
    let mut walls = Vec::with_capacity(stretch.walls.len());
    let mut least = 0.0_f64;
    for beside in &stretch.walls {
        let wall = &options.walls[beside.wall].0;
        // The records of a wall follow its parts.
        let mut own = records.iter().filter(|r| r["wall"] == *wall.id);
        let record = own.nth(beside.part).unwrap_or(&Value::Null);
        let state = &record["confinement"]["state"];
        let mut entry =
            json!({"wall": wall.id, "tie": beside.tie(options).map(|tie| &tie.id), "state": state});
        if let Some(story) = record.get("story") {
            entry["story"] = story.clone();
        }
        entries.push(entry);
        let part = parts(e, wall, document, true)?.into_iter().nth(beside.part);
        let part = part.ok_or_else(|| EngineError::new("ENG-E-0012", "A story is missing."))?;
        least = least.max(ROUNDING * part.largest(wall));
        walls.push((state != "uncracked").then_some((beside, part)));
    }
    let mut worst = [Worst::default(), Worst::default()];
    for name in &options.walls[stretch.walls[0].wall].0.strength {
        let seismic = results(document, name)?.len() > 1;
        let mut terms = Vec::with_capacity(walls.len());
        for cracked in &walls {
            let own = cracked.as_ref().map(|(beside, part)| {
                let wall = &options.walls[beside.wall].0;
                part.on_tie(wall, beside, name, least)
            });
            terms.push(own.transpose()?);
        }
        let mut bars = Vec::with_capacity(stretch.bars.len());
        for bar in &stretch.bars {
            let cuts = bar.held.iter().zip(&walls);
            let cuts = cuts.filter(|(held, wall)| **held && wall.is_some()).count();
            let found = forces(document, name, Bar::Member(bar.id, bar.index))?;
            bars.push((1.0 - cuts as f64, axial(&found, bar.ends)));
        }
        // Walls that meet push each other along the tie from node to node, so what one of them
        // gives between two of its cuts is not known: only places where all have a cut count.
        let places = |own: &Places<4>| own.iter().map(|p| p.0).collect::<Vec<_>>();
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
        for (at, after) in ends.into_iter().chain(inner) {
            for (load, worst) in [PULL, PUSH].into_iter().zip(&mut worst) {
                let shares = stretch.walls.iter().zip(&terms).map(|(beside, own)| {
                    let found = own.as_ref().and_then(|own| read(own, at, after));
                    found.map_or([0.0; 2], |t| t[landing(beside, at, load)])
                });
                let shares: Vec<Term> = shares.collect();
                let mut once = [0.0; 2];
                for (times, places) in &bars {
                    let Some(own) = read(places, at, after).filter(|_| *times != 0.0) else {
                        continue;
                    };
                    // Taken away, what presses the bar pulls the tie.
                    let other = if *times > 0.0 { load } else { PUSH - load };
                    once = [0, 1].map(|i| once[i] + times.abs() * own[other][i]);
                }
                let sum = |i: usize| shares.iter().map(|s| s[i]).sum::<f64>() + once[i];
                let force = sum(0);
                if force <= least {
                    continue;
                }
                worst.add(force, || {
                    let mut record = json!({"from": name, "force": force,
                        "position": (at - stretch.from) / (stretch.to - stretch.from),
                        "walls": shares.iter().map(|s| s[0]).collect::<Vec<_>>(),
                        "bars": once[0]});
                    if seismic {
                        // The largest axial force is the largest pull, and the least one the push.
                        record["side"] = json!(["maximum", "minimum"][load]);
                        record["seismic"] = json!(force - sum(1));
                    }
                    record
                });
            }
        }
    }
    let mut record = json!({"tie": stretch.name, "ends": stretch.ends, "walls": entries});
    if !stretch.bars.is_empty() {
        record["members"] = stretch.bars.iter().map(|bar| bar.id).collect();
    }
    let section = stretch.section.as_ref();
    let section = section.map(|id| section_named(sections, id)).transpose()?;
    let loads = [
        ("tension", Load::Tension),
        ("compression", Load::Compression),
    ];
    for ((key, load), worst) in loads.into_iter().zip(worst) {
        worst.write(&mut record, key);
        if let Some(found) = record.get_mut(key) {
            resist(found, section, load)?;
        }
    }
    Ok(record)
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

/// The terms just before or after a place, or between its neighbors; none outside.
fn read<const N: usize>(places: &Places<N>, at: f64, after: bool) -> Option<[Term; N]> {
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
        (true, true) => *low,
        (true, false) => *high,
        _ => std::array::from_fn(|i| [0, 1].map(|k| low[i][k] + share * (high[i][k] - low[i][k]))),
    })
}

/// Distance along the tie of a position in something that goes between two of them.
fn along([a, b]: [f64; 2], position: f64) -> f64 {
    a + position * (b - a)
}

/// Pull and push of a bar of the tie, from its start to its end.
fn axial(found: &[Forces<'_>], ends: [f64; 2]) -> Places<2> {
    let (most, other) = extremes(found);
    let mut places: Places<2> = most
        .iter()
        .zip(other)
        .map(|(f, other)| {
            let (most, least) = (f.bending[0][0], other.bending[0][0]);
            let still = (most + least) / 2.0;
            (along(ends, f.position), [[most, still], [-least, -still]])
        })
        .collect();
    if ends[0] > ends[1] {
        places.reverse();
    }
    places
}

/// Places of a case with its greatest values and with the least ones, which are the same
/// without a spectrum.
fn extremes<'f, 'a>(found: &'f [Forces<'a>]) -> (&'f [Forces<'a>], &'f [Forces<'a>]) {
    if found.iter().any(|f| f.side.is_some()) {
        found.split_at(found.len() / 2)
    } else {
        (found, found)
    }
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

    /// Terms of the cracked wall for a shared tie in a case.
    fn on_tie(
        &self,
        wall: &Wall,
        beside: &Beside,
        name: &str,
        least: f64,
    ) -> Result<Places<4>, Failure> {
        let local = wall.in_plane.unwrap_or(Local::Y);
        let truss = match &wall.confinement {
            Some(Object(asked)) => asked.truss(self.length)?,
            None => return Ok(Vec::new()),
        };
        let found: Vec<_> = self
            .states
            .iter()
            .filter(|f| f.from == name)
            .cloned()
            .collect();
        let (most, other) = extremes(&found);
        let turned = beside.ends[0] > beside.ends[1];
        let mut places = Vec::with_capacity(most.len());
        for (f, other) in most.iter().zip(other) {
            let most = |f: &Forces<'_>| -> Result<[f64; 4], Failure> {
                let mut most = [f64::NEG_INFINITY; 4];
                for forces in in_plane(f, local, least) {
                    let tie = truss.cracked(&forces, f.position.clamp(0.0, 1.0))?.ties[beside.tie];
                    let mut lifts = tie.lifts;
                    if turned {
                        lifts.reverse();
                    }
                    let own = [
                        tie.axial,
                        -tie.axial,
                        lifts[0] - tie.axial,
                        lifts[1] - tie.axial,
                    ];
                    most = std::array::from_fn(|i| most[i].max(own[i]));
                }
                Ok(most)
            };
            let count = f.bending.len() as f64;
            let middle = [0, 1, 2].map(|i| f.bending.iter().map(|row| row[i]).sum::<f64>() / count);
            let still = Forces {
                side: None,
                bending: vec![middle],
                shear: [0, 1].map(|i| (f.shear[i] + other.shear[i]) / 2.0),
                ..f.clone()
            };
            let (most, still) = (most(f)?, most(&still)?);
            let terms = std::array::from_fn(|i| [most[i], still[i]]);
            places.push((along(beside.ends, f.position), terms));
        }
        if turned {
            places.reverse();
        }
        Ok(places)
    }
}
