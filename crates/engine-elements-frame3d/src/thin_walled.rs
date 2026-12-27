//! Spatial beam whose section warps, or whose shear center is not its centroid.
//!
//! The nodes stay on the line of the centroids, where the axial force acts. With the shear
//! center at (ys, zs) from it, v_s = v − zs θ and w_s = w + ys θ bend, and the elastic energy is
//! ½∫ EA u′² + EIz v_s″² + EIy w_s″² + GJ θ′² + E Iw θ″² dx. The twist is a cubic between the
//! ends, whose rate θ′ is one more unknown there: condensed in a whole member, which then warps
//! freely at both ends, and shared with the neighbors in a part of a divided one. The axial
//! force adds ½∫ N(v′² + w′² + (Iy+Iz)/A θ′²) dx to Kg, with the v and w of the centroids, and
//! the moments add what [`crate::lateral`] says. Derived in provenance/ENG-ANL-019.md.
use crate::{
    finite, geometric,
    geometry::{multiply, Geometry},
    invalid,
    lateral::{self, along, bending, Fields, Motions},
    loads::Loads,
    mass, recover, release, stiffness, EulerFrame3D, MomentReleases, PLANES,
};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, GeometricOutput, MassKind, MemberLoad,
    SectionReference, StationResult,
};
use engine_core::{ContractId, Dof, EResult, Real};
use engine_elements_frame::condensed::Condensed;
use engine_elements_frame::span::{deflection, gauss4, slope, LocalLoad};
use engine_linalg::DMat;

/// Displacements of both ends, and the rate of twist at each one.
const SIZE: usize = 14;
type Row = [Real; SIZE];
type Matrix = [[Real; SIZE]; SIZE];
/// Twist and its rate at i, and at j.
const TWIST: [usize; 4] = [3, 12, 9, 13];

/// What the section of an open or asymmetric profile has besides its area and inertias, from
/// the centroid and in local axes, which are the principal ones. All zero is a section that
/// neither warps nor joins its bending to its torsion.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ThinWalls {
    /// Vlasov warping constant Iw about the shear center, m⁶.
    pub warping: Real,
    /// Shear center `[ys, zs]`, m.
    pub shear_center: [Real; 2],
    /// `[∫y(y²+z²)dA/Iz − 2ys, ∫z(y²+z²)dA/Iy − 2zs]`, m.
    pub monosymmetry: [Real; 2],
}

/// [`EulerFrame3D`] with [`ThinWalls`]. The kind, the displacements, the end actions, and the
/// stations are the same: its torsion is the moment about the line of the centroids.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThinWalledFrame3D {
    beam: EulerFrame3D,
    walls: ThinWalls,
    part: bool,
}

impl ThinWalledFrame3D {
    /// ENG-E-0010 for a negative warping constant; ENG-E-0008 for nonfinite values.
    pub fn new(beam: EulerFrame3D, walls: ThinWalls) -> EResult<Self> {
        if finite(walls.warping, "Iw (m⁶)")? < 0.0 {
            return Err(invalid("Iw (m⁶): must be nonnegative."));
        }
        for v in walls.shear_center.into_iter().chain(walls.monosymmetry) {
            finite(v, "Shear center or monosymmetry (m)")?;
        }
        Ok(Self {
            beam,
            walls,
            part: false,
        })
    }

    /// The same as a part of a divided member, which shares its rates of twist with the
    /// neighbors: see [`Element::shared_unknowns`].
    pub fn part(self) -> Self {
        Self { part: true, ..self }
    }

    fn bar(&self, ctx: &ElementCtx<'_>) -> EResult<Bar> {
        Bar::new(self, Geometry::new(ctx, self.beam.orientation)?)
    }

    /// Entries of the vectors of this element.
    fn size(&self) -> usize {
        12 + 2 * self.shared_unknowns()
    }

