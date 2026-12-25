//! The cable and the bar as `element/1`, for the assembly and the Newton method of the engine.
//!
//! That is how a mast of frames is held by guys, or a beam by stays. The coordinates of the
//! context are those of the model and `u_e` are total displacements of any size; the frames
//! joined to them keep their own hypotheses. Only translations, in 2 or 3 dimensions.
//!
//! Loads are per unstressed length and in global axes. A uniform load or a weight on a cable
//! changes its curve, so it enters [`Element::respond_loaded`]; `load_vector` gives half to each
//! end, and the internal force carries the difference.
use crate::bar::Bar;
use crate::catenary::{Cable, Catenary};
use crate::vector::{add, finite_vector, norm, scale, sub, Matrix, Vector};
use crate::{invalid, not_negative};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad, StationResult,
};
use engine_core::{ContractId, Dim, Dof, EResult, Real};
use engine_linalg::DMat;

/// [`Cable`] as an element, `cable2d.catenary` or `cable3d.catenary`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CableElement {
    dim: Dim,
    cable: Cable,
    mass_per_length: Real,
}

/// [`Bar`] as an element, `bar2d.corotational` or `bar3d.corotational`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarElement {
    dim: Dim,
    bar: Bar,
    mass_per_length: Real,
}

impl CableElement {
    /// Cable whose own load always acts, and its mass per unstressed length, kg/m.
    ///
    /// The mass serves [`Element::mass`] and [`Element::self_weight`]: do not also include the
    /// weight in the load of the cable if the model applies it.
    pub fn new(dim: Dim, cable: Cable, mass_per_length: Real) -> EResult<Self> {
        planar(dim, cable.load())?;
        not_negative(mass_per_length, "Mass of the cable (kg/m)")?;
        Ok(Self {
            dim,
            cable,
            mass_per_length,
        })
    }

    fn hang(&self, chord: Vector, loads: &[MemberLoad]) -> EResult<Catenary> {
        let load = add(self.cable.load(), total(self.dim, loads)?);
        self.cable.with_load(load)?.hang(chord)
    }
}

impl BarElement {
    /// Bar whose own load always acts, and its mass per unstressed length, kg/m.
    pub fn new(dim: Dim, bar: Bar, mass_per_length: Real) -> EResult<Self> {
        planar(dim, bar.load())?;
        not_negative(mass_per_length, "Mass of the bar (kg/m)")?;
        Ok(Self {
            dim,
            bar,
            mass_per_length,
        })
    }
}

fn axes(dim: Dim) -> usize {
    match dim {
        Dim::D2 => 2,
        Dim::D3 => 3,
    }
}

fn planar(dim: Dim, load: Vector) -> EResult<Vector> {
    finite_vector(load, "Load (N/m)")?;
    if dim == Dim::D2 && load[2] != 0.0 {
        return Err(invalid(
            "Cable or bar in 2D: its load must be in the XY plane.",
        ));
    }
    Ok(load)
}

/// Sum of the loads, N/m.
fn total(dim: Dim, loads: &[MemberLoad]) -> EResult<Vector> {
    let mut sum = [0.0; 3];
    for load in loads {
        let force =
            match load {
                MemberLoad::Uniform {
                    force_per_length,
                    moment_per_length,
                } if *moment_per_length == [0.0; 3] => *force_per_length,
                MemberLoad::Weight { force_per_length } => *force_per_length,
                _ => return Err(invalid(
                    "Cable or bar: only uniform forces and weight; divide it at a point load, and \
                     give a change of temperature as its unstressed length.",
                )),
            };
        sum = add(sum, planar(dim, force)?);
    }
    Ok(sum)
}

