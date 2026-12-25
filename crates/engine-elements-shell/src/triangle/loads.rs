//! Temperature and varying loads of the triangle.
use super::strain::{self, CENTER};
use super::{next, Triangle};
use crate::loads::{less_held, no_side, per_node, side_forces, ShellElement};
use crate::section::{FreeStrain, Section};
use crate::{finite, size};
use engine_contracts::{ElementCtx, SurfaceElement, SurfacePoint};
use engine_core::{EResult, Real};
use engine_linalg::DMat;

impl ShellElement for Triangle {
    fn section(&self) -> &Section {
        &self.shell.section
    }

    fn varying_load(
        &self,
        ctx: &ElementCtx<'_>,
        force_per_area: &[[Real; 3]],
    ) -> EResult<Vec<Real>> {
        per_node(force_per_area, 3)?;
        finite(force_per_area.as_flattened())?;
        let area = self.plane(ctx)?.area;
        let mut f = vec![0.0; 18];
        for axis in 0..3 {
            let sum: Real = force_per_area.iter().map(|p| p[axis]).sum();
            for (node, p) in f.chunks_exact_mut(6).zip(force_per_area) {
                node[axis] = area / 12.0 * (sum + p[axis]);
            }
        }
        finite(&f)?;
        Ok(f)
    }

    /// The side moves in the plane as a beam with its two normal rotations, 3/2 times: the
    /// same motion that gives the mean strain of the element.
    fn edge_load(
        &self,
        ctx: &ElementCtx<'_>,
        side: usize,
        force_per_length: [[Real; 3]; 2],
    ) -> EResult<Vec<Real>> {
        if side >= 3 {
            return Err(no_side(side));
        }
        finite(force_per_length.as_flattened())?;
        let plane = self.plane(ctx)?;
        let ends = [side, next(side)[0]];
        let (mut forces, length) = side_forces(ends.map(|i| ctx.coords[i]), force_per_length);
        let mut moments = [0.0; 2];
        if !self.straight[side] {
            let [x, y] = plane.sides[side];
            // To the left of the side, where a positive rotation moves it.
            let across: [Real; 3] =
                std::array::from_fn(|i| (x * plane.axes[1][i] - y * plane.axes[0][i]) / length);
            let [start, end] = force_per_length.map(|q| crate::geometry::dot(q, across));
            let scale = strain::SIDE_BENDING * length * length;
            moments = [
                scale * (start / 20.0 + end / 30.0),
                -scale * (start / 30.0 + end / 20.0),
            ];
            // They turn with the side, so that the whole keeps the moment of the load.
            let turn = (moments[0] + moments[1]) / length;
            for (sign, force) in [1.0, -1.0].into_iter().zip(&mut forces) {
                for (sum, across) in force.iter_mut().zip(across) {
                    *sum += sign * turn * across;
                }
            }
        }
        let mut f = vec![0.0; 18];
        for ((node, force), moment) in ends.into_iter().zip(forces).zip(moments) {
            for axis in 0..3 {
                f[6 * node + axis] = force[axis];
                f[6 * node + 3 + axis] = moment * plane.axes[2][axis];
            }
        }
        finite(&f)?;
        Ok(f)
    }

    fn free_strain_load(&self, ctx: &ElementCtx<'_>, free: &FreeStrain) -> EResult<Vec<Real>> {
        finite(&free.components())?;
        let plane = self.plane(ctx)?;
        let f = self
            .strains(&plane)?
            .constant_work(&self.section().held(free));
        let f = plane.global_vector(&f);
        finite(&f)?;
        Ok(f.to_vec())
    }

    fn recover_with(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
    ) -> EResult<Vec<SurfacePoint>> {
        finite(&free.components())?;
        let mut points = self.recover_surface(ctx, u_e)?;
        less_held(&mut points, &self.section().held(free))?;
        Ok(points)
    }

    fn geometric_stiffness_with(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
    ) -> EResult<DMat> {
        finite(&free.components())?;
        size(u_e, 18)?;
        let plane = self.plane(ctx)?;
        let u = plane.local_vector(u_e);
        let mut forces = self.strains(&plane)?.resultants(CENTER, &u);
        for (force, held) in forces.iter_mut().zip(self.section().held(free)) {
            *force -= held;
        }
        let kg = plane.global_matrix(&strain::geometric(&plane, forces));
        finite(kg.as_flattened())?;
        Self::matrix(&kg)
    }
}
