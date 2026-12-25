//! Modes with what every modal method needs from them.

use super::excitation::Force;
use super::invalid;
use crate::finite;
use crate::patterns::multiply;
use engine_assembly::LinearSystem;
use engine_contracts::MassKind;
use engine_core::{EResult, Real};
use engine_linalg::{DMat, LinAlgBackend, ModeCount, SymFactorization};

/// Modes that respond dynamically. The others follow the load statically.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModeOptions {
    /// Number of modes; the equals of the last one are added.
    pub count: usize,
    /// Mass type.
    pub mass_kind: MassKind,
}

/// Elastic response `K u = force`.
#[derive(Clone, Debug)]
pub(super) struct Elastic {
    pub free: Vec<Real>,
    /// Global.
    pub force: Vec<Real>,
}

#[derive(Clone, Debug)]
pub(super) struct Modes {
    /// ω², ascending.
    pub eigenvalues: Vec<Real>,
    /// Global shapes with `φᵀ M φ = 1`.
    pub shapes: Vec<Vec<Real>>,
    /// Global `M φ`.
    pub inertia: Vec<Vec<Real>>,
}

impl Modes {
    pub fn solve<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        options: ModeOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        if options.count == 0 {
            return Err(invalid("at least one mode is required."));
        }
        let wanted = ModeCount::WithEquals(options.count);
        let spectrum = system.lowest_modes_with_check(options.mass_kind, wanted, check)?;
        if spectrum.rigid_mode_count > 0 || spectrum.eigenvalues.iter().any(|&v| v <= 0.0) {
            return Err(invalid(
                "a mode has no stiffness; restrain the rigid motion of the model.",
            ));
        }
        let count = spectrum.eigenvalues.len();
        let mut shapes = Vec::with_capacity(count);
        let mut inertia = Vec::with_capacity(count);
        for mode in 0..count {
            let values = spectrum.vectors.values().iter().skip(mode);
            let free: Vec<_> = values.step_by(count).copied().collect();
            let shape = system.constraints().expand(&free)?;
            inertia.push(multiply(system.global_mass(options.mass_kind), &shape)?);
            shapes.push(shape);
        }
        Ok(Self {
            eigenvalues: spectrum.eigenvalues,
            shapes,
            inertia,
        })
    }

    pub fn len(&self) -> usize {
        self.eigenvalues.len()
    }

    /// `φ_jᵀ F_k`, one row per mode.
    pub fn project(&self, forces: &[Force]) -> EResult<Vec<Vec<Real>>> {
        let row = |shape: &Vec<Real>| forces.iter().map(|f| dot(shape, &f.global)).collect();
        let rows: Vec<Vec<Real>> = self.shapes.iter().map(row).collect();
        rows.iter().try_for_each(|r| finite(r))?;
        Ok(rows)
    }
}

pub(super) fn dot(a: &[Real], b: &[Real]) -> Real {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// Solves `K u = force` for every global force.
pub(super) fn elastic<B: LinAlgBackend>(
    system: &LinearSystem<B>,
    factor: &dyn SymFactorization,
    forces: Vec<Vec<Real>>,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Vec<Elastic>> {
    let constraints = system.constraints();
    let reduced = forces.iter().map(|f| constraints.project_force(f));
    let reduced = reduced.collect::<EResult<Vec<_>>>()?;
    let free = solve(factor, &reduced, check)?;
    let pairs = free.into_iter().zip(forces);
    Ok(pairs.map(|(free, force)| Elastic { free, force }).collect())
}

/// Solves with a factorization for several right-hand sides, each one a vector.
pub(super) fn solve(
    factor: &dyn SymFactorization,
    columns: &[Vec<Real>],
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Vec<Vec<Real>>> {
    let count = columns.len();
    let rows = columns.first().map_or(0, Vec::len);
    if count == 0 || rows == 0 {
        return Ok(vec![Vec::new(); count]);
    }
    let mut values = vec![0.0; rows * count];
    for (column, source) in columns.iter().enumerate() {
        for (slot, value) in values.iter_mut().skip(column).step_by(count).zip(source) {
            *slot = *value;
        }
    }
    let mut rhs = DMat::new(rows, count, values)?;
    factor.solve_in_place_with_check(&mut rhs, check)?;
    let column = |c: usize| rhs.values().iter().skip(c).step_by(count).copied();
    Ok((0..count).map(|c| column(c).collect()).collect())
}