/// Chord in the model and relative displacement of its ends.
fn chord(dim: Dim, ctx: &ElementCtx<'_>, u: &[Real], state: &[Real]) -> EResult<[Vector; 2]> {
    let n = axes(dim);
    if ctx.dim != dim || ctx.coords.len() != 2 || u.len() != 2 * n || !state.is_empty() {
        return Err(invalid(
            "Cable or bar: it takes two nodes with translations, in its dimension, and no history.",
        ));
    }
    if dim == Dim::D2 && ctx.coords.iter().any(|p| p[2] != 0.0) {
        return Err(invalid("Cable or bar in 2D: its nodes must have Z = 0."));
    }
    let mut relative = [0.0; 3];
    for (axis, value) in relative.iter_mut().enumerate().take(n) {
        *value = u[n + axis] - u[axis];
    }
    Ok([
        finite_vector(sub(ctx.coords[1], ctx.coords[0]), "Chord (m)")?,
        finite_vector(relative, "Relative displacement (m)")?,
    ])
}

/// Forces on the nodes, `−start` and `end`, and the blocks `k −k −k k`.
fn response(dim: Dim, [start, end]: [Vector; 2], k: &Matrix) -> EResult<ElementResponse> {
    let n = axes(dim);
    let forces = scale(start, -1.0).into_iter().take(n);
    let mut tangent = vec![0.0; 4 * n * n];
    for (i, value) in tangent.iter_mut().enumerate() {
        let (row, col) = (i / (2 * n), i % (2 * n));
        let sign = if (row < n) == (col < n) { 1.0 } else { -1.0 };
        *value = sign * k[row % n][col % n];
    }
    Ok(ElementResponse {
        internal_force: forces.chain(end.into_iter().take(n)).collect(),
        tangent: DMat::new(2 * n, 2 * n, tangent)?,
        trial_state: Vec::new(),
    })
}

fn halves(dim: Dim, load: Vector, length: Real) -> Vec<Real> {
    let half = scale(load, length / 2.0);
    let n = axes(dim);
    (0..2 * n).map(|i| half[i % n]).collect()
}

fn mass(dim: Dim, total: Real, kind: MassKind) -> EResult<Option<DMat>> {
    if total == 0.0 {
        return Ok(None);
    }
    let n = 2 * axes(dim);
    let (diagonal, off) = match kind {
        MassKind::Lumped => (total / 2.0, 0.0),
        MassKind::Consistent => (total / 3.0, total / 6.0),
    };
    let entry = |i: usize| {
        let (row, col) = (i / n, i % n);
        if row == col {
            diagonal
        } else if row % (n / 2) == col % (n / 2) {
            off
        } else {
            0.0
        }
    };
    DMat::new(n, n, (0..n * n).map(entry).collect()).map(Some)
}

fn weight(mass_per_length: Real, acceleration: Vector) -> EResult<MemberLoad> {
    let force_per_length = scale(
        finite_vector(acceleration, "Acceleration (m/s²)")?,
        mass_per_length,
    );
    Ok(MemberLoad::Weight { force_per_length })
}

/// Axial forces at the ends and stations, along the axis of the part at each place.
fn output(dim: Dim, ends: [Real; 2], stations: Vec<(Real, Real)>) -> ElementOutput {
    let n = axes(dim);
    let mut end_forces_local = vec![0.0; 2 * n];
    end_forces_local[0] = -ends[0];
    end_forces_local[n] = ends[1];
    ElementOutput {
        end_forces_local,
        stations: stations
            .into_iter()
            .map(|(position, axial)| StationResult {
                position,
                forces_local: [axial, 0.0, 0.0, 0.0, 0.0, 0.0],
            })
            .collect(),
    }
}

fn dofs(dim: Dim) -> &'static [Dof] {
    match dim {
        Dim::D2 => &[Dof::Ux, Dof::Uy],
        Dim::D3 => &[Dof::Ux, Dof::Uy, Dof::Uz],
    }
}

