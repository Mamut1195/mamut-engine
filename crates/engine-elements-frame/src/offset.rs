//! Rigid arms between the nodes and the ends of a two-node frame member.
use crate::{finite, invalid, size, vector};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, GeometricOutput, HingeState, MassKind,
    MemberLoad, Moving, SectionReference, SectionState,
};
use engine_core::math;
use engine_core::{ContractId, Dof, EResult, Real};
use engine_linalg::DMat;

/// Member whose deformable part starts and ends away from its nodes.
///
/// Each arm is the global vector from the node to the end of the deformable part, in
/// meters. It moves as a rigid body with its node: u_end = u + θ×d. The kind, the
/// loads, the stations, and the end actions are those of the inner element, so they
/// refer to the deformable part; no load acts on the arms. Works for D2 and D3 frames.
/// Derivation in provenance/ENG-ELM-007.md.
pub struct RigidOffsets {
    inner: Box<dyn Element>,
    arms: [[Real; 3]; 2],
}

impl RigidOffsets {
    /// ENG-E-0010 unless the element has two nodes with all the DOFs of its dimension;
    /// ENG-E-0008 for nonfinite arms.
    pub fn new(inner: Box<dyn Element>, arms: [[Real; 3]; 2]) -> EResult<Self> {
        for arm in &arms {
            vector(arm, 3, "Rigid arm (m)")?;
        }
        match (inner.n_nodes(), inner.dofs_per_node().len()) {
            (2, 3) if arms[0][2] != 0.0 || arms[1][2] != 0.0 => {
                Err(invalid("Rigid arm: D2 requires Z=0."))
            }
            (2, 3 | 6) => Ok(Self { inner, arms }),
            _ => Err(invalid("Rigid arms require a two-node frame.")),
        }
    }

    fn ends(&self, ctx: &ElementCtx<'_>) -> EResult<Vec<[Real; 3]>> {
        if ctx.coords.len() != 2 {
            return Err(invalid("Rigid arms require two coordinates."));
        }
        let mut ends = ctx.coords.to_vec();
        for (end, arm) in ends.iter_mut().zip(self.arms) {
            for (x, d) in end.iter_mut().zip(arm) {
                *x = finite(*x + d, "End of the rigid arm (m)")?;
            }
        }
        Ok(ends)
    }

    /// `[row, column, coefficient]` of u_end = u + θ×d, besides the identity.
    fn couplings(&self) -> Vec<(usize, usize, Real)> {
        let n = self.inner.dofs_per_node().len();
        let mut out = Vec::new();
        for (start, [x, y, z]) in [0, n].into_iter().zip(self.arms) {
            let local: &[(usize, usize, Real)] = if n == 3 {
                &[(0, 2, -y), (1, 2, x)]
            } else {
                &[
                    (0, 4, z),
                    (0, 5, -y),
                    (1, 5, x),
                    (1, 3, -z),
                    (2, 3, y),
                    (2, 4, -x),
                ]
            };
            out.extend(local.iter().map(|&(r, c, v)| (start + r, start + c, v)));
        }
        out
    }

    fn at_ends(&self, u: &[Real]) -> EResult<Vec<Real>> {
        vector(u, size(self.inner.as_ref()), "u_e (m/rad)")?;
        let mut out = u.to_vec();
        for (r, c, v) in self.couplings() {
            out[r] = finite(out[r] + v * u[c], "End displacement")?;
        }
        Ok(out)
    }

    fn at_nodes(&self, f: &[Real]) -> EResult<Vec<Real>> {
        let mut out = f.to_vec();
        for (r, c, v) in self.couplings() {
            out[c] = finite(out[c] + v * f[r], "Nodal moment")?;
        }
        Ok(out)
    }

    /// Tᵀ M T, mirrored so that rounding keeps it exactly symmetric.
    fn project(&self, m: &DMat) -> EResult<Vec<Real>> {
        let n = m.rows();
        let mut out = m.values().to_vec();
        for (r, c, v) in self.couplings() {
            for i in 0..n {
                out[n * i + c] += v * m.values()[n * i + r];
            }
        }
        let half = out.clone();
        for (r, c, v) in self.couplings() {
            for j in 0..n {
                out[n * c + j] += v * half[n * r + j];
            }
        }
        for i in 0..n {
            for j in 0..i {
                out[n * i + j] = out[n * j + i];
            }
        }
        Ok(out)
    }

