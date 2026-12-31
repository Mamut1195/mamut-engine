//! The three-node shell. Side k goes from node k to the next one.
mod loads;
mod plane;
mod second_order;
mod strain;

use crate::{
    finite, invalid, matrices, section::Section, size, unsupported_load, Shell, ShellElement,
};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad, SurfaceElement,
    SurfacePoint,
};
use engine_core::{ContractId, Dof, EResult, EngineError, Real};
use engine_linalg::DMat;
pub(crate) use plane::Plane;
use strain::{Strains, CENTER, CORNERS};

/// Elastic three-node shell, for irregular plans, openings, and changes of mesh size.
///
/// It has the material, the DOFs, the resultants, and the signs of [`Shell`]:
/// - membrane: the normal rotations of the nodes bend the sides, so a wall one element
///   deep bends without locking and beams can frame into it;
/// - bending: independent rotations plus one internal mode per side, so thin plates do
///   not lock, the moments are linear inside the element, and the shear is in equilibrium.
///
/// The order of the nodes only changes the side that +z looks to and, without `axis`,
/// local x, which goes along side 1-2. The natural coordinates `[r, s]` of the nodes are
/// `[0, 0]`, `[1, 0]`, and `[0, 1]`.
///
/// A force per length q on the border of the mesh and in its plane, normal to a side, is
/// exact with q·side/2 at each end and the moments ±q·side²/8 of the bent side:
/// [`ShellElement::edge_load`](crate::ShellElement::edge_load) gives them. Derivation in
/// `provenance/ENG-ELM-012.md`.
///
/// ```
/// use engine_contracts::{Element, ElementCtx, ElementParams, MemberLoad};
/// use engine_core::Dim;
/// use engine_elements_shell::Triangle;
/// let slab = Triangle::new(30e9, 0.2, 0.2, 2400.0, None)?;
/// let ctx = ElementCtx {
///     dim: Dim::D3,
///     coords: &[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
///     params: &ElementParams::default(),
/// };
/// let load = MemberLoad::Surface { force_per_area: [0.0, 0.0, -5e3] };
/// let forces = slab.load_vector(&ctx, &load)?;
/// assert!((forces[2] + 5e3).abs() < 1e-9); // a third of 5 kN/m² over 3 m²
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Triangle {
    shell: Shell,
    /// Sides that stay straight in the plane, as those of [`Shell`].
    straight: [bool; 3],
}

impl Triangle {
    /// Same values and errors as [`Shell::new`], but without `axis` local x goes from the
    /// first node to the second.
    pub fn new(
        e: Real,
        nu: Real,
        thickness: Real,
        density: Real,
        axis: Option<[Real; 3]>,
    ) -> EResult<Self> {
        Ok(Self {
            shell: Shell::new(e, nu, thickness, density, axis)?,
            straight: [false; 3],
        })
    }

    /// Any section, with its axes x and y along those of the shell; without `axis`, x goes
    /// from the first node to the second. Errors as [`Shell::with_section`].
    ///
    /// The stiffness in the plane is tuned to bend a rectangle of two triangles exactly when
    /// the section is orthotropic along its own axes. Other sections converge as well.
    pub fn with_section(section: Section, axis: Option<[Real; 3]>) -> EResult<Self> {
        Ok(Self {
            shell: Shell::with_section(section, axis)?,
            straight: [false; 3],
        })
    }

    pub(crate) fn of(self, section: Section) -> Self {
        Self {
            shell: self.shell.of(section),
            ..self
        }
    }

    /// Marks the sides 1-2, 2-3, and 3-1 that the mesh shares with a four-node [`Shell`],
    /// whose sides stay straight in the plane.
    ///
    /// With them marked, a constant membrane force crosses from one element to the other
    /// exactly. Without them, the triangle leaves a moment about the normal of N·side²/8 at
    /// the ends of those sides, an error that a finer mesh does not reduce. Mark no other
    /// side: straight sides make a wall of triangles stiffer.
    #[must_use]
    pub fn beside_quads(self, sides: [bool; 3]) -> Self {
        Self {
            straight: sides,
            ..self
        }
    }

    fn plane(&self, ctx: &ElementCtx<'_>) -> EResult<Plane> {
        Plane::new(ctx, self.shell.axis)
    }

    fn strains(&self, plane: &Plane) -> EResult<Strains> {
        Strains::new(&self.shell.section, plane, self.straight)
    }

    fn matrix(rows: &strain::Matrix) -> EResult<DMat> {
        DMat::new(18, 18, rows.as_flattened().to_vec())
    }
}