    fn global_matrix(&self, g: &Geometry, m: &Matrix) -> EResult<DMat> {
        let (all, n) = (g.global_matrix(m)?, self.size());
        let rows = all.values().chunks_exact(SIZE).take(n);
        DMat::new(n, n, rows.flat_map(|row| &row[..n]).copied().collect())
    }

    fn global_vector(&self, g: &Geometry, f: &Row) -> EResult<Vec<Real>> {
        Ok(g.global_vector(f)?[..self.size()].to_vec())
    }

    fn local_vector(&self, g: &Geometry, u: &[Real]) -> EResult<Row> {
        crate::vector(u, self.size(), "u_e (m/rad)")?;
        let mut all = [0.0; SIZE];
        all[..u.len()].copy_from_slice(u);
        g.local_vector(&all)
    }
}

/// The element between its ends.
struct Bar {
    beam: EulerFrame3D,
    walls: ThinWalls,
    g: Geometry,
    phi: [Real; 2],
    /// Elastic stiffness before condensing.
    elastic: Matrix,
    /// All the displacements from those left after condensing.
    condensation: Matrix,
}

impl Bar {
    fn new(element: &ThinWalledFrame3D, g: Geometry) -> EResult<Self> {
        let mut bar = Self {
            phi: element.beam.shear_ratios(g.length)?,
            beam: element.beam,
            walls: element.walls,
            g,
            elastic: [[0.0; SIZE]; SIZE],
            condensation: [[0.0; SIZE]; SIZE],
        };
        bar.elastic = bar.stiffness()?;
        bar.condensation = bar.condense(element.part)?;
        Ok(bar)
    }

    /// Row on the displacements of the centroids from the same row on those of the shear center.
    fn centered(&self, mut row: Row) -> Row {
        let [ys, zs] = self.walls.shear_center;
        for first in [0, 6] {
            row[first + 3] += ys * row[first + 2] - zs * row[first + 1];
        }
        row
    }

    fn stiffness(&self) -> EResult<Matrix> {
        let (l, beam) = (self.g.length, &self.beam);
        let whole = EulerFrame3D {
            releases: MomentReleases::default(),
            ..*beam
        };
        let mut k = [[0.0; SIZE]; SIZE];
        for (row, bent) in k.iter_mut().zip(stiffness::condensed(&whole, &self.g)?) {
            row[..12].copy_from_slice(&bent);
        }
        // ∫ GJ θ′² + E Iw θ″² of a cubic.
        let a = beam.gj / l / 30.0;
        let b = beam.material.young_modulus() * self.walls.warping / l;
        let near = 36.0 * a + 12.0 * b / l / l;
        let side = 3.0 * a * l + 6.0 * b / l;
        let [own, other] = [4.0 * a * l * l + 4.0 * b, 2.0 * b - a * l * l];
        let twist = [
            [near, side, -near, side],
            [side, own, -side, other],
            [-near, -side, near, -side],
            [side, other, -side, own],
        ];
        for (row, r) in twist.into_iter().zip(TWIST) {
            for (value, c) in row.into_iter().zip(TWIST) {
                k[r][c] = finite(value, "Torsional stiffness")?;
            }
        }
        let mut center = [[0.0; SIZE]; SIZE];
        for (i, row) in center.iter_mut().enumerate() {
            row[i] = 1.0;
            *row = self.centered(*row);
        }
        release::project(&k, &center)
    }

    /// Condenses the released rotations, and the rates of twist unless the neighbors share them.
    fn condense(&self, part: bool) -> EResult<Matrix> {
        let MomentReleases { i, j } = self.beam.releases;
        let released = |at: usize| match at {
            3..=5 => i[at - 3],
            9..=11 => j[at - 9],
            12.. => !part,
            _ => false,
        };
        let (inner, left): (Vec<_>, Vec<_>) = (0..SIZE).partition(|&at| released(at));
        let mut out = [[0.0; SIZE]; SIZE];
        for &at in &left {
            out[at][at] = 1.0;
        }
        let coupling = inner.iter().map(|&r| self.elastic[r].to_vec()).collect();
        // Released at both ends, it can spin: its mean twist is zero, as in `MomentReleases`.
        let spins = i[0] && j[0];
        let own = |_: &[Vec<Real>], a: usize, b: usize| {
            let (r, c) = (inner[a], inner[b]);
            let mut value = self.elastic[r][c];
            if spins && matches!((r, c), (3 | 9, 3 | 9)) {
                value += self.beam.gj / self.g.length;
            }
            value
        };
        let loose = "The releases leave this member without stiffness.";
        let condensed = Condensed::new(coupling, own, loose)?;
        for &at in &left {
            for (&r, slip) in inner.iter().zip(condensed.slips(&condensed.column(at))) {
                out[r][at] = finite(-slip, "Released rotation")?;
            }
        }
        Ok(out)
    }

