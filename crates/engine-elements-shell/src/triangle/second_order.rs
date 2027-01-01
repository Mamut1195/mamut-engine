//! The triangle whose mean membrane force acts on the slopes of its sides.
use super::strain::{self, Vector};
use super::Triangle;
use crate::loads::less_held;
use crate::matrices::dot;
use crate::section::FreeStrain;
use crate::{finite, size};
use engine_contracts::{ElementCtx, ElementResponse, SurfaceElement, SurfacePoint};
use engine_core::{EResult, Real};

/// Half the products of the gradients of the linear displacements, constant in the element,
/// and their derivative.
fn stretch(gradients: &[[Real; 2]; 3], u: &Vector) -> ([Real; 3], [Vector; 3]) {
    let (mut strain, mut rows) = ([0.0; 3], [[0.0; 18]; 3]);
    for axis in 0..3 {
        let [x, y]: [Real; 2] = std::array::from_fn(|along| {
            let nodes = gradients.iter().enumerate();
            nodes.map(|(i, d)| d[along] * u[6 * i + axis]).sum()
        });
        for (sum, part) in strain.iter_mut().zip([0.5 * x * x, 0.5 * y * y, x * y]) {
            *sum += part;
        }
        for (i, [dx, dy]) in gradients.iter().enumerate() {
            let parts = [x * dx, y * dy, x * dy + y * dx];
            for (row, part) in rows.iter_mut().zip(parts) {
                row[6 * i + axis] += part;
            }
        }
    }
    (strain, rows)
}

impl Triangle {
    /// The energy is that of the elastic triangle with the stretch added to its mean strain:
    /// the strains that change inside the element have no mean, so they do not meet it.
    /// The forces of the free strain on the undeformed element are those of
    /// `ShellElement::free_strain_load`, and here they only act on the slopes: the internal
    /// force and its derivative along `rate` balance that load.
    pub(crate) fn respond_second_order(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
        rate: Option<&FreeStrain>,
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        size(u_e, 18)?;
        let plane = self.plane(ctx)?;
        let u = plane.local_vector(u_e);
        let strains = self.strains(&plane)?;
        let mut k = strains.stiffness();
        let mean = strains.mean_forces();
        let moduli = &self.shell.section.moduli;
        let (extra, turned) = stretch(&plane.gradients(), &u);
        let more: [Real; 3] = std::array::from_fn(|i| dot(&moduli[i][..3], &extra));
        let held = self.shell.section.held(free);
        let mut forces = [0.0; 8];
        for (i, force) in forces.iter_mut().take(3).enumerate() {
            *force = dot(&mean[i], &u) + more[i] - held[i];
        }
        let mut force: Vector = std::array::from_fn(|a| dot(&k[a], &u));
        for (a, sum) in force.iter_mut().enumerate() {
            let own = (0..3).map(|i| mean[i][a] * extra[i] + turned[i][a] * forces[i]);
            *sum += plane.area * own.sum::<Real>();
        }
        let geometric = strain::geometric(&plane, forces);
        for (a, row) in k.iter_mut().enumerate() {
            for (b, sum) in row.iter_mut().enumerate() {
                let own = (0..3).map(|i| {
                    let both = mean[i][a] * turned[i][b] + turned[i][a] * mean[i][b];
                    let stretched = (0..3).map(|j| moduli[i][j] * turned[j][b]);
                    both + turned[i][a] * stretched.sum::<Real>()
                });
                *sum += plane.area * own.sum::<Real>() + geometric[a][b];
            }
        }
        let force = plane.global_vector(&force).to_vec();
        finite(&force)?;
        let along = rate.map(|rate| {
            let held = self.shell.section.held(rate);
            let change: Vector = std::array::from_fn(|a| {
                -plane.area * (0..3).map(|i| turned[i][a] * held[i]).sum::<Real>()
            });
            plane.global_vector(&change).to_vec()
        });
        let along = along.unwrap_or_default();
        finite(&along)?;
        let response = ElementResponse {
            internal_force: force,
            tangent: Self::matrix(&plane.global_matrix(&k))?,
            trial_state: vec![],
        };
        Ok((response, along))
    }

    /// Resultants at the center and the corners, with the stretch in their strain and without
    /// the free one.
    pub(crate) fn recover_second_order(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
    ) -> EResult<Vec<SurfacePoint>> {
        let mut points = self.recover_surface(ctx, u_e)?;
        let plane = self.plane(ctx)?;
        let (extra, _) = stretch(&plane.gradients(), &plane.local_vector(u_e));
        for point in &mut points {
            for (sum, row) in point.resultants.iter_mut().zip(&self.shell.section.moduli) {
                *sum += dot(&row[..3], &extra);
            }
        }
        less_held(&mut points, &self.shell.section.held(free))?;
        Ok(points)
    }
}