impl Element for Triangle {
    fn kind(&self) -> &'static str {
        "shell.triangle_elastic"
    }
    fn contract(&self) -> ContractId {
        ContractId::new("element", 1, 0)
    }
    fn n_nodes(&self) -> usize {
        3
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        self.shell.dofs_per_node()
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        size(committed, 0)?;
        size(u_e, 18)?;
        let plane = self.plane(ctx)?;
        let k = plane.global_matrix(&self.strains(&plane)?.stiffness());
        let force: Vec<Real> = k.iter().map(|row| matrices::dot(row, u_e)).collect();
        finite(&force)?;
        Ok(ElementResponse {
            internal_force: force,
            tangent: Self::matrix(&k)?,
            trial_state: vec![],
        })
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        if self.shell.section.mass == 0.0 {
            return Ok(None);
        }
        let plane = self.plane(ctx)?;
        Self::matrix(&strain::mass(&self.shell.section, &plane, kind)).map(Some)
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        self.shell.self_weight(acceleration)
    }
    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Option<DMat>> {
        size(committed, 0)?;
        size(u_e, 18)?;
        let plane = self.plane(ctx)?;
        let forces = self
            .strains(&plane)?
            .resultants(CENTER, &plane.local_vector(u_e));
        let kg = plane.global_matrix(&strain::geometric(&plane, forces));
        finite(kg.as_flattened())?;
        Self::matrix(&kg).map(Some)
    }
    /// The membrane forces come from the same as in [`Shell`].
    fn loaded_geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Option<DMat>> {
        match crate::loads::strain_of(loads)? {
            Some(free) => {
                size(committed, 0)?;
                self.geometric_stiffness_with(ctx, u_e, &free).map(Some)
            }
            None => self.geometric_stiffness(ctx, u_e, committed),
        }
    }
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        match load {
            MemberLoad::SurfaceNodal { forces } => {
                return crate::loads::nodal(forces, self.n_nodes())
            }
            MemberLoad::SurfaceStrain { .. } => {
                let free = crate::loads::strain_of(std::slice::from_ref(load))?.unwrap_or_default();
                return self.free_strain_load(ctx, &free);
            }
            _ => {}
        }
        let plane = self.plane(ctx)?;
        let mut f = [0.0; 18];
        match *load {
            MemberLoad::Surface { force_per_area } => {
                finite(&force_per_area)?;
                for node in f.chunks_exact_mut(6) {
                    for (sum, p) in node.iter_mut().zip(force_per_area) {
                        *sum = p * plane.area / 3.0;
                    }
                }
            }
            MemberLoad::Pressure {
                level,
                at_level,
                gradient,
            } => {
                finite(&[level, at_level, gradient])?;
                let depths = std::array::from_fn(|i| level - ctx.coords[i][2]);
                for (h, area) in plane.below(depths) {
                    let p = at_level + gradient * matrices::dot(&h, &depths);
                    for (node, h) in f.chunks_exact_mut(6).zip(h) {
                        for (sum, z) in node.iter_mut().zip(plane.axes[2]) {
                            *sum += p * area * h * z;
                        }
                    }
                }
            }
            _ => return Err(unsupported_load()),
        }
        finite(&f)?;
        Ok(f.to_vec())
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        self.shell.recover(ctx, u_e, committed, loads, stations)
    }
}

impl SurfaceElement for Triangle {
    fn axes(&self, ctx: &ElementCtx<'_>) -> EResult<[[Real; 3]; 3]> {
        Ok(self.plane(ctx)?.axes)
    }
    fn recover_loaded_surface(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<SurfacePoint>> {
        match crate::loads::strain_of(loads)? {
            Some(free) => self.recover_with(ctx, u_e, &free),
            None => self.recover_surface(ctx, u_e),
        }
    }
    fn recover_surface(&self, ctx: &ElementCtx<'_>, u_e: &[Real]) -> EResult<Vec<SurfacePoint>> {
        size(u_e, 18)?;
        let plane = self.plane(ctx)?;
        let u = plane.local_vector(u_e);
        let strains = self.strains(&plane)?;
        let [a, b, c] = CORNERS;
        [CENTER, a, b, c]
            .into_iter()
            .map(|h| {
                let resultants = strains.resultants(h, &u);
                finite(&resultants)?;
                Ok(SurfacePoint {
                    natural: [h[1], h[2]],
                    resultants,
                })
            })
            .collect()
    }
}

/// The nodes that follow node or side `i`.
fn next(i: usize) -> [usize; 2] {
    [(i + 1) % 3, (i + 2) % 3]
}

/// Checks the nodes and gives them.
fn corners(ctx: &ElementCtx<'_>) -> EResult<[[Real; 3]; 3]> {
    let &[a, b, c] = ctx.coords else {
        return Err(invalid("Triangular shell: requires three nodes."));
    };
    if ctx.dim != engine_core::Dim::D3 {
        return Err(invalid("Triangular shell: requires D3 nodes."));
    }
    finite(&[a, b, c].concat())?;
    Ok([a, b, c])
}

fn no_area() -> EngineError {
    EngineError::new(
        "ENG-E-0005",
        "Triangular shell: the nodes enclose no area; two of them coincide or the three are \
         in a line.",
    )
}
