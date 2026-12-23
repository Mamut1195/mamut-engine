//! Static response of the mass that the requested modes do not represent.

use super::invalid;
use crate::modal::ModalResults;
use crate::patterns::multiply;
use engine_assembly::LinearSystem;
use engine_core::{EResult, Real};
use engine_linalg::{DMat, LinAlgBackend, SymFactorization};
use engine_loads::mass::rigid_translation;

/// Response `K u = force` to a unit acceleration, with `force = M (r − Σ_n Γ_n φ_n)`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pattern {
    pub free: Vec<Real>,
    pub force: Vec<Real>,
}

/// One pattern per direction if any of them is `needed`; otherwise none.
pub(super) fn patterns<B: LinAlgBackend>(
    system: &mut LinearSystem<B>,
    modal: &ModalResults,
    units: &[[Real; 3]],
    needed: bool,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Vec<Pattern>> {
    if !needed {
        return Ok(vec![]);
    }
    reject_imposed(system)?;
    let mut forces = Vec::with_capacity(units.len());
    for (d, unit) in units.iter().enumerate() {
        check()?;
        let mut shape = rigid_translation(system.dof_map(), *unit)?;
        for (value, prescribed) in shape
            .iter_mut()
            .zip(system.constraints().prescribed_values())
        {
            if prescribed.is_some() {
                *value = 0.0;
            }
        }
        for mode in &modal.modes {
            let factor = mode.participation[d].factor;
            for (value, phi) in shape.iter_mut().zip(&mode.global_shape) {
                *value -= factor * phi;
            }
        }
        forces.push(multiply(system.global_mass(modal.mass_kind), &shape)?);
    }
    let factor = system.factorize_free()?;
    solve(system, factor.as_ref(), forces, check)
}

/// Solves `K u = force` for every global force, with the factorization of K.
pub(super) fn solve<B: LinAlgBackend>(
    system: &LinearSystem<B>,
    factor: &dyn SymFactorization,
    forces: Vec<Vec<Real>>,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Vec<Pattern>> {
    let (rows, columns) = (system.constraints().free_dofs().len(), forces.len());
    let mut loads = vec![0.0; rows * columns];
    for (column, force) in forces.iter().enumerate() {
        let reduced = system.constraints().project_force(force)?;
        for (row, value) in reduced.into_iter().enumerate() {
            loads[row * columns + column] = value;
        }
    }
    check()?;
    let loads = DMat::new(rows, columns, loads)?;
    let solved = factor.solve_with_check(&loads, check)?;
    let column = |c: usize| solved.values().iter().skip(c).step_by(columns).copied();
    let patterns = forces.into_iter().enumerate();
    Ok(patterns
        .map(|(c, force)| Pattern {
            free: column(c).collect(),
            force,
        })
        .collect())
}

/// The response to an acceleration is linear only with supports that do not move.
pub(super) fn reject_imposed<B: LinAlgBackend>(system: &LinearSystem<B>) -> EResult<()> {
    let prescribed = system.constraints().prescribed_values();
    if prescribed.iter().flatten().any(|v| *v != 0.0) {
        return Err(invalid(
            "The model has imposed displacements; solve them in a static case.",
        ));
    }
    Ok(())
}
