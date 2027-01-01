//! What the infills add to the forces of the members around them. [`crate::concrete_infills`]
//! says where each one leans.
use super::forces::{pair_extremes, Forces};
use super::*;
use crate::concrete_infills::Push;

/// Part of the forces of a place that comes from an infill.
#[derive(Clone)]
pub(in crate::run) struct Part<'a> {
    pub id: &'a str,
    pub shear: [f64; 2],
    /// `[My, Mz]`.
    pub moment: [f64; 2],
}

/// Strut that works: which infill, which of its diagonals, and its compression, N.
type Acting<'p, 'a> = (&'p Push<'a>, usize, f64);

/// Struts that can work at once.
pub(super) struct State<'p, 'a>(Vec<Acting<'p, 'a>>);

pub(super) struct Pushes<'a>(Vec<Push<'a>>);

impl<'a> Pushes<'a> {
    pub fn new(e: &'a input::Execution, options: &'a Options) -> Result<Self, EngineError> {
        Push::solve(e, options).map(Self)
    }

    /// States of the infills around some members in a case or combination: one if its forces
    /// act together. With a spectrum, or with the strength of the infill, each one leans to
    /// either side or to none, whatever the others do.
    pub fn states(
        &self,
        members: &[u32],
        document: &Value,
        name: &str,
        strength: bool,
    ) -> Result<Vec<State<'_, 'a>>, Failure> {
        let mut all = vec![vec![]];
        for push in &self.0 {
            if !members.iter().any(|id| push.reaches(*id)) {
                continue;
            }
            let own = senses(push, document, name, strength)?;
            let mut next = Vec::with_capacity(all.len() * own.len());
            for state in &all {
                for sense in &own {
                    let mut state: Vec<Acting<'_, 'a>> = state.clone();
                    state.extend(sense.map(|(diagonal, force)| (push, diagonal, force)));
                    next.push(state);
                }
            }
            all = next;
        }
        Ok(all.into_iter().map(State).collect())
    }
}

/// What a strut can do in a case: nothing, or a diagonal with its compression.
fn senses(
    push: &Push<'_>,
    document: &Value,
    name: &str,
    strength: bool,
) -> Result<Vec<Option<(usize, f64)>>, Failure> {
    if let (Some(force), true) = (push.strength, strength) {
        let diagonals = (0..push.diagonals.len()).map(|i| Some((i, force)));
        return Ok([None].into_iter().chain(diagonals).collect());
    }
    // Least and largest axial force of the first diagonal less that of the other.
    let mut range = [0.0; 2];
    let mut together = true;
    for (i, &(id, index)) in push.diagonals.iter().enumerate() {
        let found = forces(document, name, Bar::Member(id, index))?;
        together &= found.iter().all(|f| f.side.is_none());
        let axials = || found.iter().flat_map(|f| &f.bending).map(|row| row[0]);
        // One that does not exist yet, in a stage, does nothing.
        let (Some(first), Some(last)) = (axials().next(), axials().next_back()) else {
            continue;
        };
        let [least, most] = if together {
            [(first + last) / 2.0; 2]
        } else {
            [
                axials().fold(f64::INFINITY, f64::min),
                axials().fold(f64::NEG_INFINITY, f64::max),
            ]
        };
        let own = if i == 0 {
            [least, most]
        } else {
            [-most, -least]
        };
        range = [range[0] + own[0], range[1] + own[1]];
    }
    let mut found = Vec::with_capacity(3);
    if range[0] < 0.0 {
        found.push(Some((0, -range[0])));
    }
    if range[1] > 0.0 && push.diagonals.len() == 2 {
        found.push(Some((1, range[1])));
    }
    if found.is_empty() || !together {
        found.insert(0, None);
    }
    Ok(found)
}

impl<'a> State<'_, 'a> {
    /// Adds the push to all the places of a member in one case.
    pub fn add(&self, member: u32, found: &mut [Forces<'a>]) -> Result<(), EngineError> {
        if self.0.is_empty() {
            return Ok(());
        }
        for f in found.iter_mut() {
            for &(push, diagonal, force) in &self.0 {
                let Some([shear, moment]) = push.at(member, f.position, diagonal, force)? else {
                    continue;
                };
                for (sum, value) in f.shear.iter_mut().zip(shear) {
                    *sum += value;
                }
                for row in &mut f.bending {
                    row[1] += moment[0];
                    row[2] += moment[1];
                }
                f.infills.push(Part {
                    id: push.id,
                    shear,
                    moment,
                });
            }
        }
        pair_extremes(found);
        Ok(())
    }
}

/// Writes the parts of a place, if some infill pushes it.
pub(super) fn write(place: &mut Value, parts: &[Part<'_>]) {
    if !parts.is_empty() {
        let each = parts
            .iter()
            .map(|p| json!({"id": p.id, "shear": p.shear, "moment": p.moment}));
        place["infills"] = each.collect();
    }
}
