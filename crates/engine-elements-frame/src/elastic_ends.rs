//! Rotational springs between the nodes and the ends of a two-node frame member.
use crate::{finite, invalid, vector};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, GeometricOutput, MassKind, MemberLoad,
    SectionReference,
};
use engine_core::math;
use engine_core::{ContractId, Dof, EResult, Real};
use engine_linalg::DMat;

/// Linear member whose ends turn with respect to their nodes against springs.
///
/// The slip `s` of each spring is condensed: with `P` its local axis in the global rotations
/// of the node, `(PᵀKP + k) s = Pᵀ(K u − f)`, and the inner element sees `u − P s`. A rigid
/// spring is none, and one without stiffness is a release. The kind, the loads, the stations,
/// and the end actions are those of the inner element. Works for D2 and D3 frames.
/// Derivation in provenance/ENG-CNX-002.md.
pub struct ElasticEnds {
    inner: Box<dyn Element>,
    springs: Vec<Spring>,
}

struct Spring {
    /// First rotation of its node in the vectors of the element.
    start: usize,
    /// Its axis in those rotations.
    axis: Vec<Real>,
    /// Its place in the local end actions.
    local: usize,
    /// N·m/rad.
    stiffness: Real,
}

impl Spring {
    fn along(&self, values: impl Fn(usize) -> Real) -> Real {
        let axis = self.axis.iter().enumerate();
        axis.map(|(k, a)| a * values(self.start + k)).sum()
    }
}

/// What the slips take out of an element at rest.
struct Condensed {
    /// `PᵀK`, one row per spring.
    coupling: Vec<Vec<Real>>,
    /// Lower Cholesky factor of `PᵀKP + k`.
    factor: Vec<Vec<Real>>,
}

impl Condensed {
    /// `L⁻¹ b`.
    fn forward(&self, b: &[Real]) -> Vec<Real> {
        let mut y: Vec<Real> = Vec::with_capacity(b.len());
        for (row, value) in self.factor.iter().zip(b) {
            let known: Real = row.iter().zip(&y).map(|(l, y)| l * y).sum();
            y.push((value - known) / row[y.len()]);
        }
        y
    }

    /// Slips that balance some moments on the springs.
    fn slips(&self, moments: &[Real]) -> Vec<Real> {
        let mut s = self.forward(moments);
        for i in (0..s.len()).rev() {
            let known: Real = (i + 1..s.len()).map(|j| self.factor[j][i] * s[j]).sum();
            s[i] = (s[i] - known) / self.factor[i][i];
        }
        s
    }
}

impl ElasticEnds {
    /// `axes` are the local x, y, and z of the member in global coordinates, and `stiffness`
    /// has those about them at each end, N·m/rad; none is a rigid joint. In D2 only z counts.
    ///
    /// ENG-E-0010 unless the element is a two-node frame without history, the axes are unit
    /// vectors, and the stiffnesses are positive; ENG-E-0008 for values that are not finite.
    pub fn new(
        inner: Box<dyn Element>,
        axes: [[Real; 3]; 3],
        stiffness: [[Option<Real>; 3]; 2],
    ) -> EResult<Self> {
        let n = inner.dofs_per_node().len();
        if inner.n_nodes() != 2 || !matches!(n, 3 | 6) || inner.state_len() != 0 {
            return Err(invalid(
                "Elastic ends require an elastic frame with two nodes.",
            ));
        }
        let mut springs = Vec::new();
        for (end, own) in stiffness.into_iter().enumerate() {
            for (k, value) in own.into_iter().enumerate() {
                let Some(value) = value else { continue };
                if finite(value, "Stiffness of an end (N·m/rad)")? <= 0.0 {
                    return Err(invalid(
                        "The stiffness of an end must be positive: use a release for none.",
                    ));
                }
                if n == 3 && k != 2 {
                    return Err(invalid("In D2 an end turns only about z."));
                }
                vector(&axes[k], 3, "Local axis")?;
                let size = axes[k].iter().fold(0.0, |s: Real, a| math::hypot(s, *a));
                if (size - 1.0).abs() > 1e-9 {
                    return Err(invalid("The local axes must be unit vectors."));
                }
                let (first, axis) = if n == 3 {
                    (2, vec![1.0])
                } else {
                    (3, axes[k].to_vec())
                };
                springs.push(Spring {
                    start: end * n + first,
                    axis,
                    local: end * n + if n == 3 { 2 } else { 3 + k },
                    stiffness: value,
                });
            }
        }
        Ok(Self { inner, springs })
    }

