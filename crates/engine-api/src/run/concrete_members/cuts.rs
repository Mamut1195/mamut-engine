//! Bars of `concrete_design.members` that do not go along the whole member.
//!
//! A bar cannot take its whole force next to where it is cut: it grows in a straight line from
//! zero over the anchorage length that the caller gives. Here each group works in every place
//! with that share of its area, and the places where the bars change are compared too, on both
//! sides. See `provenance/ENG-SEC-005.md`.
use super::forces::{between, jump, pair_extremes};
use super::*;
use crate::concrete_members::Cut;
use crate::concrete_sections::{Choice, Input};
use std::cell::RefCell;
use std::rc::Rc;

/// Distance x/L under which two places are the same.
const NEAR: f64 = 1e-9;

/// Bars of a check along a member of some length.
pub(super) struct Cuts<'a> {
    cuts: &'a [Object<Cut>],
    length: f64,
}

impl<'a> Cuts<'a> {
    pub fn new(cuts: &'a [Object<Cut>], length: f64) -> Self {
        Self { cuts, length }
    }

    /// Adds the places where the bars change. Where a bar starts or ends there are two: just
    /// before and just after.
    ///
    /// Between two stations the forces follow from equilibrium when they act together. Those of
    /// a spectrum do not: a place has then the forces of the stations on both sides, which
    /// enclose its own because every mode changes in a straight line between them.
    pub fn places<'f>(&self, found: Vec<Forces<'f>>) -> Vec<Forces<'f>> {
        if self.cuts.is_empty() || found.is_empty() {
            return found;
        }
        let mut steps = Vec::new();
        let mut kinks = Vec::new();
        for Object(cut) in self.cuts {
            let [from, to] = cut.range;
            steps.extend([from, to]);
            kinks.push(from + cut.anchorage[0] / self.length);
            kinks.push(to - cut.anchorage[1] / self.length);
        }
        let inside = |x: &f64| NEAR < *x && *x < 1.0 - NEAR;
        let ordered = |mut all: Vec<f64>| {
            all.retain(inside);
            all.sort_by(f64::total_cmp);
            all.dedup_by(|a, b| *a - *b <= NEAR);
            all
        };
        let steps = ordered(steps);
        kinks.retain(|x| steps.iter().all(|s| (s - x).abs() > NEAR));
        let mut every: Vec<_> = steps.iter().map(|&x| (x, true)).collect();
        every.extend(ordered(kinks).into_iter().map(|x| (x, false)));
        every.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut all: Vec<Forces<'f>> = Vec::with_capacity(found.len() + 2 * every.len());
        let mut add = |place: Forces<'f>, step: bool| {
            let sides: &[Beside] = if step {
                &[Beside::Before, Beside::After]
            } else {
                &[Beside::Same]
            };
            all.extend(sides.iter().map(|&beside| Forces {
                beside,
                ..place.clone()
            }));
        };
        for (i, f) in found.iter().enumerate() {
            let near = |g: Option<&Forces<'_>>| {
                g.is_some_and(|g| g.side == f.side && (g.position - f.position).abs() <= NEAR)
            };
            let step = steps.iter().any(|s| (s - f.position).abs() <= NEAR);
            let before = i.checked_sub(1).and_then(|i| found.get(i));
            match (step, near(before), near(found.get(i + 1))) {
                // A jump already has both sides.
                (true, true, _) => add_one(&mut add, f, Beside::After),
                (true, _, true) => add_one(&mut add, f, Beside::Before),
                _ => add(f.clone(), step),
            }
            let Some(next) = found.get(i + 1) else {
                continue;
            };
            if next.side != f.side || jump(f, next) {
                continue;
            }
            for &(x, step) in &every {
                if f.position + NEAR < x && x < next.position - NEAR {
                    for place in middle(f, next, x, self.length) {
                        add(place, step);
                    }
                }
            }
        }
        pair_extremes(&mut all);
        all
    }

    /// Share of its area with which each group of the section works in a place.
    pub fn shares(&self, groups: usize, f: &Forces<'_>) -> Vec<f64> {
        let mut shares = vec![1.0; groups];
        for Object(cut) in self.cuts {
            shares[cut.group] = 0.0;
        }
        for Object(cut) in self.cuts {
            let share = self.share(cut, f);
            let own = &mut shares[cut.group];
            *own = share.max(*own);
        }
        shares
    }

    fn share(&self, cut: &Cut, f: &Forces<'_>) -> f64 {
        let (x, [from, to]) = (f.position, cut.range);
        let beside = match f.beside {
            Beside::Same if x >= 1.0 - NEAR => Beside::Before,
            beside => beside,
        };
        let there = match beside {
            Beside::Before => from + NEAR < x && x <= to + NEAR,
            _ => from - NEAR <= x && x < to - NEAR,
        };
        if !there {
            return 0.0;
        }
        let grown = |distance: f64, anchorage: f64| {
            if anchorage > 0.0 {
                (distance * self.length / anchorage).clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        grown(x - from, cut.anchorage[0]).min(grown(to - x, cut.anchorage[1]))
    }
}

/// Adds a place on one side only.
fn add_one<'f>(add: &mut impl FnMut(Forces<'f>, bool), f: &Forces<'f>, beside: Beside) {
    let mut place = f.clone();
    place.beside = beside;
    add(place, false);
}

