//! Responses of the whole model to static force patterns.
//!
//! A linear dynamic response is a sum of static responses `K u = force`. Each one is
//! recovered once, and every value of [`CaseResults`] becomes a row with one column per
//! pattern, which the analyses combine in time or by their greatest values.

use crate::cuts::Cuts;
use crate::finite;
use crate::results::{CaseResults, MemberRecovery, SurfaceRecovery};
use engine_assembly::LinearSystem;
use engine_contracts::CaseRef;
use engine_core::{DofIndex, EResult, EngineError, Real};
use engine_linalg::{LinAlgBackend, SparseMatrix};

/// Visits every response of a case, always in the same order.
pub(crate) fn responses(case: &mut CaseResults, mut visit: impl FnMut(&mut Real)) {
    for node in &mut case.nodes {
        node.displacements.iter_mut().for_each(&mut visit);
        node.reactions.iter_mut().for_each(&mut visit);
    }
    for member in &mut case.members {
        member.end_forces_local.iter_mut().for_each(&mut visit);
        for station in &mut member.stations {
            station.forces_local.iter_mut().for_each(&mut visit);
        }
    }
    for point in case.surfaces.iter_mut().flat_map(|s| &mut s.points) {
        point.resultants.iter_mut().for_each(&mut visit);
    }
    for story in &mut case.stories {
        story.visit(&mut visit);
    }
    for strip in &mut case.strips {
        strip.visit(&mut visit);
    }
    for bed in &mut case.beds {
        bed.visit(&mut visit);
    }
}

/// Recovers every pattern, given as free displacements and global force. Returns a case with
/// zeros and the rows, one after another, in the order of [`responses`].
///
/// `members` and `surfaces` have no loads.
pub(crate) fn recover<'a, B: LinAlgBackend>(
    system: &LinearSystem<B>,
    patterns: impl ExactSizeIterator<Item = (&'a [Real], &'a [Real])>,
    members: &[MemberRecovery<'_>],
    surfaces: &[SurfaceRecovery<'_>],
    cuts: &Cuts,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<(CaseResults, Vec<Real>)> {
    let columns = patterns.len();
    let mut rows = Vec::new();
    let mut last = None;
    for (column, (free, force)) in patterns.enumerate() {
        let mut part = CaseResults::recover_force(
            CaseRef(String::new()),
            system,
            free,
            (force, force),
            members,
            surfaces,
            cuts,
            check,
        )?;
        if column == 0 {
            let mut count = 0;
            responses(&mut part, |_| count += 1);
            rows.resize(count * columns, 0.0);
        }
        let mut slots = rows.iter_mut().skip(column).step_by(columns);
        responses(&mut part, |value| {
            if let Some(slot) = slots.next() {
                *slot = *value;
            }
        });
        last = Some(part);
    }
    let mut shape =
        last.ok_or_else(|| EngineError::new("ENG-E-0010", "There are no responses."))?;
    responses(&mut shape, |value| *value = 0.0);
    Ok((shape, rows))
}

/// Copy of `shape` with these values, in the order of [`responses`]. The extremes along the
/// members are still those of `shape`.
pub(crate) fn fill(
    shape: &CaseResults,
    name: &str,
    values: impl IntoIterator<Item = Real>,
) -> EResult<CaseResults> {
    let mut case = shape.clone();
    case.case = CaseRef(name.into());
    let mut values = values.into_iter();
    let mut valid = true;
    responses(&mut case, |slot| {
        if let Some(value) = values.next() {
            valid &= value.is_finite();
            *slot = value;
        }
    });
    if !valid {
        finite(&[Real::NAN])?;
    }
    Ok(case)
}

/// Sum of the translational components of a global force. In equilibrium the ground
/// receives it, through supports or through springs.
pub(crate) fn resultant<B: LinAlgBackend>(
    system: &LinearSystem<B>,
    force: &[Real],
) -> EResult<[Real; 3]> {
    let mut sum = [0.0; 3];
    for (i, value) in force.iter().enumerate() {
        let (_, dof) = system.dof_map().label(DofIndex(i as u32))?;
        if let Some(axis) = sum.get_mut(dof.index()) {
            *axis += value;
        }
    }
    finite(&sum)?;
    Ok(sum)
}

pub(crate) fn multiply(matrix: &SparseMatrix, vector: &[Real]) -> EResult<Vec<Real>> {
    let mut result = vec![0.0; matrix.rows()];
    for (row, out) in result.iter_mut().enumerate() {
        for p in matrix.row_offsets()[row]..matrix.row_offsets()[row + 1] {
            *out += matrix.values()[p] * vector[matrix.column_indices()[p]];
        }
    }
    finite(&result)?;
    Ok(result)
}
