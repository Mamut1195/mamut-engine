//! Temperature and loads that change inside an element or act on its sides.
use crate::section::{FreeStrain, Section};
use crate::{finite, invalid, matrices, size, Condensed, Geometry, Shell};
use engine_contracts::{ElementCtx, MemberLoad, SurfaceElement, SurfacePoint};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_linalg::DMat;

/// What [`Shell`] and [`Triangle`](crate::Triangle) do beyond the contract of a surface
/// element. Vectors of forces are global, node then DOF, as those of `load_vector`.
///
/// Free strains act in three steps: [`Self::free_strain_load`] adds nodal loads, the model is
/// solved with them, and [`Self::recover_with`] takes them away from the strains.
///
/// ```
/// use engine_contracts::{ElementCtx, ElementParams};
/// use engine_core::Dim;
/// use engine_elements_shell::{section::FreeStrain, Shell, ShellElement};
/// let wall = Shell::new(30e9, 0.2, 0.2, 2400.0, None)?;
/// let ctx = ElementCtx {
///     dim: Dim::D3,
///     coords: &[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 2.0, 0.0], [0.0, 2.0, 0.0]],
///     params: &ElementParams::default(),
/// };
/// // 20 K more all over, with every node held.
/// let warm = FreeStrain::homogeneous(1e-5, 0.2, [20.0, 20.0])?;
/// let held = wall.recover_with(&ctx, &[0.0; 24], &warm)?;
/// assert!((held[0].resultants[0] + 30e9 * 0.2 * 2e-4 / 0.8).abs() < 1.0);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
pub trait ShellElement: SurfaceElement {
    /// Section of the element.
    fn section(&self) -> &Section;

    /// Nodal loads of a force per area with the global value `[px, py, pz]`, N/m², at each
    /// node, interpolated with the shapes of the element. Exact for it.
    ///
    /// # Errors
    /// `ENG-E-0010` unless there is one value per node; `ENG-E-0008` for values that are not
    /// finite; those of the geometry.
    fn varying_load(
        &self,
        ctx: &ElementCtx<'_>,
        force_per_area: &[[Real; 3]],
    ) -> EResult<Vec<Real>>;

    /// [`Self::varying_load`] of a pressure along the local +z, N/m² at each node.
    ///
    /// # Errors
    /// As [`Self::varying_load`].
    fn varying_pressure(&self, ctx: &ElementCtx<'_>, pressure: &[Real]) -> EResult<Vec<Real>> {
        let normal = self.axes(ctx)?[2];
        let loads: Vec<_> = pressure.iter().map(|p| normal.map(|n| p * n)).collect();
        self.varying_load(ctx, &loads)
    }

    /// Nodal loads of a force along a side, in global axes and N/m, linear between its value
    /// at each end. Side `k` goes from the node `k` to the next one, counted from zero.
    ///
    /// The sides of a triangle that are not beside a quadrilateral bend in the plane, so a
    /// load across them there also gives moments about the normal: ±q·side²/8 when it is
    /// uniform. Without them, the forces next to the load are wrong by up to a fourth however
    /// fine the mesh.
    ///
    /// # Errors
    /// `ENG-E-0010` for a side that does not exist; `ENG-E-0008` for values that are not
    /// finite; those of the geometry.
    fn edge_load(
        &self,
        ctx: &ElementCtx<'_>,
        side: usize,
        force_per_length: [[Real; 3]; 2],
    ) -> EResult<Vec<Real>>;

