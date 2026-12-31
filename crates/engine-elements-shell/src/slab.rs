//! A wall or slab of three or four nodes behind one type.
use crate::section::{FreeStrain, Section};
use crate::{Shell, ShellElement, Triangle};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad, SurfaceElement,
    SurfacePoint,
};
use engine_core::{ContractId, Dof, EResult, Real};
use engine_linalg::DMat;

/// A [`Shell`] or a [`Triangle`], for meshes that mix them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slab {
    /// Four nodes.
    Quad(Shell),
    /// Three nodes.
    Triangle(Triangle),
}

impl Slab {
    /// The same element with another section.
    #[must_use]
    pub fn with_section(self, section: Section) -> Self {
        match self {
            Self::Quad(shell) => Self::Quad(shell.of(section)),
            Self::Triangle(triangle) => Self::Triangle(triangle.of(section)),
        }
    }

    fn shell(&self) -> &dyn ShellElement {
        match self {
            Self::Quad(shell) => shell,
            Self::Triangle(triangle) => triangle,
        }
    }
}

impl Element for Slab {
    fn kind(&self) -> &'static str {
        self.shell().kind()
    }
    fn contract(&self) -> ContractId {
        self.shell().contract()
    }
    fn n_nodes(&self) -> usize {
        self.shell().n_nodes()
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        self.shell().dofs_per_node()
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        self.shell().respond(ctx, u_e, committed)
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        self.shell().mass(ctx, kind)
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        self.shell().self_weight(acceleration)
    }
    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Option<DMat>> {
        self.shell().geometric_stiffness(ctx, u_e, committed)
    }
    fn loaded_geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Option<DMat>> {
        self.shell()
            .loaded_geometric_stiffness(ctx, u_e, committed, loads)
    }
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        self.shell().load_vector(ctx, load)
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        self.shell().recover(ctx, u_e, committed, loads, stations)
    }
}

impl SurfaceElement for Slab {
    fn axes(&self, ctx: &ElementCtx<'_>) -> EResult<[[Real; 3]; 3]> {
        self.shell().axes(ctx)
    }
    fn recover_surface(&self, ctx: &ElementCtx<'_>, u_e: &[Real]) -> EResult<Vec<SurfacePoint>> {
        self.shell().recover_surface(ctx, u_e)
    }
    fn recover_loaded_surface(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<SurfacePoint>> {
        self.shell().recover_loaded_surface(ctx, u_e, loads)
    }
}

impl ShellElement for Slab {
    fn section(&self) -> &Section {
        self.shell().section()
    }
    fn varying_load(
        &self,
        ctx: &ElementCtx<'_>,
        force_per_area: &[[Real; 3]],
    ) -> EResult<Vec<Real>> {
        self.shell().varying_load(ctx, force_per_area)
    }
    fn edge_load(
        &self,
        ctx: &ElementCtx<'_>,
        side: usize,
        force_per_length: [[Real; 3]; 2],
    ) -> EResult<Vec<Real>> {
        self.shell().edge_load(ctx, side, force_per_length)
    }
    fn free_strain_load(&self, ctx: &ElementCtx<'_>, free: &FreeStrain) -> EResult<Vec<Real>> {
        self.shell().free_strain_load(ctx, free)
    }
    fn recover_with(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
    ) -> EResult<Vec<SurfacePoint>> {
        self.shell().recover_with(ctx, u_e, free)
    }
    fn geometric_stiffness_with(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
    ) -> EResult<DMat> {
        self.shell().geometric_stiffness_with(ctx, u_e, free)
    }
}
