//! A slab with the ground that holds it, as one element.
use crate::section::{FreeStrain, Section};
use crate::{ShellElement, Slab};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad, SurfaceElement,
    SurfacePoint,
};
use engine_core::{ContractId, Dof, EResult, Real};
use engine_linalg::DMat;
use std::sync::Arc;

/// A [`Slab`] and the ground on some of its nodes: a [`SoilBed`](super::SoilBed) under it, and
/// the [`SoilEdge`](super::SoilEdge) and [`SoilCorner`](super::SoilCorner) beyond its border.
///
/// The end forces of the element have the push of the ground, as if it were a load, so whoever
/// adds them finds equilibrium. Resultants, mass, loads, and geometric stiffness are those of
/// the slab. Without ground it is the slab itself.
#[derive(Clone)]
pub struct Founded {
    slab: Slab,
    ground: Vec<(Vec<usize>, Arc<dyn Element>)>,
}

impl Founded {
    /// A slab without ground yet.
    pub fn new(slab: Slab) -> Self {
        Self {
            slab,
            ground: vec![],
        }
    }

    /// Adds ground that acts on some nodes of the slab, given by their place in it, in the
    /// order that the ground takes them. Only ground that pushes and pulls: its stiffness is
    /// the one without displacements.
    #[must_use]
    pub fn on(mut self, nodes: Vec<usize>, ground: impl Element + 'static) -> Self {
        self.ground.push((nodes, Arc::new(ground)));
        self
    }

    /// The same ground under a slab with another section.
    #[must_use]
    pub fn with_section(mut self, section: Section) -> Self {
        self.slab = self.slab.with_section(section);
        self
    }

    /// The slab alone.
    pub fn slab(&self) -> &Slab {
        &self.slab
    }

    /// Stiffness of all its ground over the displacements of the slab.
    ///
    /// # Errors
    /// `ENG-E-0010` for nodes that the slab does not have; otherwise those of the ground.
    pub fn ground_stiffness(&self, ctx: &ElementCtx<'_>) -> EResult<DMat> {
        let size = 6 * self.slab.n_nodes();
        let mut sum = vec![0.0; size * size];
        for (nodes, ground) in &self.ground {
            if nodes.iter().any(|n| *n >= ctx.coords.len()) {
                return Err(crate::invalid("Soil: the slab does not have that node."));
            }
            let coords: Vec<_> = nodes.iter().map(|n| ctx.coords[*n]).collect();
            let own = ElementCtx {
                dim: ctx.dim,
                coords: &coords,
                params: ctx.params,
            };
            let places: Vec<_> = nodes
                .iter()
                .flat_map(|n| (0..6).map(move |k| 6 * n + k))
                .collect();
            let still = vec![0.0; places.len()];
            let k = ground.respond(&own, &still, &[])?.tangent;
            for (i, row) in places.iter().zip(k.values().chunks_exact(places.len())) {
                for (j, value) in places.iter().zip(row) {
                    sum[size * i + j] += value;
                }
            }
        }
        DMat::new(size, size, sum)
    }
}

impl Element for Founded {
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
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        let mut response = self.slab.respond(ctx, u_e, committed)?;
        if self.ground.is_empty() {
            return Ok(response);
        }
        let ground = self.ground_stiffness(ctx)?;
        let rows = ground.values().chunks_exact(u_e.len());
        for (force, row) in response.internal_force.iter_mut().zip(rows) {
            *force += crate::matrices::dot(row, u_e);
        }
        let sum = response.tangent.values().iter().zip(ground.values());
        let sum = sum.map(|(a, b)| a + b).collect();
        response.tangent = DMat::new(u_e.len(), u_e.len(), sum)?;
        crate::finite(&response.internal_force)?;
        Ok(response)
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        self.slab.mass(ctx, kind)
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        self.slab.self_weight(acceleration)
    }
    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Option<DMat>> {
        self.slab.geometric_stiffness(ctx, u_e, committed)
    }
    fn loaded_geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Option<DMat>> {
        self.slab
            .loaded_geometric_stiffness(ctx, u_e, committed, loads)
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

impl SurfaceElement for Founded {
    fn axes(&self, ctx: &ElementCtx<'_>) -> EResult<[[Real; 3]; 3]> {
        self.slab.axes(ctx)
    }
    fn recover_surface(&self, ctx: &ElementCtx<'_>, u_e: &[Real]) -> EResult<Vec<SurfacePoint>> {
        self.slab.recover_surface(ctx, u_e)
    }
    fn recover_loaded_surface(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<SurfacePoint>> {
        self.slab.recover_loaded_surface(ctx, u_e, loads)
    }
}

impl ShellElement for Founded {
    fn section(&self) -> &Section {
        self.slab.section()
    }
    fn varying_load(
        &self,
        ctx: &ElementCtx<'_>,
        force_per_area: &[[Real; 3]],
    ) -> EResult<Vec<Real>> {
        self.slab.varying_load(ctx, force_per_area)
    }
    fn edge_load(
        &self,
        ctx: &ElementCtx<'_>,
        side: usize,
        force_per_length: [[Real; 3]; 2],
    ) -> EResult<Vec<Real>> {
        self.slab.edge_load(ctx, side, force_per_length)
    }
    fn free_strain_load(&self, ctx: &ElementCtx<'_>, free: &FreeStrain) -> EResult<Vec<Real>> {
        self.slab.free_strain_load(ctx, free)
    }
    fn recover_with(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
    ) -> EResult<Vec<SurfacePoint>> {
        self.slab.recover_with(ctx, u_e, free)
    }
    fn geometric_stiffness_with(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        free: &FreeStrain,
    ) -> EResult<DMat> {
        self.slab.geometric_stiffness_with(ctx, u_e, free)
    }
}