    fn condensed_stiffness(&self) -> EResult<Matrix> {
        let mut k = release::project(&self.elastic, &self.condensation)?;
        // Released at both ends, it does not bend in that plane: what the terms leave when they
        // cancel is rounding, of any sign.
        let MomentReleases { i, j } = self.beam.releases;
        for (ids, _) in PLANES {
            let axis = ids[1] - 3;
            if i[axis] && j[axis] {
                for at in [ids[0], ids[2]] {
                    k[at] = [0.0; SIZE];
                    k.iter_mut().for_each(|row| row[at] = 0.0);
                }
            }
        }
        Ok(k)
    }

    /// Equivalent loads, condensed.
    fn load(&self, loads: &Loads) -> EResult<Row> {
        let l = self.g.length;
        let bent = loads.vector(l, self.beam.rigidity(), self.phi)?;
        release::torsion_equilibrium(&self.beam, l, &bent)?;
        let mut f = [0.0; SIZE];
        f[..12].copy_from_slice(&bent);
        let [ys, zs] = self.walls.shear_center;
        let [qx, qy, qz, mx, my, mz] = loads.uniform;
        let uniform = LocalLoad::Linear {
            range: [0.0, 1.0],
            q: [[qx, qy, qz]; 2],
            m: [[mx, my, mz]; 2],
        };
        let mut twist = [0.0; 4];
        for load in loads.others.iter().chain([&uniform]) {
            for (r, force, moment) in load.shares(l, 1.0) {
                // The torque of the same load about the shear center.
                let torque = moment[0] - ys * force[2] + zs * force[1];
                for (sum, shape) in twist.iter_mut().zip(deflection(l, r, 0.0)) {
                    *sum += shape * torque;
                }
            }
        }
        for (at, value) in TWIST.into_iter().zip(twist) {
            f[at] = finite(value, "Torque of the loads")?;
        }
        release::force(&self.centered(f), &self.condensation)
    }

    /// `[v, w, θ]` of the centroid at x/L.
    fn place(&self, r: Real) -> [Row; 3] {
        let l = self.g.length;
        let [mut v, mut w, mut twist] = [[0.0; SIZE]; 3];
        for (row, ((ids, sign), phi)) in [&mut v, &mut w]
            .into_iter()
            .zip(PLANES.iter().zip(self.phi))
        {
            let shapes = deflection(l, r, phi)
                .into_iter()
                .zip([1.0, *sign, 1.0, *sign]);
            for (id, (shape, own)) in ids.iter().zip(shapes) {
                row[*id] = own * shape;
            }
        }
        let [mut v, mut w] = [self.centered(v), self.centered(w)];
        let [ys, zs] = self.walls.shear_center;
        for (at, shape) in TWIST.into_iter().zip(deflection(l, r, 0.0)) {
            twist[at] = shape;
            v[at] += zs * shape;
            w[at] -= ys * shape;
        }
        [v, w, twist]
    }