impl Element for CableElement {
    fn kind(&self) -> &'static str {
        match self.dim {
            Dim::D2 => "cable2d.catenary",
            Dim::D3 => "cable3d.catenary",
        }
    }
    fn contract(&self) -> ContractId {
        ContractId::new("element", 1, 0)
    }
    fn n_nodes(&self) -> usize {
        2
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        dofs(self.dim)
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        Ok(self.respond_loaded(ctx, u_e, committed, &[], &[])?.0)
    }
    fn respond_loaded(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        rate: &[MemberLoad],
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        let [chord, relative] = chord(self.dim, ctx, u_e, committed)?;
        let hung = self.hang(add(chord, relative), loads)?;
        // The part of the loads that load_vector puts at the nodes is not internal.
        let length = self.cable.unstressed_length();
        let half = scale(total(self.dim, loads)?, length / 2.0);
        let [start, end] = hung.end_tensions();
        let ends = [sub(start, half), add(end, half)];
        let middle = hung.load_rate(total(self.dim, rate)?);
        let n = axes(self.dim);
        let change = (0..2 * n)
            .map(|i| if i < n { -middle[i] } else { middle[i - n] })
            .collect();
        Ok((response(self.dim, ends, &hung.stiffness())?, change))
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        chord(self.dim, ctx, &vec![0.0; 2 * axes(self.dim)], &[])?;
        let total = self.mass_per_length * self.cable.unstressed_length();
        mass(self.dim, total, kind)
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        weight(self.mass_per_length, acceleration)
    }
    fn geometric_stiffness(
        &self,
        _ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
    ) -> EResult<Option<DMat>> {
        // The tangent already includes it.
        Ok(None)
    }
    fn load_vector(&self, _ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        let load = total(self.dim, std::slice::from_ref(load))?;
        Ok(halves(self.dim, load, self.cable.unstressed_length()))
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        let [chord, relative] = chord(self.dim, ctx, u_e, committed)?;
        let hung = self.hang(add(chord, relative), loads)?;
        let stations = stations
            .iter()
            .map(|&x| Ok((x, norm(hung.point(x)?.tension))))
            .collect::<EResult<_>>()?;
        Ok(output(self.dim, hung.end_tensions().map(norm), stations))
    }
}

impl Element for BarElement {
    fn kind(&self) -> &'static str {
        match self.dim {
            Dim::D2 => "bar2d.corotational",
            Dim::D3 => "bar3d.corotational",
        }
    }
    fn contract(&self) -> ContractId {
        ContractId::new("element", 1, 0)
    }
    fn n_nodes(&self) -> usize {
        2
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        dofs(self.dim)
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        let [chord, relative] = chord(self.dim, ctx, u_e, committed)?;
        let state = self.bar.place(chord, relative)?;
        let force = scale(state.direction, state.force);
        let half = scale(self.bar.load(), self.bar.unstressed_length() / 2.0);
        response(
            self.dim,
            [add(force, half), sub(force, half)],
            &state.stiffness,
        )
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        chord(self.dim, ctx, &vec![0.0; 2 * axes(self.dim)], &[])?;
        let total = self.mass_per_length * self.bar.unstressed_length();
        mass(self.dim, total, kind)
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        weight(self.mass_per_length, acceleration)
    }
    fn geometric_stiffness(
        &self,
        _ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
    ) -> EResult<Option<DMat>> {
        // The tangent already includes it.
        Ok(None)
    }
    fn load_vector(&self, _ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        let load = total(self.dim, std::slice::from_ref(load))?;
        Ok(halves(self.dim, load, self.bar.unstressed_length()))
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        let [chord, relative] = chord(self.dim, ctx, u_e, committed)?;
        let state = self.bar.place(chord, relative)?;
        // The load along the axis varies the force; the part across it bends the bar as a beam
        // on two hinges, which is not reported.
        let load = add(self.bar.load(), total(self.dim, loads)?);
        let along = crate::vector::dot(&load, &state.direction) * self.bar.unstressed_length();
        let at = |x: Real| state.force + along * (0.5 - x);
        if stations.iter().any(|x| !(0.0..=1.0).contains(x)) {
            return Err(invalid("Bar: stations go from 0 to 1."));
        }
        let stations = stations.iter().map(|&x| (x, at(x))).collect();
        Ok(output(self.dim, [at(0.0), at(1.0)], stations))
    }
}