    /// K u − f of the inner element, in its own context.
    fn forces(
        &self,
        ctx: &ElementCtx<'_>,
        (u, committed): (&[Real], &[Real]),
        loads: &[&[MemberLoad]],
    ) -> EResult<Vec<Real>> {
        let mut forces = self.inner.respond(ctx, u, committed)?.internal_force;
        for load in loads.iter().copied().flatten() {
            let equivalent = self.inner.load_vector(ctx, load)?;
            for (force, value) in forces.iter_mut().zip(equivalent) {
                *force = finite(*force - value, "End force")?;
            }
        }
        Ok(forces)
    }

    fn matrix(m: &DMat, values: Vec<Real>) -> EResult<DMat> {
        DMat::new(m.rows(), m.rows(), values)
    }
}

impl Element for RigidOffsets {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn contract(&self) -> ContractId {
        self.inner.contract()
    }
    fn n_nodes(&self) -> usize {
        self.inner.n_nodes()
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        self.inner.dofs_per_node()
    }
    fn state_len(&self) -> usize {
        self.inner.state_len()
    }
    fn initial_state(&self) -> Vec<Real> {
        self.inner.initial_state()
    }
    fn shared_unknowns(&self) -> usize {
        self.inner.shared_unknowns()
    }
    fn span(&self, ctx: &ElementCtx<'_>) -> EResult<Vec<[Real; 3]>> {
        self.ends(ctx)
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        let coords = self.ends(ctx)?;
        let mut response = self.inner.respond(
            &ElementCtx {
                coords: &coords,
                ..*ctx
            },
            &self.at_ends(u_e)?,
            committed,
        )?;
        response.internal_force = self.at_nodes(&response.internal_force)?;
        let values = self.project(&response.tangent)?;
        response.tangent = Self::matrix(&response.tangent, values)?;
        Ok(response)
    }
    fn respond_loaded(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        rate: &[MemberLoad],
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        let u = self.at_ends(u_e)?;
        let (mut response, rate) = self
            .inner
            .respond_loaded(&ctx, &u, committed, loads, rate)?;
        response.internal_force = self.at_nodes(&response.internal_force)?;
        let values = self.project(&response.tangent)?;
        response.tangent = Self::matrix(&response.tangent, values)?;
        Ok((response, self.at_nodes(&rate)?))
    }
    fn respond_moving(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        moving: &Moving<'_>,
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        let moving = Moving {
            velocity: &self.at_ends(moving.velocity)?,
            ..*moving
        };
        let u = self.at_ends(u_e)?;
        let (mut response, less) = self
            .inner
            .respond_moving(&ctx, &u, committed, loads, &moving)?;
        response.internal_force = self.at_nodes(&response.internal_force)?;
        let values = self.project(&response.tangent)?;
        response.tangent = Self::matrix(&response.tangent, values)?;
        let less = if less.is_empty() {
            less
        } else {
            self.at_nodes(&less)?
        };
        Ok((response, less))
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        self.inner
            .mass(&ctx, kind)?
            .map(|m| Self::matrix(&m, self.project(&m)?))
            .transpose()
    }
    /// Only the deformable part weighs: the arms are inside the joint.
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        self.inner.self_weight(acceleration)
    }
    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Option<DMat>> {
        self.loaded_geometric_stiffness(ctx, u_e, committed, &[])
    }
    fn loaded_geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Option<DMat>> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        let u = self.at_ends(u_e)?;
        let Some(m) = self
            .inner
            .loaded_geometric_stiffness(&ctx, &u, committed, loads)?
        else {
            return Ok(None);
        };
        let mut values = self.project(&m)?;
        // Global forces on both ends of the deformable part, K u − f.
        let forces = self.forces(&ctx, (&u, committed), &[loads])?;
        let n = self.inner.dofs_per_node().len();
        let axes = if n == 3 { 2 } else { 3 };
        // The arm is the limit of a stiff bar: its own axial force is the part of the end
        // force along it, which includes shear of the member if they are not aligned.
        for (end, d) in self.arms.into_iter().enumerate() {
            let length = d.iter().fold(0.0_f64, |sum, d| math::hypot(sum, *d));
            if length == 0.0 {
                continue;
            }
            let axis = d.map(|d| d / length);
            let along: Real = (0..axes).map(|a| forces[end * n + a] * d[a]).sum();
            let start = end * n + axes;
            for i in 0..n - axes {
                for j in 0..n - axes {
                    let mut value = if i == j { -along } else { 0.0 };
                    if n == 6 {
                        value += along * (axis[i] * axis[j]);
                    }
                    let cell = &mut values[m.cols() * (start + i) + start + j];
                    *cell = finite(*cell + value, "Kg of the rigid arm")?;
                }
            }
        }
        Ok(Some(Self::matrix(&m, values)?))
    }
    fn geometric_recover(
        &self,
        ctx: &ElementCtx<'_>,
        (reference, loads): (&[Real], &[MemberLoad]),
        u_e: &[Real],
        committed: &[Real],
        stations: &[Real],
    ) -> EResult<Option<GeometricOutput>> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        // Actions on the ends of the deformable part, like `recover`: without the arms.
        self.inner.geometric_recover(
            &ctx,
            (&self.at_ends(reference)?, loads),
            &self.at_ends(u_e)?,
            committed,
            stations,
        )
    }
    fn lateral_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        reference: &SectionReference<'_>,
    ) -> EResult<Option<DMat>> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        let own = SectionReference {
            displacements: &self.at_ends(reference.displacements)?,
            ..*reference
        };
        let Some(m) = self.inner.lateral_stiffness(&ctx, &own)? else {
            return Ok(None);
        };
        let mut values = self.project(&m)?;
        // The part of the end force across the arm, whose shear and bending turn with it; the
        // part along it is in the axial Kg.
        let forces = self.forces(&ctx, (own.displacements, &[]), &[own.loads, own.inside])?;
        let n = self.inner.dofs_per_node().len();
        for (end, d) in self.arms.into_iter().enumerate() {
            let square: Real = d.iter().map(|d| d * d).sum();
            if square == 0.0 {
                continue;
            }
            let along: Real = (0..3).map(|a| forces[end * n + a] * d[a]).sum();
            let across: [Real; 3] =
                std::array::from_fn(|a| forces[end * n + a] - along / square * d[a]);
            let start = end * n + 3;
            for i in 0..3 {
                for j in 0..3 {
                    let cell = &mut values[m.cols() * (start + i) + start + j];
                    let value = (across[i] * d[j] + d[i] * across[j]) / 2.0;
                    *cell = finite(*cell + value, "Kg of the rigid arm")?;
                }
            }
        }
        Ok(Some(Self::matrix(&m, values)?))
    }
    fn lateral_recover(
        &self,
        ctx: &ElementCtx<'_>,
        reference: &SectionReference<'_>,
        u_e: &[Real],
        stations: &[Real],
    ) -> EResult<Option<ElementOutput>> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        let own = SectionReference {
            displacements: &self.at_ends(reference.displacements)?,
            ..*reference
        };
        // Actions on the ends of the deformable part, like `recover`.
        self.inner
            .lateral_recover(&ctx, &own, &self.at_ends(u_e)?, stations)
    }
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        self.at_nodes(&self.inner.load_vector(&ctx, load)?)
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        self.inner
            .recover(&ctx, &self.at_ends(u_e)?, committed, loads, stations)
    }
    fn symmetrized(&self) -> bool {
        self.inner.symmetrized()
    }

    fn hinge_work(&self, from: &[Real], to: &[Real]) -> EResult<[Real; 2]> {
        self.inner.hinge_work(from, to)
    }
    fn hinge_states(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<HingeState>> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        self.inner
            .hinge_states(&ctx, &self.at_ends(u_e)?, committed, loads)
    }
    fn section_states(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<SectionState>> {
        let coords = self.ends(ctx)?;
        let ctx = ElementCtx {
            coords: &coords,
            ..*ctx
        };
        self.inner
            .section_states(&ctx, &self.at_ends(u_e)?, committed, loads)
    }
}
