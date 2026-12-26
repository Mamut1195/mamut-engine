//! Elastic walls and slabs whose membrane forces act on the deformed shape.
//!
//! The membrane strain takes half the products of the gradients of the three displacements:
//! `εx + ½(u,x² + v,x² + w,x²)`, and so on. Internal force and tangent come from the energy of
//! that strain with the section of the shell, so each iteration has its own membrane forces and
//! both agree. It is P-Delta with moderate rotations, not large ones: curvatures, transverse
//! shear, loads, and axes stay those of the initial shape.
//!
//! For small displacements over a given membrane force it is the geometric stiffness of the
//! same shell. A wall that leans also gets shorter, as a second-order bar does.
//!
//! Derivation in `provenance/ENG-ELM-018.md`.
use crate::quad::{Point, PointSection, Quad};
use crate::section::Section;
use crate::{Shell, Slab};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad, SurfacePoint,
};
use engine_core::{ContractId, Dof, EResult, Real};
use engine_linalg::DMat;

/// A [`Slab`] in second order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SecondOrderSlab {
    slab: Slab,
}

struct Elastic<'a>(&'a Section);

impl PointSection for Elastic<'_> {
    fn state_len(&self) -> usize {
        0
    }
    fn respond(&self, strain: &[Real; 6], _: &[Real], _: &mut [Real]) -> EResult<Point> {
        let tangent = std::array::from_fn(|i| std::array::from_fn(|j| self.0.moduli[i][j]));
        let force = std::array::from_fn(|i| crate::matrices::dot(&tangent[i], strain));
        Ok(Point {
            force,
            tangent,
            steady: tangent,
        })
    }
}

fn quad<'a>(shell: &'a Shell, ctx: &ElementCtx<'_>) -> EResult<Quad<'a, Elastic<'a>>> {
    let section = &shell.section;
    let g = shell.geometry(ctx)?;
    Ok(Quad::new(g, Elastic(section), &section.moduli, true))
}

impl SecondOrderSlab {
    /// The same slab, with the work of its membrane forces on the slopes.
    pub fn new(slab: Slab) -> Self {
        Self { slab }
    }

    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]` where `SurfaceElement::recover_surface` gives them,
    /// for the accepted history.
    ///
    /// # Errors
    /// As `recover_surface`; ENG-E-0010 for a history of another element.
    pub fn recover_state(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Vec<SurfacePoint>> {
        match &self.slab {
            Slab::Quad(shell) => quad(shell, ctx)?.recover(u_e, committed),
            Slab::Triangle(triangle) => {
                crate::size(committed, 0)?;
                triangle.recover_second_order(ctx, u_e)
            }
        }
    }
}

impl Element for SecondOrderSlab {
    fn kind(&self) -> &'static str {
        self.slab.kind()
    }
    fn contract(&self) -> ContractId {
        self.slab.contract()
    }
    fn n_nodes(&self) -> usize {
        self.slab.n_nodes()
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        self.slab.dofs_per_node()
    }
    /// The amplitudes of the internal modes of the quadrilateral, from which the next step
    /// starts. The response does not depend on the path.
    fn state_len(&self) -> usize {
        match self.slab {
            Slab::Quad(_) => 4,
            Slab::Triangle(_) => 0,
        }
    }
    fn initial_state(&self) -> Vec<Real> {
        vec![0.0; self.state_len()]
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        match &self.slab {
            Slab::Quad(shell) => quad(shell, ctx)?.respond(u_e, committed),
            Slab::Triangle(triangle) => {
                crate::size(committed, 0)?;
                triangle.respond_second_order(ctx, u_e)
            }
        }
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        self.slab.mass(ctx, kind)
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        self.slab.self_weight(acceleration)
    }
    /// It is part of the tangent.
    fn geometric_stiffness(
        &self,
        _ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
    ) -> EResult<Option<DMat>> {
        Ok(None)
    }
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        self.slab.load_vector(ctx, load)
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        self.slab.recover(ctx, u_e, committed, loads, stations)
    }
}