    fn condensed(&self, k: &DMat) -> EResult<Condensed> {
        let n = k.rows();
        let coupling: Vec<Vec<Real>> = self
            .springs
            .iter()
            .map(|s| (0..n).map(|c| s.along(|r| k.values()[n * r + c])).collect())
            .collect();
        let mut factor: Vec<Vec<Real>> = Vec::with_capacity(self.springs.len());
        for (i, own) in self.springs.iter().enumerate() {
            let mut row = Vec::with_capacity(i + 1);
            for (j, other) in self.springs[..=i].iter().enumerate() {
                let mut value = other.along(|c| coupling[i][c]);
                if i == j {
                    value += own.stiffness;
                }
                let known: Real = match factor.get(j) {
                    Some(done) => row.iter().zip(done).map(|(a, b): (&Real, _)| a * b).sum(),
                    None => row.iter().map(|a| a * a).sum(),
                };
                let rest = finite(value - known, "Stiffness of the ends")?;
                row.push(match factor.get(j) {
                    Some(done) => rest / done[j],
                    None if rest > 0.0 => math::sqrt(rest),
                    None => return Err(invalid("The ends of a member have no stiffness.")),
                });
            }
            factor.push(row);
        }
        Ok(Condensed { coupling, factor })
    }

    fn at_rest(&self, ctx: &ElementCtx<'_>) -> EResult<(DMat, Condensed)> {
        let size = 2 * self.inner.dofs_per_node().len();
        let k = self.inner.respond(ctx, &vec![0.0; size], &[])?.tangent;
        let condensed = self.condensed(&k)?;
        Ok((k, condensed))
    }

    fn moments(&self, f: &[Real]) -> Vec<Real> {
        self.springs.iter().map(|s| s.along(|i| f[i])).collect()
    }

    /// `u − P s`.
    fn turned(&self, u: &[Real], slips: &[Real]) -> EResult<Vec<Real>> {
        let mut out = u.to_vec();
        for (spring, slip) in self.springs.iter().zip(slips) {
            for (k, a) in spring.axis.iter().enumerate() {
                let i = spring.start + k;
                out[i] = finite(out[i] - a * slip, "Rotation of an end (rad)")?;
            }
        }
        Ok(out)
    }

    /// Displacements of the ends of the inner element under some loads.
    fn at_ends(
        &self,
        ctx: &ElementCtx<'_>,
        condensed: &Condensed,
        u: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<Real>> {
        vector(u, 2 * self.inner.dofs_per_node().len(), "u_e (m/rad)")?;
        let mut moments: Vec<Real> = condensed
            .coupling
            .iter()
            .map(|row| row.iter().zip(u).map(|(k, u)| k * u).sum())
            .collect();
        for load in loads {
            let own = self.moments(&self.inner.load_vector(ctx, load)?);
            for (moment, own) in moments.iter_mut().zip(own) {
                *moment -= own;
            }
        }
        self.turned(u, &condensed.slips(&moments))
    }

    /// Adds what some moments of Kg on the springs do to the actions of the inner element.
    fn turn_ends(
        &self,
        ctx: &ElementCtx<'_>,
        (condensed, moments): (&Condensed, &[Real]),
        stations: &[Real],
        added: &mut ElementOutput,
    ) -> EResult<()> {
        let still = vec![0.0; 2 * self.inner.dofs_per_node().len()];
        let turned = self.turned(&still, &condensed.slips(moments))?;
        let more = self.inner.recover(ctx, &turned, &[], &[], stations)?;
        for (value, more) in added.end_forces_local.iter_mut().zip(more.end_forces_local) {
            *value = finite(*value + more, "End action of Kg")?;
        }
        for (station, more) in added.stations.iter_mut().zip(more.stations) {
            for (value, more) in station.forces_local.iter_mut().zip(more.forces_local) {
                *value = finite(*value + more, "Station of Kg")?;
            }
        }
        Ok(())
    }

    /// `f − KP (PᵀKP + k)⁻¹ Pᵀ f`.
    fn at_nodes(&self, condensed: &Condensed, f: &[Real]) -> EResult<Vec<Real>> {
        let slips = condensed.slips(&self.moments(f));
        let mut out = f.to_vec();
        for (row, slip) in condensed.coupling.iter().zip(slips) {
            for (out, k) in out.iter_mut().zip(row) {
                *out = finite(*out - k * slip, "Load of the nodes")?;
            }
        }
        Ok(out)
    }

    /// `Tᵀ M T` with `T = I − P (PᵀKP + k)⁻¹ PᵀK`, exactly symmetric.
    fn project(&self, condensed: &Condensed, m: &DMat) -> EResult<DMat> {
        let n = m.rows();
        // Column j of T is what the inner element sees when only the node moves along j.
        let mut columns = Vec::with_capacity(n);
        for j in 0..n {
            let mut unit = vec![0.0; n];
            unit[j] = 1.0;
            let moments: Vec<_> = condensed.coupling.iter().map(|row| row[j]).collect();
            columns.push(self.turned(&unit, &condensed.slips(&moments))?);
        }
        let times: Vec<Vec<Real>> = columns
            .iter()
            .map(|t| {
                let rows = m.values().chunks_exact(n);
                rows.map(|row| row.iter().zip(t).map(|(a, b)| a * b).sum())
                    .collect()
            })
            .collect();
        symmetric(n, |i, j| {
            columns[i].iter().zip(&times[j]).map(|(a, b)| a * b).sum()
        })
    }
}

fn symmetric(n: usize, value: impl Fn(usize, usize) -> Real) -> EResult<DMat> {
    let mut out = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let v = finite(value(i, j), "Matrix with elastic ends")?;
            out[n * i + j] = v;
            out[n * j + i] = v;
        }
    }
    DMat::new(n, n, out)
}