    fn mass(&self, kind: MassKind) -> EResult<Option<Matrix>> {
        let beam = &self.beam;
        let Some(plain) = mass::local(beam, &self.g, kind)? else {
            return Ok(None);
        };
        let mut m = [[0.0; SIZE]; SIZE];
        for (i, (row, plain)) in m.iter_mut().zip(plain).enumerate() {
            // Of the consistent one, only what moves along the axis is the same.
            if kind == MassKind::Lumped || i % 6 == 0 {
                row[..12].copy_from_slice(&plain);
            }
        }
        if kind == MassKind::Consistent {
            let line = beam.density * self.g.length;
            let inertias = [beam.area, beam.area, beam.iy + beam.iz];
            for (r, weight) in gauss4() {
                for (row, inertia) in self.place(r).iter().zip(inertias) {
                    add_square(&mut m, weight * line * inertia, row);
                }
            }
        }
        release::project(&m, &self.condensation).map(Some)
    }

    /// Kg of the axial force, condensed.
    fn geometric(&self, reference: &geometric::Reference) -> EResult<Matrix> {
        let l = self.g.length;
        let polar = (self.beam.iy + self.beam.iz) / self.beam.area;
        let mut kg = [[0.0; SIZE]; SIZE];
        for (r, w) in lateral::points(&reference.pieces(), 1.0) {
            let n = reference.axial(l, r)? * w * l;
            let fields = self.fields(r);
            add_square(&mut kg, n, &fields.slopes[0]);
            add_square(&mut kg, n, &fields.slopes[1]);
            add_square(&mut kg, n * polar, &fields.rate[0]);
        }
        release::project(&kg, &self.condensation)
    }

    /// What [`Self::geometric`] adds to the end actions and stations.
    fn geometric_output(
        &self,
        reference: &geometric::Reference,
        u: &Row,
        stations: &[Real],
    ) -> EResult<GeometricOutput> {
        let l = self.g.length;
        let ends = multiply(&self.geometric(reference)?, u)?;
        let d = multiply(&self.condensation, u)?;
        let slopes = |r: Real| self.fields(r).slopes.map(|row| along(&row, &d));
        let mut out = Vec::with_capacity(stations.len());
        let mut inclined_axial = Vec::with_capacity(stations.len());
        for &position in stations {
            // Moment of N on the deflection from i.
            let mut turned = [0.0; 2];
            for (r, w) in lateral::points(&reference.pieces(), position) {
                let n = reference.axial(l, r)? * w * l;
                for (sum, slope) in turned.iter_mut().zip(slopes(r)) {
                    *sum += n * slope;
                }
            }
            let n = reference.axial(l, position)?;
            inclined_axial.push(slopes(position).map(|slope| n * slope));
            let x = position * l;
            let forces_local = [
                0.0,
                -ends[1],
                -ends[2],
                -ends[3],
                -ends[4] - ends[2] * x - turned[1],
                -ends[5] + ends[1] * x + turned[0],
            ];
            for v in forces_local {
                finite(v, "Station of Kg")?;
            }
            out.push(StationResult {
                position,
                forces_local,
            });
        }
        Ok(GeometricOutput {
            added: ElementOutput {
                end_forces_local: ends[..12].to_vec(),
                stations: out,
            },
            inclined_axial,
        })
    }

    /// End actions and stations of the elastic member.
    fn output(&self, u: &Row, loads: &Loads, stations: &[Real]) -> EResult<ElementOutput> {
        let elastic = multiply(&self.condensed_stiffness()?, u)?;
        let f = self.load(loads)?;
        let mut ends = [0.0; 12];
        for (i, end) in ends.iter_mut().enumerate() {
            *end = finite(elastic[i] - f[i], "End action")?;
        }
        Ok(ElementOutput {
            end_forces_local: ends.to_vec(),
            stations: recover::stations(self.g.length, &ends, loads, stations)?,
        })
    }
}

