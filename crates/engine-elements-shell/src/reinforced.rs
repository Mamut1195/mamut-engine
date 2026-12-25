//! `shell.quad_reinforced`: wall or slab of concrete that cracks and crushes, with layers of
//! bars that yield.
//!
//! It has the displacements of [`Shell`]: the same membrane, bending, and incompatible modes.
//! The thickness is divided in strips, each with its plane stress, so axial force, in-plane
//! shear, and both moments act together. Bars are smeared layers with stress only along their
//! direction, perfectly bonded. Transverse shear and the tie of the normal rotation stay
//! elastic: it does not see punching or the shear failure of a slab.
//!
//! Derivation in `provenance/ENG-ELM-018.md`.
use crate::geometry::{Geometry, GAUSS};
use crate::matrices::{dot, solve, Matrix, Modes, Rows, Vector};
use crate::section::{AreaMass, Section, Stiffness};
use crate::{finite, invalid, size, spread, Shell};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad, SurfacePoint,
    UniaxialLaw,
};
use engine_core::math;
use engine_core::{ContractId, Dof, EResult, EngineError, Real};
use engine_laws::plane::{CrackedConcrete, CrackedConcreteParams};
use engine_linalg::DMat;
use std::sync::Arc;

/// Iterations of the internal modes of one element.
const MAX_ITERATIONS: usize = 100;
/// Changes of length of one correction of them.
const MAX_CUTS: usize = 8;
/// Unbalanced force of the modes over the sum of what balances.
const TOLERANCE: Real = 1e-10;

/// Bars at one height, smeared along the width.
#[derive(Clone)]
pub struct BarLayer {
    /// Uniaxial law.
    pub law: Arc<dyn UniaxialLaw>,
    /// Area per width, m²/m.
    pub area: Real,
    /// Height over the plane of the nodes, m.
    pub z: Real,
    /// Angle of the bars from local x towards local y, rad.
    pub angle: Real,
}

/// Concrete centered on the nodes, and its bars. The concrete that they displace is not removed.
#[derive(Clone)]
pub struct ReinforcedSection {
    /// Concrete.
    pub concrete: CrackedConcreteParams,
    /// Length of the zone to which the crushing strain belongs, m.
    pub crushing_length: Real,
    /// Thickness, m.
    pub thickness: Real,
    /// Strips of the thickness.
    pub strips: usize,
    /// Mass per volume, kg/m³.
    pub density: Real,
    /// Layers of bars.
    pub bars: Vec<BarLayer>,
}

/// Least and greatest strain of the concrete, principal, and of each layer of bars.
#[derive(Clone, Debug, PartialEq)]
pub struct Strains {
    /// Concrete.
    pub concrete: [Real; 2],
    /// Bars, in their order.
    pub bars: Vec<[Real; 2]>,
}

/// Four-node shell with a [`ReinforcedSection`].
#[derive(Clone)]
pub struct ReinforcedShell {
    section: ReinforcedSection,
    at_rest: Shell,
}

/// Resultants `[N, M]` and tangent at a point.
struct Point {
    force: [Real; 6],
    tangent: [[Real; 6]; 6],
}

/// The four Gauss points for some amplitudes of the internal modes.
#[derive(Default)]
struct Balance {
    stresses: [[Real; 9]; 4],
    tangents: [[[Real; 9]; 9]; 4],
    /// Stiffness of the modes.
    internal: [[Real; 4]; 4],
    /// Unbalanced force of the modes, and the sum of what balances.
    left: Modes,
    scale: Real,
}

impl Balance {
    fn settled(&self) -> bool {
        self.left.iter().all(|v| v.abs() <= TOLERANCE * self.scale)
    }
}