    /// Nodal loads that move a free element as the free strains do.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; those of the geometry.
    fn free_strain_load(&self, ctx: &ElementCtx<'_>, free: &FreeStrain) -> EResult<Vec<Real>>;

    /// [`SurfaceElement::recover_surface`] for the strains less the free ones, which cause no
    /// force.
    ///
    /// # Errors
    /// As `recover_surface`.
    fn recover_with(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
    ) -> EResult<Vec<SurfacePoint>>;

    /// Geometric stiffness for the membrane forces of [`Self::recover_with`]: a shell that is
    /// heated and held may buckle.
    ///
    /// # Errors
    /// As `Element::geometric_stiffness`.
    fn geometric_stiffness_with(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
    ) -> EResult<DMat>;
}

/// Sum of the strains without stress among the loads, if there are any. ENG-E-0013 for loads
/// that are not of a surface.
pub(crate) fn strain_of(loads: &[MemberLoad]) -> EResult<Option<FreeStrain>> {
    let mut sum: Option<[Real; 6]> = None;
    for load in loads {
        match load {
            MemberLoad::Surface { .. }
            | MemberLoad::Pressure { .. }
            | MemberLoad::SurfaceNodal { .. } => {}
            MemberLoad::SurfaceStrain {
                membrane,
                curvature,
            } => {
                let sum = sum.get_or_insert([0.0; 6]);
                for (sum, value) in sum.iter_mut().zip(membrane.iter().chain(curvature)) {
                    *sum += value;
                }
            }
            _ => return Err(crate::unsupported_load()),
        }
    }
    Ok(sum.map(FreeStrain::of))
}

/// The forces of [`MemberLoad::SurfaceNodal`] as an element vector.
pub(crate) fn nodal(forces: &[[Real; 6]], nodes: usize) -> EResult<Vec<Real>> {
    per_node(forces, nodes)?;
    finite(forces.as_flattened())?;
    Ok(forces.concat())
}

/// Checks one value per node.
pub(crate) fn per_node<T>(values: &[T], nodes: usize) -> EResult<()> {
    if values.len() != nodes {
        return Err(invalid(&format!(
            "Shell: {} values for {nodes} nodes; give one per node.",
            values.len()
        )));
    }
    Ok(())
}

/// Forces at both ends of a side, straight between them, and its length.
pub(crate) fn side_forces(
    [a, b]: [[Real; 3]; 2],
    [start, end]: [[Real; 3]; 2],
) -> ([[Real; 3]; 2], Real) {
    let [x, y, z]: [Real; 3] = std::array::from_fn(|i| b[i] - a[i]);
    let length = math::hypot(math::hypot(x, y), z);
    let share = |near: [Real; 3], far: [Real; 3]| {
        std::array::from_fn(|i| length * (near[i] / 3.0 + far[i] / 6.0))
    };
    ([share(start, end), share(end, start)], length)
}

pub(crate) fn no_side(side: usize) -> engine_core::EngineError {
    invalid(&format!(
        "Shell: there is no side {side}; they are counted from zero, one per node."
    ))
}

/// Takes the forces that hold the free strains back away from the resultants.
pub(crate) fn less_held(points: &mut [SurfacePoint], held: &[Real; 9]) -> EResult<()> {
    for point in points {
        for (value, held) in point.resultants.iter_mut().zip(held) {
            *value -= held;
        }
        finite(&point.resultants)?;
    }
    Ok(())
}

impl Shell {
    /// Displacements without those of the rigid arms that the free strains make longer.
    ///
    /// The arms of a warped element grow as the plane does on average. A warped element that
    /// is free and heated evenly then only gets larger, without forces.
    fn without_arms(&self, g: &Geometry, u: &[Real], free: &FreeStrain) -> Vec<Real> {
        let arms = g.global_vector(&g.longer_arms(arm_rate(free)));
        u.iter().zip(arms).map(|(u, a)| u - a).collect()
    }
}

fn arm_rate(free: &FreeStrain) -> Real {
    (free.membrane[0] + free.membrane[1]) / 2.0
}

impl ShellElement for Shell {
    fn section(&self) -> &Section {
        &self.section
    }

    fn varying_load(
        &self,
        ctx: &ElementCtx<'_>,
        force_per_area: &[[Real; 3]],
    ) -> EResult<Vec<Real>> {
        per_node(force_per_area, 4)?;
        finite(force_per_area.as_flattened())?;
        let g = self.geometry(ctx)?;
        let mut f = [0.0; 24];
        for point in g.gauss() {
            let here = std::array::from_fn(|axis| {
                let values = point.n.iter().zip(force_per_area);
                values.map(|(n, p)| n * p[axis]).sum()
            });
            let here = g.to_local(here);
            for (node, n) in f.chunks_exact_mut(6).zip(point.n) {
                for (sum, p) in node.iter_mut().zip(here) {
                    *sum += n * p * point.area;
                }
            }
        }
        let f = g.global_vector(&f);
        finite(&f)?;
        Ok(f.to_vec())
    }

    fn edge_load(
        &self,
        ctx: &ElementCtx<'_>,
        side: usize,
        force_per_length: [[Real; 3]; 2],
    ) -> EResult<Vec<Real>> {
        if side >= 4 {
            return Err(no_side(side));
        }
        finite(force_per_length.as_flattened())?;
        self.geometry(ctx)?;
        let ends = [side, (side + 1) % 4];
        let (forces, _) = side_forces(ends.map(|i| ctx.coords[i]), force_per_length);
        let mut f = vec![0.0; 24];
        for (node, force) in ends.into_iter().zip(forces) {
            f[6 * node..6 * node + 3].copy_from_slice(&force);
        }
        finite(&f)?;
        Ok(f)
    }

    fn free_strain_load(&self, ctx: &ElementCtx<'_>, free: &FreeStrain) -> EResult<Vec<Real>> {
        finite(&free.components())?;
        let g = self.geometry(ctx)?;
        let condensed = Condensed::new(&self.section, &g)?;
        let mut f = condensed.constant_work(&g, &self.section.held(free));
        let arms = g.longer_arms(arm_rate(free));
        for (sum, row) in f.iter_mut().zip(&condensed.stiffness) {
            *sum += matrices::dot(row, &arms);
        }
        let f = g.global_vector(&f);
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
        size(u_e, 24)?;
        let g = self.geometry(ctx)?;
        let mut points = self.recover_surface(ctx, &self.without_arms(&g, u_e, free))?;
        less_held(&mut points, &self.section.held(free))?;
        Ok(points)
    }

    fn geometric_stiffness_with(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
    ) -> EResult<DMat> {
        finite(&free.components())?;
        size(u_e, 24)?;
        let g = self.geometry(ctx)?;
        let u = g.local_vector(&self.without_arms(&g, u_e, free));
        let held = self.section.held(free);
        let kg = g.global_matrix(&matrices::geometric(&self.section, &g, &u, &held)?);
        finite(kg.as_flattened())?;
        Self::matrix(&kg)
    }
}