impl Element for ElasticEnds {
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
    fn span(&self, ctx: &ElementCtx<'_>) -> EResult<Vec<[Real; 3]>> {
        self.inner.span(ctx)
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        vector(u_e, 2 * self.inner.dofs_per_node().len(), "u_e (m/rad)")?;
        if !committed.is_empty() {
            return Err(invalid("Elastic ends have no history."));
        }
        let (k, condensed) = self.at_rest(ctx)?;
        let n = k.rows();
        // K − WᵀW, with W = L⁻¹ PᵀK.
        let w: Vec<Vec<Real>> = (0..n)
            .map(|j| {
                let column: Vec<_> = condensed.coupling.iter().map(|row| row[j]).collect();
                condensed.forward(&column)
            })
            .collect();
        let tangent = symmetric(n, |i, j| {
            let taken: Real = w[i].iter().zip(&w[j]).map(|(a, b)| a * b).sum();
            k.values()[n * i + j] - taken
        })?;
        let mut internal_force = Vec::with_capacity(n);
        for row in tangent.values().chunks_exact(n) {
            let force = row.iter().zip(u_e).map(|(k, u)| k * u).sum();
            internal_force.push(finite(force, "Internal force")?);
        }
        Ok(ElementResponse {
            internal_force,
            tangent,
            trial_state: Vec::new(),
        })
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        let Some(m) = self.inner.mass(ctx, kind)? else {
            return Ok(None);
        };
        let (_, condensed) = self.at_rest(ctx)?;
        self.project(&condensed, &m).map(Some)
    }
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
        let (_, condensed) = self.at_rest(ctx)?;
        let u = self.at_ends(ctx, &condensed, u_e, loads)?;
        self.inner
            .loaded_geometric_stiffness(ctx, &u, committed, loads)?
            .map(|m| self.project(&condensed, &m))
            .transpose()
    }
    fn geometric_recover(
        &self,
        ctx: &ElementCtx<'_>,
        (reference, loads): (&[Real], &[MemberLoad]),
        u_e: &[Real],
        committed: &[Real],
        stations: &[Real],
    ) -> EResult<Option<GeometricOutput>> {
        let (_, condensed) = self.at_rest(ctx)?;
        let reference = self.at_ends(ctx, &condensed, reference, loads)?;
        // As the projected matrix, without the slips of the span loads.
        let u = self.at_ends(ctx, &condensed, u_e, &[])?;
        let found =
            self.inner
                .geometric_recover(ctx, (&reference, loads), &u, committed, stations)?;
        let Some(mut found) = found else {
            return Ok(None);
        };
        // The moments that Kg puts on the springs turn the ends a little more.
        let ends = &found.added.end_forces_local;
        let moments: Vec<_> = self.springs.iter().map(|s| ends[s.local]).collect();
        self.turn_ends(ctx, (&condensed, &moments), stations, &mut found.added)?;
        Ok(Some(found))
    }
    fn lateral_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        reference: &SectionReference<'_>,
    ) -> EResult<Option<DMat>> {
        let (_, condensed) = self.at_rest(ctx)?;
        let mut loads = reference.loads.to_vec();
        loads.extend(reference.inside.iter().cloned());
        let own = SectionReference {
            displacements: &self.at_ends(ctx, &condensed, reference.displacements, &loads)?,
            ..*reference
        };
        let found = self.inner.lateral_stiffness(ctx, &own)?;
        found.map(|m| self.project(&condensed, &m)).transpose()
    }
    fn lateral_recover(
        &self,
        ctx: &ElementCtx<'_>,
        reference: &SectionReference<'_>,
        u_e: &[Real],
        stations: &[Real],
    ) -> EResult<Option<ElementOutput>> {
        let (_, condensed) = self.at_rest(ctx)?;
        let mut loads = reference.loads.to_vec();
        loads.extend(reference.inside.iter().cloned());
        let own = SectionReference {
            displacements: &self.at_ends(ctx, &condensed, reference.displacements, &loads)?,
            ..*reference
        };
        let u = self.at_ends(ctx, &condensed, u_e, &[])?;
        let Some(m) = self.inner.lateral_stiffness(ctx, &own)? else {
            return Ok(None);
        };
        let Some(mut found) = self.inner.lateral_recover(ctx, &own, &u, stations)? else {
            return Ok(None);
        };
        let forces: Vec<Real> = m
            .values()
            .chunks_exact(u.len())
            .map(|row| row.iter().zip(&u).map(|(k, u)| k * u).sum())
            .collect();
        let moments = self.moments(&forces);
        self.turn_ends(ctx, (&condensed, &moments), stations, &mut found)?;
        Ok(Some(found))
    }
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        let (_, condensed) = self.at_rest(ctx)?;
        self.at_nodes(&condensed, &self.inner.load_vector(ctx, load)?)
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        let (_, condensed) = self.at_rest(ctx)?;
        let u = self.at_ends(ctx, &condensed, u_e, loads)?;
        self.inner.recover(ctx, &u, committed, loads, stations)
    }
}