/// Forces between two stations of the same results.
fn middle<'f>(a: &Forces<'f>, b: &Forces<'f>, x: f64, length: f64) -> Vec<Forces<'f>> {
    let distance = b.position - a.position;
    let share = (x - a.position) / distance;
    let mix = |a: f64, b: f64| a + share * (b - a);
    if a.side.is_none() && a.bending.len() == 1 && b.bending.len() == 1 {
        return vec![Forces {
            position: x,
            bending: vec![between(a, b, share, distance * length)],
            shear: [0, 1].map(|i| mix(a.shear[i], b.shear[i])),
            torsion: mix(a.torsion, b.torsion),
            ..a.clone()
        }];
    }
    let mut both = a.clone();
    both.position = x;
    both.bending.extend(b.bending.iter().copied());
    let larger = |a: f64, b: f64| if b.abs() > a.abs() { b } else { a };
    both.shear = [0, 1].map(|i| larger(a.shear[i], b.shear[i]));
    both.torsion = larger(a.torsion, b.torsion);
    vec![both]
}

/// Sections with some bars at part of their area, which many places repeat.
pub(super) struct Sections<'a> {
    options: &'a Options,
    input: &'a Input,
    built: RefCell<Vec<(Vec<f64>, Rc<Built>)>>,
}

impl<'a> Sections<'a> {
    pub fn new(options: &'a Options, input: &'a Input) -> Self {
        Self {
            options,
            input,
            built: RefCell::new(vec![]),
        }
    }

    /// The section of a place with its tendons and its cut bars, or none if it is the whole one.
    pub fn at(&self, cuts: &Cuts<'_>, f: &Forces<'_>) -> Result<Option<Rc<Built>>, EngineError> {
        let shares = cuts.shares(self.input.groups(), f);
        let whole = shares.iter().all(|s| *s == 1.0);
        if f.tendons.is_empty() {
            return if whole {
                Ok(None)
            } else {
                self.with(&shares).map(Some)
            };
        }
        let strands: Vec<_> = f.tendons.iter().map(|t| t.strand.clone()).collect();
        let choice = Choice {
            shares: if whole { vec![] } else { shares },
            ..Choice::default()
        };
        let built = self.options.build_with(self.input, &choice, &strands)?;
        Ok(Some(Rc::new(built)))
    }

    fn with(&self, shares: &[f64]) -> Result<Rc<Built>, EngineError> {
        let known = self.built.borrow();
        if let Some((_, parts)) = known.iter().find(|(own, _)| own == shares) {
            return Ok(Rc::clone(parts));
        }
        drop(known);
        if self.input.is_bare(shares) {
            return Err(EngineError::new(
                "ENG-E-0010",
                "no bar of the section works here: `bars` cuts all of them, or this is the end of their anchorage. Extend one, or give 0 in `anchorage` for an end that is held.",
            ));
        }
        let choice = Choice {
            shares: shares.to_vec(),
            ..Choice::default()
        };
        let parts = Rc::new(self.options.build(self.input, &choice)?);
        self.built
            .borrow_mut()
            .push((shares.to_vec(), Rc::clone(&parts)));
        Ok(parts)
    }
}
