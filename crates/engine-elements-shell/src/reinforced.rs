//! `shell.quad_reinforced`: wall or slab of concrete that cracks and crushes, with layers of
//! bars that yield.
//!
//! It has the displacements of [`Shell`]: the same membrane, bending, and incompatible modes.
//! The thickness is divided in strips, each with its plane stress, so axial force, in-plane
//! shear, and both moments act together. Bars are smeared layers with stress only along their
//! direction, perfectly bonded. Transverse shear and the tie of the normal rotation stay
//! elastic: it does not see punching or the shear failure of a slab.
//!
//! [`ReinforcedShell::with_second_order`] adds the work of the membrane forces on the slopes,
//! as [`crate::second_order`] tells.
//!
//! Derivation in `provenance/ENG-ELM-018.md`.
use crate::geometry::GAUSS;
use crate::loads::strain_of;
use crate::quad::{Point, PointSection, Quad};
use crate::second_order::balanced;
use crate::section::{AreaMass, FreeStrain, Section, Stiffness};
use crate::{finite, invalid, Shell};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad, SurfacePoint,
    UniaxialLaw,
};
use engine_core::math;
use engine_core::{ContractId, Dof, EResult, Real};
use engine_laws::plane::{CrackedConcrete, CrackedConcreteParams, PlaneResponse};
use engine_linalg::DMat;
use std::sync::Arc;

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
    second_order: bool,
}

/// The section, with the concrete for the size of one element.
struct Own<'a> {
    section: &'a ReinforcedSection,
    concrete: CrackedConcrete,
}

impl PointSection for Own<'_> {
    fn state_len(&self) -> usize {
        self.section.state_len()
    }
    fn respond(
        &self,
        strain: &[Real; 6],
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<Point> {
        self.section
            .respond(&self.concrete, strain, committed, trial)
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
        Ok(Self {
            section,
            at_rest,
            second_order: false,
        })
    }

    /// Counts the work of the membrane forces on the slopes: P-Delta with moderate rotations.
    #[must_use]
    pub fn with_second_order(mut self) -> Self {
        self.second_order = true;
        self
    }

    /// The same shell without cracks or yielding, for its mass and its loads.
    pub fn at_rest(&self) -> &Shell {
        &self.at_rest
    }

    /// The element at its nodes.
    fn quad(&self, ctx: &ElementCtx<'_>, free: Option<FreeStrain>) -> EResult<Quad<'_, Own<'_>>> {
        let g = self.at_rest.geometry(ctx)?;
        let area: Real = g.gauss().iter().map(|p| p.area).sum();
        let concrete = CrackedConcrete::new(
            self.section.concrete,
            self.section.crushing_length,
            math::sqrt(area),
        )?;
        let section = Own {
            section: &self.section,
            concrete,
        };
        let moduli = &self.at_rest.section.moduli;
        Ok(Quad::new(g, section, moduli, self.second_order).with_free(free))
    }

    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]` at the center and the corners, as
    /// `SurfaceElement::recover_surface`, for the accepted history and with `loads` acting.
    pub fn recover_state(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<SurfacePoint>> {
        self.quad(ctx, strain_of(loads)?)?.recover(u_e, committed)
    }

    /// Strains now, among the points of the element and its strips, without the free one of
    /// `loads`: those that make stress.
    pub fn strains(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Strains> {
        let quad = self.quad(ctx, strain_of(loads)?)?;
        let points = quad.stressed_strains(u_e, committed)?;
        let none = [Real::INFINITY, Real::NEG_INFINITY];
        let mut out = Strains {
            concrete: none,
            bars: vec![none; self.section.bars.len()],
        };
        let widen = |range: &mut [Real; 2], low: Real, high: Real| {
            *range = [range[0].min(low), range[1].max(high)];
        };
        for strain in points {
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
        let (mut tangent, mut steady) = ([[0.0; 6]; 6], [[0.0; 6]; 6]);
        let at = |z: Real| -> [Real; 3] { std::array::from_fn(|i| strain[i] + z * strain[3 + i]) };
        let mut add = |z: Real, area: Real, layer: PlaneResponse| {
            for i in 0..3 {
                force[i] += area * layer.stress[i];
                force[3 + i] += area * z * layer.stress[i];
                for (sum, slope) in [(&mut tangent, &layer.tangent), (&mut steady, &layer.steady)] {
                    for j in 0..3 {
                        let k = area * slope[i][j];
                        sum[i][j] += k;
                        sum[i][3 + j] += z * k;
                        sum[3 + i][j] += z * k;
                        sum[3 + i][3 + j] += z * z * k;
                    }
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
            add(z, part, concrete.respond(at(z), history, trial)?);
        }
        for bar in &self.bars {
            let row = bar.row();
            let (history, rest) = bars.split_at(bar.law.state_len());
            let (trial, rest_trial) = std::mem::take(&mut new_bars).split_at_mut(history.len());
            (bars, new_bars) = (rest, rest_trial);
            let along: Real = at(bar.z).iter().zip(row).map(|(e, r)| e * r).sum();
            let [stress, slope] = bar.law.respond_into(along, history, trial)?;
            let turned = |slope: Real| row.map(|a| row.map(|b| slope * a * b));
            let steady = if slope < 0.0 {
                (stress / along).max(0.0)
            } else {
                slope
            };
            let layer = PlaneResponse {
                stress: row.map(|a| stress * a),
                tangent: turned(slope),
                steady: turned(steady),
            };
            add(bar.z, bar.area, layer);
        }
        Ok(Point {
            force,
            tangent,
            steady,
        })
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
        self.quad(ctx, None)?.respond(u_e, committed)
    }
    fn respond_loaded(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        rate: &[MemberLoad],
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        let (free, rate) = (strain_of(loads)?, strain_of(rate)?);
        let quad = self.quad(ctx, free)?;
        let found = quad.respond_along(u_e, committed, rate.as_ref())?;
        balanced(&self.at_rest, ctx, found, free, rate)
    }
    fn softens(&self) -> bool {
        true
    }
    /// The concrete and the bars that soften follow the line to their origin.
    fn steady_tangent(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        trial: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Option<DMat>> {
        let quad = self.quad(ctx, strain_of(loads)?)?;
        quad.steady_tangent(u_e, committed, trial).map(Some)
    }
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>> {
        self.at_rest.mass(ctx, kind)
    }
    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        self.at_rest.self_weight(acceleration)
    }
    /// With second order it is part of the tangent; otherwise displacements are small.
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