impl Motions<SIZE> for Bar {
    fn fields(&self, r: Real) -> Fields<SIZE> {
        let l = self.g.length;
        let mut out = bending(l, r, self.phi);
        let rows = out.slopes.iter_mut().chain(&mut out.turn);
        for row in rows.chain(&mut out.rate) {
            *row = self.centered(*row);
        }
        let [ys, zs] = self.walls.shear_center;
        let shapes = deflection(l, r, 0.0).into_iter().zip(slope(l, r, 0.0));
        for (at, (turn, rate)) in TWIST.into_iter().zip(shapes) {
            out.turn[0][at] = turn;
            out.rate[0][at] = rate;
            // The centroid goes around the shear center.
            out.slopes[0][at] += zs * rate;
            out.slopes[1][at] -= ys * rate;
        }
        out
    }
    fn condensation(&self) -> &Matrix {
        &self.condensation
    }
    fn monosymmetry(&self) -> [Real; 2] {
        self.walls.monosymmetry
    }
}

/// Adds `f` times the square of a row.
fn add_square(m: &mut Matrix, f: Real, row: &Row) {
    for (i, out) in m.iter_mut().enumerate() {
        for (value, other) in out.iter_mut().zip(row) {
            *value += f * (row[i] * other);
        }
    }
}

impl Element for ThinWalledFrame3D {
    fn kind(&self) -> &'static str {
        self.beam.kind()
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
    fn shared_unknowns(&self) -> usize {
        usize::from(self.part)
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        crate::vector(committed, 0, "History")?;
        let bar = self.bar(ctx)?;
        let k = bar.condensed_stiffness()?;
        let f = multiply(&k, &self.local_vector(&bar.g, u_e)?)?;
        Ok(ElementResponse {
            internal_force: self.global_vector(&bar.g, &f)?,
            tangent: self.global_matrix(&bar.g, &k)?,
            trial_state: vec![],
        })
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        let bar = self.bar(ctx)?;
        let found = bar.mass(kind)?;
        found.map(|m| self.global_matrix(&bar.g, &m)).transpose()
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        self.beam.self_weight(acceleration)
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
        crate::vector(committed, 0, "History")?;
        crate::vector(u_e, self.size(), "u_e (m/rad)")?;
        let bar = self.bar(ctx)?;
        let reference = geometric::Reference::new(&self.beam, &bar.g, &u_e[..12], loads)?;
        self.global_matrix(&bar.g, &bar.geometric(&reference)?)
            .map(Some)
    }
    fn geometric_recover(
        &self,
        ctx: &ElementCtx<'_>,
        (reference, loads): (&[Real], &[MemberLoad]),
        u_e: &[Real],
        committed: &[Real],
        stations: &[Real],
    ) -> EResult<Option<GeometricOutput>> {
        crate::vector(committed, 0, "History")?;
        crate::vector(reference, self.size(), "Reference u_e (m/rad)")?;
        let bar = self.bar(ctx)?;
        let reference = geometric::Reference::new(&self.beam, &bar.g, &reference[..12], loads)?;
        bar.geometric_output(&reference, &self.local_vector(&bar.g, u_e)?, stations)
            .map(Some)
    }
    fn lateral_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        reference: &SectionReference<'_>,
    ) -> EResult<Option<DMat>> {
        let bar = self.bar(ctx)?;
        let kg = lateral::of(&bar, self, ctx, &bar.g, reference, |l| l.stiffness())?;
        self.global_matrix(&bar.g, &kg).map(Some)
    }
    fn lateral_recover(
        &self,
        ctx: &ElementCtx<'_>,
        reference: &SectionReference<'_>,
        u_e: &[Real],
        stations: &[Real],
    ) -> EResult<Option<ElementOutput>> {
        let bar = self.bar(ctx)?;
        let u = self.local_vector(&bar.g, u_e)?;
        lateral::of(&bar, self, ctx, &bar.g, reference, |l| {
            l.output(&u, stations).map(Some)
        })
    }
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        let bar = self.bar(ctx)?;
        let f = bar.load(&Loads::new(&bar.g, std::slice::from_ref(load))?)?;
        self.global_vector(&bar.g, &f)
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        crate::vector(committed, 0, "History")?;
        let bar = self.bar(ctx)?;
        let u = self.local_vector(&bar.g, u_e)?;
        bar.output(&u, &Loads::new(&bar.g, loads)?, stations)
    }
}
