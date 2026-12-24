//! Moments that a slender member adds between its ends.
use super::forces::{diagram, Forces};
use crate::concrete_members::Slenderness;
use engine_core::{EResult, EngineError};
use engine_design::member::{slender_moments, Slender};

/// Adds them to the forces of one case or combination, which cover the whole member.
pub(super) fn bend(input: &Slenderness, length: f64, found: &mut [Forces<'_>]) -> EResult<()> {
    // It adds nothing at the ends, so they alone would hide it.
    if !found.iter().any(|f| (0.25..=0.75).contains(&f.position)) {
        let text = "`slenderness` needs a position between 0.25 and 0.75.";
        return Err(EngineError::new("ENG-E-0010", text));
    }
    let factors = input.length_factors.unwrap_or([1.0; 2]);
    let member = |axis: usize, axial: f64| Slender {
        length,
        stiffness: input.stiffness[axis] / (factors[axis] * factors[axis]),
        compression: (-axial).max(0.0),
        bow: input.bow[axis],
    };
    let together = found.iter().all(|f| f.side.is_none());
    let least = found
        .iter()
        .flat_map(|f| &f.bending)
        .fold(0.0, |least: f64, row| least.min(row[0]));
    for axis in 0..2 {
        if together {
            let (pieces, ends) = diagram(found, axis, length);
            let added = slender_moments(&pieces, &member(axis, least))?;
            for (f, end) in found.iter_mut().zip(ends) {
                f.bending[0][axis + 1] += end.map_or(0.0, |i| added[i].end);
            }
        } else {
            // The maxima along the member do not act together: only the largest is known.
            let rows = found.iter().flat_map(|f| &f.bending);
            let largest = rows.fold(0.0, |m: f64, row| m.max(row[axis + 1].abs()));
            for f in found.iter_mut() {
                for row in &mut f.bending {
                    let added = member(axis, row[0]).most_added(f.position * length, largest)?;
                    row[axis + 1] += added.copysign(row[axis + 1]);
                }
            }
        }
    }
    if input.bow == [0.0; 2] {
        return Ok(());
    }
    for f in found {
        let mut rows = Vec::with_capacity(4 * f.bending.len());
        for row in &f.bending {
            for axis in (0..2).filter(|axis| input.bow[*axis] > 0.0) {
                let axial = if together { least } else { row[0] };
                let moment = member(axis, axial).bow_moment(f.position * length)?;
                for sign in [1.0, -1.0] {
                    let mut row = *row;
                    row[axis + 1] += sign * moment;
                    rows.push(row);
                }
            }
        }
        f.bending = rows;
    }
    Ok(())
}