impl ReinforcedShell {
    /// `axis` is as in [`Shell::new`], and gives the bars their local x.
    ///
    /// ENG-E-0010 for a thickness, area, or height out of range, or parameters that the
    /// concrete rejects; ENG-E-0008 for nonfinite values.
    pub fn new(section: ReinforcedSection, axis: Option<[Real; 3]>) -> EResult<Self> {
        let ReinforcedSection {
            thickness: t,
            density,
            ..
        } = section;
        finite(&[t, density, section.crushing_length])?;
        if t <= 0.0 || density < 0.0 || section.strips == 0 || section.crushing_length <= 0.0 {
            return Err(invalid(
                "Reinforced shell: thickness, strips, and crushing_length must be positive, and density not negative.",
            ));
        }
        for bar in &section.bars {
            finite(&[bar.area, bar.z, bar.angle])?;
            if bar.area <= 0.0 || bar.z.abs() > t / 2.0 {
                return Err(invalid(
                    "Reinforced shell: the bars need a positive area per width and a height inside the thickness.",
                ));
            }
        }
        // A tiny element never breaks its own energy limit; the real one is checked with it.
        let tiny = 1e-6 * t;
        let concrete = CrackedConcrete::new(section.concrete, section.crushing_length, tiny)?;
        let still = section.initial_state();
        let mut trial = still.clone();
        let rest = section
            .respond(&concrete, &[0.0; 6], &still, &mut trial)?
            .tangent;
        let block = |i: usize, j: usize| {
            std::array::from_fn(|a| std::array::from_fn(|b| rest[i + a][j + b]))
        };
        let shear = 5.0 / 6.0 * concrete.modulus() / 2.0 * t;
        let mass = AreaMass {
            total: density * t,
            first_moment: 0.0,
            second_moment: density * t * t * t / 12.0,
        };
        let stiffness = Stiffness {
            membrane: block(0, 0),
            coupling: block(0, 3),
            bending: block(3, 3),
            shear: [[shear, 0.0], [0.0, shear]],
        };
        let at_rest = Shell::with_section(Section::from_stiffness(&stiffness, mass)?, axis)?;
        Ok(Self { section, at_rest })
    }

    /// The same shell without cracks or yielding, for its mass and its loads.
    pub fn at_rest(&self) -> &Shell {
        &self.at_rest
    }

    fn concrete(&self, g: &Geometry) -> EResult<CrackedConcrete> {
        let area: Real = g.gauss().iter().map(|p| p.area).sum();
        CrackedConcrete::new(
            self.section.concrete,
            self.section.crushing_length,
            math::sqrt(area),
        )
    }

    /// Strain `[ε, κ, γ, θz]` of a point.
    fn strain(rows: &Rows, u: &Vector, modes: &Modes) -> [Real; 9] {
        std::array::from_fn(|i| dot(&rows.nodal[i], u) + dot(&rows.modes[i], modes))
    }

