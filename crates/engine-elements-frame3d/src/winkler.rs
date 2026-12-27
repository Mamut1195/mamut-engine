//! Euler–Bernoulli + consistent Hermite subgrade composition.
use crate::{finite, geometry, invalid, lateral, lateral::Plain, EulerFrame3D, Matrix};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, GeometricOutput, MassKind, MemberLoad,
    SectionReference,
};
use engine_core::{ContractId, Dof, EResult, Real};
use engine_geo::winkler;
use engine_linalg::DMat;

/// `frame3d.winkler` beam, bilateral linear foundation attached to ground, with no mass of its own,
/// unless [`Self::only_pushing`].
/// k in N/m² per beam length: local reaction −k·displacement (N/m).
/// ky acts along local y and kz along local z; w′=−ry.
/// Does not support end releases. Retains frame mass, loads, and Kg.
/// The foundation removes transverse rigid modes; K of the complete foundation
/// is semidefinite due to its axial and torsional zeros.
/// Original derivation: provenance/ENG-GEO-002.md (Winkler 1867; Hetényi 1946).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WinklerFrame3D {
    beam: EulerFrame3D,
    ky: Real,
    kz: Real,
    /// Local axis, y or z, whose ground only pushes, and 1 or −1 as the ground is along it or
    /// against it.
    loose: Option<(usize, Real)>,
}
impl WinklerFrame3D {
    /// Adds a foundation to the frame without releases; ENG-E-0010 for releases or k<0,
    /// ENG-E-0008 for nonfinite k. Frame properties are already validated.
    pub fn new(beam: EulerFrame3D, ky: Real, kz: Real) -> EResult<Self> {
        winkler::validate(ky)?;
        winkler::validate(kz)?;
        if beam.releases != crate::MomentReleases::default() {
            return Err(invalid("Winkler: end releases are not allowed."));
        }
        if beam.shear != [None; 2] {
            return Err(invalid("Winkler: shear areas are not supported."));
        }
        Ok(Self {
            beam,
            ky,
            kz,
            loose: None,
        })
    }
    /// The ground of a local axis, 1 for y and 2 for z, does not pull: the beam comes off it where
    /// it moves away. `toward` is 1 if the ground is on the positive side of that axis and −1 if
    /// not. The response is then nonlinear, and its matrix is that of the parts in contact.
    /// ENG-E-0010 for another axis or side.
    pub fn only_pushing(mut self, axis: usize, toward: Real) -> EResult<Self> {
        if !matches!(axis, 1 | 2) || toward.abs() != 1.0 {
            return Err(invalid(
                "Winkler: ground that only pushes needs local y or z, and a side.",
            ));
        }
        self.loose = Some((axis, toward));
        Ok(self)
    }
    /// Parts of the length with ground in one direction, for the displacements of its cubic.
    fn parts(&self, axis: usize, l: Real, d: [Real; 4]) -> EResult<Vec<[Real; 2]>> {
        match self.loose {
            Some((loose, toward)) if loose == axis => winkler::pressed(l, d.map(|v| toward * v)),
            _ => Ok(vec![[0.0, 1.0]]),
        }
    }
    /// Foundation matrix in local axes and frame nodal order, without EI, at rest: with the whole
    /// beam on the ground.
    pub fn foundation_matrix(&self, ctx: &ElementCtx<'_>) -> EResult<DMat> {
        let g = geometry::Geometry::new(ctx, self.beam.orientation)?;
        DMat::new(
            12,
            12,
            self.local_matrix(g.length, &[0.0; 12])?
                .into_iter()
                .flatten()
                .collect(),
        )
    }
    fn local_matrix(&self, l: Real, u: &[Real; 12]) -> EResult<Matrix> {
        let mut out = [[0.0; 12]; 12];
        for (ids, sign, k) in [
            (crate::PLANES[0].0, 1.0, self.ky),
            (crate::PLANES[1].0, -1.0, self.kz),
        ] {
            let d = [u[ids[0]], sign * u[ids[1]], u[ids[2]], sign * u[ids[3]]];
            let block = winkler::partial_matrix(k, l, &self.parts(ids[0], l, d)?)?;
            let signs = [1.0, sign, 1.0, sign];
            for (i, &r) in ids.iter().enumerate() {
                for (j, &s) in ids.iter().enumerate() {
                    out[r][s] = signs[i] * signs[j] * block[i][j];
                }
            }
        }
        Ok(out)
    }
}
impl Element for WinklerFrame3D {
    fn kind(&self) -> &'static str {
        "frame3d.winkler"
    }
    fn contract(&self) -> ContractId {
        self.beam.contract()
    }
    fn n_nodes(&self) -> usize {
        self.beam.n_nodes()
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        self.beam.dofs_per_node()
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        // History, geometry, and vector validation identical to the base frame.
        let mut response = self.beam.respond(ctx, u_e, committed)?;
        let g = geometry::Geometry::new(ctx, self.beam.orientation)?;
        let u: [Real; 12] = g.local_vector(u_e)?;
        let bed = self.local_matrix(g.length, &u)?;
        let force = g.global_vector(&geometry::multiply(&bed, &u)?)?;
        let global = g.global_matrix(&bed)?;
        let values = response
            .tangent
            .values()
            .iter()
            .zip(global.values())
            .map(|(a, b)| finite(a + b, "K Euler + Winkler"))
            .collect::<EResult<Vec<_>>>()?;
        response.tangent = DMat::new(12, 12, values)?;
        for (f, b) in response.internal_force.iter_mut().zip(force) {
            *f = finite(*f + b, "F Euler + Winkler")?;
        }
        Ok(response)
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        self.beam.mass(ctx, kind)
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        self.beam.self_weight(acceleration)
    }
    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u: &[Real],
        committed: &[Real],
    ) -> EResult<Option<DMat>> {
        self.beam.geometric_stiffness(ctx, u, committed)
    }
    fn loaded_geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Option<DMat>> {
        self.beam
            .loaded_geometric_stiffness(ctx, u, committed, loads)
    }
    fn geometric_recover(
        &self,
        ctx: &ElementCtx<'_>,
        reference: (&[Real], &[MemberLoad]),
        u: &[Real],
        committed: &[Real],
        stations: &[Real],
    ) -> EResult<Option<GeometricOutput>> {
        // The bed has no geometric stiffness; its reaction is already in `recover`.
        self.beam
            .geometric_recover(ctx, reference, u, committed, stations)
    }
    fn lateral_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        reference: &SectionReference<'_>,
    ) -> EResult<Option<DMat>> {
        let g = geometry::Geometry::new(ctx, self.beam.orientation)?;
        lateral::of(
            &Plain::new(&self.beam, g.length)?,
            self,
            ctx,
            &g,
            reference,
            |l| g.global_matrix(&l.stiffness()?).map(Some),
        )
    }
    fn lateral_recover(
        &self,
        ctx: &ElementCtx<'_>,
        reference: &SectionReference<'_>,
        u_e: &[Real],
        stations: &[Real],
    ) -> EResult<Option<ElementOutput>> {
        let g = geometry::Geometry::new(ctx, self.beam.orientation)?;
        lateral::of(
            &Plain::new(&self.beam, g.length)?,
            self,
            ctx,
            &g,
            reference,
            |l| l.output(&g.local_vector(u_e)?, stations).map(Some),
        )
    }
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        self.beam.load_vector(ctx, load)
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        let mut out = self.beam.recover(ctx, u, committed, loads, stations)?;
        let g = geometry::Geometry::new(ctx, self.beam.orientation)?;
        let u: [Real; 12] = g.local_vector(u)?;
        let bed = geometry::multiply(&self.local_matrix(g.length, &u)?, &u)?;
        for (f, b) in out.end_forces_local.iter_mut().zip(bed) {
            *f = finite(*f + b, "Winkler end")?;
        }
        for (ids, sign, k) in [
            (crate::PLANES[0].0, 1.0, self.ky),
            (crate::PLANES[1].0, -1.0, self.kz),
        ] {
            let d = [u[ids[0]], sign * u[ids[1]], u[ids[2]], sign * u[ids[3]]];
            let parts = self.parts(ids[0], g.length, d)?;
            let shear = if ids[0] == 1 { 1 } else { 2 };
            let moment = if ids[0] == 1 { 5 } else { 4 };
            for station in &mut out.stations {
                let x = station.position * g.length;
                let [force, torque] =
                    winkler::partial_integrals(k, g.length, d, &parts, station.position)?;
                station.forces_local[shear] = finite(
                    station.forces_local[shear] - bed[ids[0]] + force,
                    "Winkler shear",
                )?;
                station.forces_local[moment] = finite(
                    station.forces_local[moment] - bed[ids[1]] + sign * (bed[ids[0]] * x - torque),
                    "Winkler moment",
                )?;
            }
        }
        Ok(out)
    }
}