    fn split<'a>(&self, committed: &'a [Real]) -> EResult<(&'a [Real], Modes)> {
        size(committed, self.state_len())?;
        let (points, modes) = committed.split_at(4 * self.section.state_len());
        let mut start = [0.0; 4];
        start.copy_from_slice(modes);
        Ok((points, start))
    }

    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]` at the center and the corners, as
    /// `SurfaceElement::recover_surface`, for the accepted history.
    pub fn recover_state(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Vec<SurfacePoint>> {
        size(u_e, 24)?;
        let g = self.at_rest.geometry(ctx)?;
        let concrete = self.concrete(&g)?;
        let u = g.local_vector(u_e);
        let (histories, modes) = self.split(committed)?;
        let width = self.section.state_len();
        let mut trial = vec![0.0; width];
        let mut sampled = [[0.0; 8]; 4];
        for (i, rows) in Rows::of(&g).iter().enumerate() {
            let strain = Self::strain(rows, &u, &modes);
            let mut own = [0.0; 6];
            own.copy_from_slice(&strain[..6]);
            let history = &histories[i * width..][..width];
            let point = self.section.respond(&concrete, &own, history, &mut trial)?;
            sampled[i][..6].copy_from_slice(&point.force);
            for a in 0..2 {
                sampled[i][6 + a] = self.at_rest.section.moduli[6 + a][6 + a] * strain[6 + a];
            }
        }
        spread(&sampled)
    }

    /// Strains now, among the points of the element and its strips.
    pub fn strains(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Strains> {
        size(u_e, 24)?;
        let g = self.at_rest.geometry(ctx)?;
        let u = g.local_vector(u_e);
        let (_, modes) = self.split(committed)?;
        let none = [Real::INFINITY, Real::NEG_INFINITY];
        let mut out = Strains {
            concrete: none,
            bars: vec![none; self.section.bars.len()],
        };
        let widen = |range: &mut [Real; 2], low: Real, high: Real| {
            *range = [range[0].min(low), range[1].max(high)];
        };
        for rows in Rows::of(&g) {
            let strain = Self::strain(&rows, &u, &modes);
            for z in self.section.heights() {
                let [x, y, xy] = [0, 1, 2].map(|i| strain[i] + z * strain[3 + i]);
                let radius = math::hypot(0.5 * (x - y), 0.5 * xy);
                let mean = 0.5 * (x + y);
                widen(&mut out.concrete, mean - radius, mean + radius);
            }
            for (bar, range) in self.section.bars.iter().zip(&mut out.bars) {
                let along = bar.row();
                let own = (0..3)
                    .map(|i| along[i] * (strain[i] + bar.z * strain[3 + i]))
                    .sum();
                widen(range, own, own);
            }
        }
        Ok(out)
    }
}

impl BarLayer {
    /// Strain along the bars from `[εx, εy, γxy]`.
    fn row(&self) -> [Real; 3] {
        let (c, s) = (math::cos(self.angle), math::sin(self.angle));
        [c * c, s * s, s * c]
    }
}

impl ReinforcedSection {
    fn state_len(&self) -> usize {
        let bars: usize = self.bars.iter().map(|b| b.law.state_len()).sum();
        self.concrete_len() + bars
    }

    fn initial_state(&self) -> Vec<Real> {
        let mut state = vec![0.0; self.concrete_len()];
        for bar in &self.bars {
            state.extend(bar.law.initial_state());
        }
        state
    }

    /// Two Gauss points in each strip, so the bending stiffness at rest is exact.
    fn heights(&self) -> impl Iterator<Item = Real> + '_ {
        let depth = self.thickness / self.strips as Real;
        (0..self.strips).flat_map(move |i| {
            let middle = (i as Real + 0.5) * depth - self.thickness / 2.0;
            [-GAUSS, GAUSS].map(|x| middle + x * depth / 2.0)
        })
    }

    /// Values of the history of the concrete.
    fn concrete_len(&self) -> usize {
        2 * self.strips * CrackedConcrete::STATE_LEN
    }

    fn respond(
        &self,
        concrete: &CrackedConcrete,
        strain: &[Real; 6],
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<Point> {
        let mut force = [0.0; 6];
        let mut tangent = [[0.0; 6]; 6];
        let at = |z: Real| -> [Real; 3] { std::array::from_fn(|i| strain[i] + z * strain[3 + i]) };
        let mut add = |z: Real, area: Real, stress: [Real; 3], slope: [[Real; 3]; 3]| {
            for i in 0..3 {
                force[i] += area * stress[i];
                force[3 + i] += area * z * stress[i];
                for j in 0..3 {
                    let k = area * slope[i][j];
                    tangent[i][j] += k;
                    tangent[i][3 + j] += z * k;
                    tangent[3 + i][j] += z * k;
                    tangent[3 + i][3 + j] += z * z * k;
                }
            }
        };
        let part = self.thickness / (2 * self.strips) as Real;
        let split = self.concrete_len();
        let (strips, mut bars) = committed.split_at(split);
        let (new_strips, mut new_bars) = trial.split_at_mut(split);
        let histories = strips.chunks_exact(CrackedConcrete::STATE_LEN);
        let trials = new_strips.chunks_exact_mut(CrackedConcrete::STATE_LEN);
        for ((z, history), trial) in self.heights().zip(histories).zip(trials) {
            let (stress, slope) = concrete.respond(at(z), history, trial)?;
            add(z, part, stress, slope);
        }
        for bar in &self.bars {
            let row = bar.row();
            let (history, rest) = bars.split_at(bar.law.state_len());
            let (trial, rest_trial) = std::mem::take(&mut new_bars).split_at_mut(history.len());
            (bars, new_bars) = (rest, rest_trial);
            let along = at(bar.z).iter().zip(row).map(|(e, r)| e * r).sum();
            let [stress, slope] = bar.law.respond_into(along, history, trial)?;
            let slopes = row.map(|a| row.map(|b| slope * a * b));
            add(bar.z, bar.area, row.map(|a| stress * a), slopes);
        }
        Ok(Point { force, tangent })
    }
}

impl Element for ReinforcedShell {
    fn kind(&self) -> &'static str {
        "shell.quad_reinforced"
    }
    fn contract(&self) -> ContractId {
        self.at_rest.contract()
    }
    fn n_nodes(&self) -> usize {
        4
    }
    fn dofs_per_node(&self) -> &'static [Dof] {
        self.at_rest.dofs_per_node()
    }
    /// The history of each Gauss point, and the amplitudes of the internal modes.
    fn state_len(&self) -> usize {
        4 * self.section.state_len() + 4
    }
    fn initial_state(&self) -> Vec<Real> {
        let mut state = self.section.initial_state().repeat(4);
        state.extend([0.0; 4]);
        state
    }
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        size(u_e, 24)?;
        let g = self.at_rest.geometry(ctx)?;
        let concrete = self.concrete(&g)?;
        let u = g.local_vector(u_e);
        let (histories, mut modes) = self.split(committed)?;
        let width = self.section.state_len();
        let moduli = &self.at_rest.section.moduli;
        let gauss = g.gauss();
        let rows = Rows::of(&g);
        let mut trial = vec![0.0; self.state_len()];
        let pull = |stress: &[Real; 9], rows: &Rows, m: usize| -> Real {
            (0..9).map(|i| rows.modes[i][m] * stress[i]).sum()
        };
        let rest = |out: &mut [[Real; 4]; 4], d: &[[Real; 9]; 9], rows: &Rows, area: Real| {
            for (m, line) in out.iter_mut().enumerate() {
                for (n, sum) in line.iter_mut().enumerate() {
                    for (left, d) in rows.modes.iter().zip(d) {
                        for (right, d) in rows.modes.iter().zip(d) {
                            *sum += area * left[m] * d * right[n];
                        }
                    }
                }
            }
        };
        let mut steady = [[0.0; 4]; 4];
        for (p, rows) in gauss.iter().zip(&rows) {
            rest(&mut steady, moduli, rows, p.area);
        }
        let mut balance = |modes: &Modes| -> EResult<Balance> {
            let mut out = Balance::default();
            for (i, (p, rows)) in gauss.iter().zip(&rows).enumerate() {
                let strain = Self::strain(rows, &u, modes);
                let mut own = [0.0; 6];
                own.copy_from_slice(&strain[..6]);
                let history = &histories[i * width..][..width];
                let trial = &mut trial[i * width..][..width];
                let point = self.section.respond(&concrete, &own, history, trial)?;
                let (stress, tangent) = (&mut out.stresses[i], &mut out.tangents[i]);
                stress[..6].copy_from_slice(&point.force);
                for (row, own) in tangent.iter_mut().zip(&point.tangent) {
                    row[..6].copy_from_slice(own);
                }
                for k in 6..9 {
                    tangent[k][k] = moduli[k][k];
                    stress[k] = moduli[k][k] * strain[k];
                }
                for (m, sum) in out.left.iter_mut().enumerate() {
                    *sum -= p.area * pull(stress, rows, m);
                    let parts = (0..9).map(|k| (rows.modes[k][m] * stress[k]).abs());
                    out.scale += p.area * parts.sum::<Real>();
                }
                rest(&mut out.internal, tangent, rows, p.area);
            }
            finite(&out.left)?;
            Ok(out)
        };
        let mut found = balance(&modes)?;
        let mut iteration = 0;
        while !found.settled() {
            iteration += 1;
            if iteration > MAX_ITERATIONS {
                return Err(EngineError::new(
                    "ENG-E-0007",
                    "Reinforced shell: its internal modes do not balance; use smaller steps.",
                ));
            }
            let right = found.left.map(|v| [v]);
            let change = match solve(found.internal, right) {
                Ok(change) => change,
                Err(_) => solve(steady, right)?,
            };
            let change = change.map(|row| row[0]);
            // The work of the unbalanced force along the correction must fall: where cracks
            // close or open it is cut to where that work vanishes.
            let work = dot(&found.left, &change);
            let start = modes;
            let mut part = 1.0;
            for _ in 0..MAX_CUTS {
                modes = std::array::from_fn(|m| start[m] + part * change[m]);
                found = balance(&modes)?;
                let after = dot(&found.left, &change);
                if after >= -0.5 * work || found.settled() {
                    break;
                }
                part *= (work / (work - after)).clamp(0.1, 0.9);
            }
        }
        let Balance {
            stresses,
            tangents,
            internal,
            ..
        } = found;
        trial[4 * width..].copy_from_slice(&modes);

        let mut force = [0.0; 24];
        let mut stiffness: Matrix = [[0.0; 24]; 24];
        let mut coupling = [[0.0; 24]; 4];
        for (((p, rows), stress), d) in gauss.iter().zip(&rows).zip(&stresses).zip(&tangents) {
            let db: [Vector; 9] = std::array::from_fn(|i| {
                std::array::from_fn(|k| (0..9).map(|j| d[i][j] * rows.nodal[j][k]).sum())
            });
            for i in 0..9 {
                for (a, target) in stiffness.iter_mut().enumerate() {
                    let left = rows.nodal[i][a] * p.area;
                    if left != 0.0 {
                        force[a] += left * stress[i];
                        for (sum, right) in target.iter_mut().zip(&db[i]).take(a + 1) {
                            *sum += left * right;
                        }
                    }
                }
                for (m, line) in coupling.iter_mut().enumerate() {
                    let left = rows.modes[i][m] * p.area;
                    for (sum, right) in line.iter_mut().zip(&db[i]) {
                        *sum += left * right;
                    }
                }
            }
        }
        // Where the concrete softens, the modes keep some of their stiffness at rest.
        let mut follow = solve(internal, coupling);
        for share in [1e-3, 1e-2, 0.1, 1.0, 10.0] {
            if follow.is_ok() {
                break;
            }
            let mut held = internal;
            for (row, steady) in held.iter_mut().zip(&steady) {
                for (v, s) in row.iter_mut().zip(steady) {
                    *v += share * s;
                }
            }
            follow = solve(held, coupling);
        }
        let follow = follow?;
        for i in 0..24 {
            for j in 0..=i {
                let less: Real = (0..4).map(|m| coupling[m][i] * follow[m][j]).sum();
                stiffness[i][j] -= less;
                stiffness[j][i] = stiffness[i][j];
            }
        }
        let force = g.global_vector(&force).to_vec();
        finite(&force)?;
        Ok(ElementResponse {
            internal_force: force,
            tangent: Shell::matrix(&g.global_matrix(&stiffness))?,
            trial_state: trial,
        })
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        self.at_rest.mass(ctx, kind)
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        self.at_rest.self_weight(acceleration)
    }
    /// It has none: displacements are small.
    fn geometric_stiffness(
        &self,
        _ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
    ) -> EResult<Option<DMat>> {
        Ok(None)
    }
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        self.at_rest.load_vector(ctx, load)
    }
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        self.at_rest.recover(ctx, u_e, committed, loads, stations)
    }
}
