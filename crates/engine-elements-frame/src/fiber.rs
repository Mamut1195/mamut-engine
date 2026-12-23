//! Frame bar `frame2d.fiber`: distributed plasticity with a fiber section.
//!
//! The bar starts from equilibrium: its end actions and span loads give N and Mz at every
//! section, and the strains of seven Lobatto sections follow from them. One bar per beam or
//! column is enough, because no shape is assumed for the strains.
//!
//! Where concrete softens, the strain gathers in one section. Its law is stretched so that
//! the shortening that crushes it is always that of `crushing_length`, whatever the length
//! the section stands for.
//!
//! With second order, the axial force acts on the chord rotation and on the deflection from
//! the chord, which comes from the curvatures. Rotations must remain moderate. History is
//! the end actions, the strains, and the history of each section, in that order.
//! Derivation: `provenance/ENG-ELM-010.md`.

use crate::{
    finite, geometry::Geometry, invalid, loads::Loads, recover, span::LocalLoad, unsupported,
    vector, Matrix,
};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, MassKind, MemberLoad, SectionLaw,
    SectionResponse, SectionState,
};
use engine_core::math;
use engine_core::{ContractId, Dof, EResult, EngineError, Real};
use engine_laws::section::FiberSection;
use engine_linalg::DMat;

/// Integrated sections of the bar.
pub const SECTIONS: usize = 7;
/// Sections between the ends.
const INNER: usize = SECTIONS - 2;
/// Two strains per section and the three end actions.
const UNKNOWNS: usize = 2 * SECTIONS + 3;
/// Start of the end actions among the unknowns.
const ACTIONS: usize = 2 * SECTIONS;
/// Error allowed in strains and in forces over the elastic rigidity.
const TOLERANCE: Real = 1e-14;
const ITERATIONS: usize = 100;
const MAX_CUTS: usize = 8;
/// Part of the elastic stiffness that a section keeps in the tangent of the bar once it has
/// lost half: a cracked section without forces, as at a hinge, is not a mechanism.
const LEAST: Real = 1e-8;
/// Parts of the elastic stiffness to add where the bar has none.
const ADDED: [Real; 6] = [0.0, 1e-4, 1e-3, 1e-2, 0.1, 1.0];
type Unknowns = [Real; UNKNOWNS];

/// Integration over a unit length, and the deflection that curvatures cause.
#[derive(Clone)]
struct Rule {
    position: [Real; SECTIONS],
    weight: [Real; SECTIONS],
    /// Coefficients, by power, of the deflection from the chord for a unit curvature at one
    /// of the inner sections and zero at the others. The end sections only turn the chord:
    /// a hinge there does not bend the bar.
    deflection: [[Real; INNER + 2]; INNER],
    /// ∫ w′ w′ of each pair of those deflections.
    slopes: [[Real; INNER]; INNER],
}

impl Rule {
    /// Lobatto points: the ends, the middle, and the roots of P₆′.
    fn new() -> Self {
        let root = math::sqrt(5.0 / 3.0);
        let far = math::sqrt((5.0 + 2.0 * root) / 11.0);
        let near = math::sqrt((5.0 - 2.0 * root) / 11.0);
        let r = 7.0 * math::sqrt(15.0);
        let (a, b, c) = (1.0 / 42.0, (124.0 - r) / 700.0, (124.0 + r) / 700.0);
        let position = [-1.0, -far, -near, 0.0, near, far, 1.0].map(|t| 0.5 * (1.0 + t));
        let mut deflection = [[0.0; INNER + 2]; INNER];
        let inner = &position[1..=INNER];
        for (j, out) in deflection.iter_mut().enumerate() {
            // Lagrange polynomial of the section.
            let mut shape = [0.0; INNER];
            shape[0] = 1.0;
            for (k, &zero) in inner.iter().enumerate() {
                if k != j {
                    for power in (0..INNER).rev() {
                        let below = if power > 0 { shape[power - 1] } else { 0.0 };
                        shape[power] = (below - zero * shape[power]) / (inner[j] - zero);
                    }
                }
            }
            // Integrated twice, and zero at both ends.
            for (power, value) in shape.iter().enumerate() {
                out[power + 2] = value / ((power + 1) * (power + 2)) as Real;
            }
            out[1] = -out[2..].iter().sum::<Real>();
        }
        let slopes = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                // The same order of sums for both halves keeps it exactly symmetric.
                let (a, b) = (&deflection[i.min(j)], &deflection[i.max(j)]);
                let mut sum = 0.0;
                for (p, a) in a.iter().enumerate().skip(1) {
                    for (q, b) in b.iter().enumerate().skip(1) {
                        sum += a * b * ((p * q) as Real / (p + q - 1) as Real);
                    }
                }
                sum
            })
        });
        Self {
            position,
            weight: [a, b, c, 128.0 / 525.0, c, b, a],
            deflection,
            slopes,
        }
    }
}

/// Two-node bar with a [`FiberSection`] and, optionally, second-order effects.
#[derive(Clone)]
pub struct FiberFrame2D {
    /// Section of each point, with its laws over the length the point stands for.
    sections: Vec<FiberSection>,
    rule: Rule,
    length: Real,
    /// Elastic EA, N, and √(EI/EA), m: scales of the internal equations.
    axial: Real,
    radius: Real,
    /// Elastic ES/(EA·r): coupling of a section whose centroid is not on the axis.
    coupling: Real,
    second_order: bool,
    /// kg/m, if the section says it.
    mass_per_length: Option<Real>,
}

/// Resultants of the span loads on the bar with N and Mz zero at end j and Mz zero at i.
struct Span {
    ends: [Real; 6],
    /// `[N, Mz]` at each section.
    sections: [[Real; 2]; SECTIONS],
    /// Mean of N along the bar.
    mean: Real,
    /// Elastic strains that the seven sections miss when a load starts, ends, or acts
    /// between them; scaled like the unknowns.
    missed: [Real; 3],
    /// Equivalent nodal forces.
    equivalent: [Real; 6],
}

/// Bar in internal equilibrium at some displacements.
struct Solved {
    /// Strains `[ε0, κz]` of each section, and N, Mi, Mj without the span loads.
    unknowns: Unknowns,
    responses: Vec<SectionResponse>,
    /// Factorized equations at that point.
    system: Equations,
}

/// Displacements without rigid motion.
struct Basic {
    /// Elongation and rotations of the ends from the chord.
    strain: [Real; 3],
    /// ∂strain/∂u.
    shape: [[Real; 6]; 3],
    /// Rotation of the chord if it counts, and its derivative.
    chord: Real,
    turn: [Real; 6],
}

impl FiberFrame2D {
    /// Bar of `length` meters whose concrete crushes over `crushing_length` meters.
    /// `second_order` adds the moment of the axial force on the deflection: P-Δ and P-δ.
    /// ENG-E-0010 unless both lengths are positive and the section is elastic at rest.
    pub fn new(
        section: FiberSection,
        second_order: bool,
        length: Real,
        crushing_length: Real,
    ) -> EResult<Self> {
        let lengths = [length, crushing_length];
        if lengths.iter().any(|l| !l.is_finite() || *l <= 0.0) {
            return Err(invalid("frame2d.fiber: lengths must be positive."));
        }
        let rest = section.respond(&[0.0; 2], &section.initial_state())?;
        let [axial, coupling, _, bending] = *rest.tangent.values() else {
            return Err(EngineError::new(
                "ENG-E-0012",
                "Section tangent is not 2×2.",
            ));
        };
        let radius = math::sqrt((bending / axial).max(0.0));
        if !(axial > 0.0 && coupling * coupling < axial * bending) {
            return Err(invalid(
                "frame2d.fiber: the section has no initial stiffness.",
            ));
        }
        let rule = Rule::new();
        let over = |w: &Real| section.over_length((crushing_length / (w * length)).max(1.0));
        Ok(Self {
            sections: rule.weight.iter().map(over).collect::<EResult<_>>()?,
            rule,
            length,
            axial,
            radius,
            coupling: coupling / (axial * radius),
            second_order,
            mass_per_length: None,
        })
    }

    /// Same bar with its mass in kg/m, for its own weight. ENG-E-0010 if negative.
    pub fn with_mass_per_length(mut self, mass: Real) -> EResult<Self> {
        if !(mass.is_finite() && mass >= 0.0) {
            return Err(invalid("frame2d.fiber: the mass must be nonnegative."));
        }
        self.mass_per_length = Some(mass);
        Ok(self)
    }

    fn geometry(&self, ctx: &ElementCtx<'_>) -> EResult<Geometry> {
        let g = Geometry::new(ctx)?;
        if (g.length - self.length).abs() > 1e-9 * self.length {
            return Err(invalid("frame2d.fiber: built for another length."));
        }
        Ok(g)
    }

    fn span(&self, g: &Geometry, loads: &[MemberLoad]) -> EResult<Span> {
        let strain = |load: &MemberLoad| matches!(load, MemberLoad::InitialStrain { .. });
        if loads.iter().any(strain) {
            return Err(unsupported("frame2d.fiber: temperature is not supported."));
        }
        let (l, loads) = (self.length, Loads::new(g, loads)?);
        let mut ends = [0.0; 6];
        let far = recover::stations(l, &ends, &loads, &[1.0])?[0].forces_local;
        ends[0] = far[0];
        ends[1] = -far[5] / l;
        ends[4] = far[1] - ends[1];
        let along = recover::stations(l, &ends, &loads, &self.rule.position)?;
        let mut sections = [[0.0; 2]; SECTIONS];
        let mut missed = [0.0; 3];
        let mut add = |at: Real, weight: Real, [n, m]: [Real; 2]| {
            let (n, m) = (n / self.axial, m / (self.axial * self.radius));
            let rest = weight / (1.0 - self.coupling * self.coupling);
            let curvature = rest * (m - self.coupling * n);
            missed[0] += rest * (n - self.coupling * m);
            missed[1] += (at - 1.0) * curvature;
            missed[2] += at * curvature;
        };
        for ((section, station), weight) in sections.iter_mut().zip(along).zip(self.rule.weight) {
            *section = [station.forces_local[0], station.forces_local[5]];
            if !loads.others.is_empty() {
                add(station.position, -weight, *section);
            }
        }
        let mut mean = 0.0;
        if loads.others.is_empty() {
            let terms = sections.iter().zip(self.rule.weight);
            mean = terms.map(|(s, w)| w * s[0]).sum();
        } else {
            // Exact between loads: a cubic moment by a linear shape, three Gauss points.
            let d = math::sqrt(0.6);
            let mut cuts = vec![0.0, 1.0];
            cuts.extend(loads.others.iter().flat_map(LocalLoad::sections));
            cuts.sort_by(Real::total_cmp);
            let mut points = Vec::new();
            for piece in cuts.windows(2) {
                let (middle, half) = (0.5 * (piece[0] + piece[1]), 0.5 * (piece[1] - piece[0]));
                if half > 0.0 {
                    points.push((middle - d * half, half * 5.0 / 9.0));
                    points.push((middle, half * 8.0 / 9.0));
                    points.push((middle + d * half, half * 5.0 / 9.0));
                }
            }
            let at: Vec<Real> = points.iter().map(|p| p.0).collect();
            let stations = recover::stations(l, &ends, &loads, &at)?;
            for (station, (at, weight)) in stations.iter().zip(points) {
                let resultants = [station.forces_local[0], station.forces_local[5]];
                mean += weight * resultants[0];
                add(at, weight, resultants);
            }
        }
        Ok(Span {
            ends,
            sections,
            mean,
            missed,
            equivalent: loads.rigid_in_shear(l)?,
        })
    }

    fn basic(&self, u: &[Real; 6]) -> Basic {
        let l = self.length;
        let turn = [0.0, -1.0 / l, 0.0, 0.0, 1.0 / l, 0.0];
        let rotation = (u[4] - u[1]) / l;
        let chord = if self.second_order { rotation } else { 0.0 };
        let mut shape = [
            [-1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        ];
        for (i, t) in turn.iter().enumerate() {
            shape[0][i] += chord * l * t;
            shape[1][i] -= t;
            shape[2][i] -= t;
        }
        Basic {
            strain: [
                u[3] - u[0] + 0.5 * chord * chord * l,
                u[2] - rotation,
                u[5] - rotation,
            ],
            shape,
            chord,
            turn,
        }
    }

    /// Deflection from the chord at each section, over L, for the scaled curvatures.
    fn deflections(&self, x: &Unknowns) -> [Real; SECTIONS] {
        let scale = self.length / self.radius;
        let mut out = [0.0; SECTIONS];
        for (k, row) in self.rule.slopes.iter().enumerate() {
            let sum: Real = row.iter().enumerate().map(|(j, h)| h * x[2 * j + 3]).sum();
            out[k + 1] = -sum * scale / self.rule.weight[k + 1];
        }
        out
    }

    /// Strains and end actions that satisfy, with x in units of ε0, κz·r, N/EA, and M/(EA·r):
    /// at each section, resistance = equilibrium; along the bar, ∫ strain = `basic`.
    fn solve(&self, basic: &Basic, committed: &[Real], span: &Span) -> EResult<Solved> {
        vector(committed, self.state_len(), "Accepted history")?;
        let accepted: Unknowns = std::array::from_fn(|i| committed[i]);
        let solve = |x, bent| self.solve_from(basic, committed, span, x, bent);
        match solve(accepted, self.second_order) {
            // Far away: first without the moment of the axial force on the deflection.
            Err(_) if self.second_order => solve(solve(accepted, false)?.unknowns, true),
            solved => solved,
        }
    }

    /// [`Self::solve`] from the unknowns `x`. `bent` counts the deflection from the chord.
    fn solve_from(
        &self,
        basic: &Basic,
        committed: &[Real],
        span: &Span,
        mut x: Unknowns,
        bent: bool,
    ) -> EResult<Solved> {
        let equations = |x: &Unknowns| self.equations(basic, committed, span, x, bent);
        let (mut responses, mut system) = equations(&x)?;
        let mut before = system.norm();
        for iteration in 0..ITERATIONS {
            if before <= TOLERANCE {
                for i in 0..ACTIONS {
                    if system.matrix[i][i] < 0.5 {
                        system.matrix[i][i] += LEAST;
                    }
                }
                system.factorize()?;
                return Ok(Solved {
                    unknowns: x,
                    responses,
                    system,
                });
            }
            // Work that the unbalanced forces do on the correction. While they do some, the
            // energy of the bar decreases; past its minimum they oppose the correction. A
            // cracked or crushed section may give no stiffness, or a negative one: then part
            // of the elastic stiffness is added.
            let (mut step, mut first) = ([0.0; UNKNOWNS], 0.0);
            for part in ADDED {
                let mut stiffer = system.clone();
                for i in 0..ACTIONS {
                    stiffer.matrix[i][i] += part;
                }
                let solvable = stiffer.factorize().is_ok();
                if solvable {
                    step = stiffer.solve(stiffer.residual);
                    first = self.work(&system, &step);
                }
                if solvable && (first >= 0.0 || iteration == 0) {
                    break;
                }
            }
            let (from, size) = (x, first.abs());
            let (mut part, mut low, mut high) = (1.0, (0.0, size), None);
            for cut in 0..=MAX_CUTS {
                x = std::array::from_fn(|i| from[i] + part * step[i]);
                (responses, system) = equations(&x)?;
                before = system.norm();
                let work = self.work(&system, &step);
                // The first correction brings the displacements of the ends.
                let enough = work.abs() <= 0.1 * size || (part == 1.0 && work.abs() <= 0.9 * size);
                if iteration == 0 || enough || cut == MAX_CUTS {
                    break;
                }
                if work < 0.0 {
                    high = Some((part, work));
                } else {
                    low = (part, work);
                }
                part = match high {
                    // Zero of the line between both, away from the ends.
                    Some((end, against)) => {
                        low.0 + (end - low.0) * (low.1 / (low.1 - against)).clamp(0.1, 0.9)
                    }
                    // Softening drives the correction as much as at the start.
                    None => 2.0 * part,
                };
            }
            if !before.is_finite() {
                break;
            }
        }
        Err(unbalanced())
    }

    /// Σ weight · residual · step over the strains of the sections.
    fn work(&self, system: &Equations, step: &Unknowns) -> Real {
        let terms = system.residual[..ACTIONS].iter().zip(step);
        let terms = terms.enumerate();
        terms
            .map(|(i, (r, s))| self.rule.weight[i / 2] * r * s)
            .sum()
    }

    fn equations(
        &self,
        basic: &Basic,
        committed: &[Real],
        span: &Span,
        x: &Unknowns,
        bent: bool,
    ) -> EResult<(Vec<SectionResponse>, Equations)> {
        let (ea, r, l) = (self.axial, self.radius, self.length);
        let one = self.sections[0].state_len();
        let mut responses = Vec::with_capacity(SECTIONS);
        let mut matrix = [[0.0; UNKNOWNS]; UNKNOWNS];
        let mut residual = [0.0; UNKNOWNS];
        residual[ACTIONS] = basic.strain[0] / l - span.missed[0];
        residual[ACTIONS + 1] = basic.strain[1] * r / l - span.missed[1];
        residual[ACTIONS + 2] = basic.strain[2] * r / l - span.missed[2];
        let deflections = if bent {
            self.deflections(x)
        } else {
            [0.0; SECTIONS]
        };
        let axial = x[ACTIONS] + span.mean / ea;
        for (k, section) in self.sections.iter().enumerate() {
            let (e, c) = (2 * k, 2 * k + 1);
            let start = UNKNOWNS + k * one;
            let history = &committed[start..start + one];
            let response = section.respond(&[x[e], x[c] / r], history)?;
            let [k00, k01, _, k11] = *response.tangent.values() else {
                return Err(EngineError::new(
                    "ENG-E-0012",
                    "Section tangent is not 2×2.",
                ));
            };
            let (weight, at) = (self.rule.weight[k], self.rule.position[k]);
            // Deflection over the radius: the arm of N in units of M.
            let arm = deflections[k] * l / r;
            let [n, m] = span.sections[k];
            residual[e] = x[ACTIONS] + (n - response.resultants[0]) / ea;
            residual[c] = (at - 1.0) * x[ACTIONS + 1]
                + at * x[ACTIONS + 2]
                + axial * arm
                + (m - response.resultants[1]) / (ea * r);
            matrix[e][e] = k00 / ea;
            matrix[e][c] = k01 / (ea * r);
            matrix[c][e] = matrix[e][c];
            matrix[c][c] = k11 / (ea * r * r);
            for (column, value) in [(0, arm), (1, at - 1.0), (2, at)] {
                matrix[c][ACTIONS + column] = -value;
                matrix[ACTIONS + column][c] = weight * value;
                if column > 0 {
                    residual[ACTIONS + column] -= weight * value * x[c];
                }
            }
            matrix[e][ACTIONS] = -1.0;
            matrix[ACTIONS][e] = weight;
            // ½ ∫ w′² = −½ Σ weight·w·κ, so its derivative is that of the arm.
            residual[ACTIONS] -= weight * (x[e] + 0.5 * arm * x[c]);
            responses.push(response);
        }
        if bent {
            let scale = axial * (l / r) * (l / r);
            for (i, row) in self.rule.slopes.iter().enumerate() {
                for (j, slope) in row.iter().enumerate() {
                    matrix[2 * i + 3][2 * j + 3] += scale * slope / self.rule.weight[i + 1];
                }
            }
        }
        Ok((responses, Equations::new(matrix, residual)))
    }

    /// Local actions on the ends, with the span loads acting.
    fn ends(&self, basic: &Basic, x: &Unknowns, span: &Span) -> [Real; 6] {
        let actions = self.actions(x);
        std::array::from_fn(|i| {
            let internal: Real = basic.shape.iter().zip(actions).map(|(b, s)| b[i] * s).sum();
            internal + span.mean * basic.chord * self.length * basic.turn[i] + span.ends[i]
        })
    }

    /// N, Mi, and Mj in N and N·m.
    fn actions(&self, x: &Unknowns) -> [Real; 3] {
        let moment = self.axial * self.radius;
        [
            x[ACTIONS] * self.axial,
            x[ACTIONS + 1] * moment,
            x[ACTIONS + 2] * moment,
        ]
    }

    /// Local tangent, symmetric.
    fn tangent(&self, basic: &Basic, solved: &Solved, span: &Span) -> EResult<Matrix> {
        let (l, r) = (self.length, self.radius);
        // Columns of ∂(N, Mi, Mj)/∂(elongation, rotations).
        let columns: [[Real; 3]; 3] = std::array::from_fn(|j| {
            let mut unit = [0.0; UNKNOWNS];
            unit[ACTIONS + j] = if j == 0 { 1.0 / l } else { r / l };
            self.actions(&solved.system.solve(unit))
        });
        let axial = self.actions(&solved.unknowns)[0] + span.mean;
        let chord = if self.second_order { axial * l } else { 0.0 };
        let entry = |i: usize, j: usize| {
            let mut sum = chord * basic.turn[i] * basic.turn[j];
            for (a, left) in basic.shape.iter().enumerate() {
                for (b, right) in basic.shape.iter().enumerate() {
                    sum += left[i] * 0.5 * (columns[a][b] + columns[b][a]) * right[j];
                }
            }
            sum
        };
        let out: Matrix =
            std::array::from_fn(|i| std::array::from_fn(|j| entry(i.min(j), i.max(j))));
        for value in out.iter().flatten() {
            finite(*value, "Tangent")?;
        }
        Ok(out)
    }

    /// Derivative of the local internal force along `rate`, at fixed displacements.
    fn rate(&self, basic: &Basic, solved: &Solved, rate: &Span) -> [Real; 6] {
        let (ea, r) = (self.axial, self.radius);
        let deflections = if self.second_order {
            self.deflections(&solved.unknowns)
        } else {
            [0.0; SECTIONS]
        };
        let mut change = [0.0; UNKNOWNS];
        for (k, [n, m]) in rate.sections.into_iter().enumerate() {
            change[2 * k] = n / ea;
            change[2 * k + 1] = (m + rate.mean * deflections[k] * self.length) / (ea * r);
        }
        for (value, missed) in change[ACTIONS..].iter_mut().zip(rate.missed) {
            *value = -missed;
        }
        let ends = self.ends(basic, &solved.system.solve(change), rate);
        std::array::from_fn(|i| ends[i] + rate.equivalent[i])
    }

    /// Moment of the axial force on the deflection between end i and `at`.
    fn axial_moment(&self, basic: &Basic, x: &Unknowns, span: &Span, at: Real) -> Real {
        if !self.second_order {
            return 0.0;
        }
        let mut deflection = basic.chord * at * self.length;
        for (j, shape) in self.rule.deflection.iter().enumerate() {
            let unit = shape.iter().rev().fold(0.0, |sum, c| sum * at + c);
            deflection += unit * x[2 * j + 3] / self.radius * self.length * self.length;
        }
        (self.actions(x)[0] + span.mean) * deflection
    }
}

fn unbalanced() -> EngineError {
    EngineError::new(
        "ENG-E-0007",
        "frame2d.fiber: the sections do not balance the actions of the bar.",
    )
}

/// Linearized equations of the bar. Partial pivoting; the unknowns are already scaled.
#[derive(Clone)]
struct Equations {
    matrix: [[Real; UNKNOWNS]; UNKNOWNS],
    residual: Unknowns,
    order: [usize; UNKNOWNS],
}

impl Equations {
    fn new(matrix: [[Real; UNKNOWNS]; UNKNOWNS], residual: Unknowns) -> Self {
        Self {
            matrix,
            residual,
            order: std::array::from_fn(|i| i),
        }
    }

    fn norm(&self) -> Real {
        math::sqrt(self.residual.iter().map(|v| v * v).sum())
    }

    fn factorize(&mut self) -> EResult<()> {
        for k in 0..UNKNOWNS {
            let mut pivot = k;
            for row in k + 1..UNKNOWNS {
                if self.matrix[row][k].abs() > self.matrix[pivot][k].abs() {
                    pivot = row;
                }
            }
            self.matrix.swap(k, pivot);
            self.order.swap(k, pivot);
            let upper = self.matrix[k];
            if !upper[k].is_finite() || upper[k].abs() < 1e-14 {
                return Err(unbalanced());
            }
            for row in &mut self.matrix[k + 1..] {
                let factor = row[k] / upper[k];
                row[k] = factor;
                if factor != 0.0 {
                    for (value, u) in row[k + 1..].iter_mut().zip(&upper[k + 1..]) {
                        *value -= factor * u;
                    }
                }
            }
        }
        Ok(())
    }

    fn solve(&self, right: Unknowns) -> Unknowns {
        let mut x: Unknowns = std::array::from_fn(|i| right[self.order[i]]);
        for i in 0..UNKNOWNS {
            for j in 0..i {
                x[i] -= self.matrix[i][j] * x[j];
            }
        }
        for i in (0..UNKNOWNS).rev() {
            for j in i + 1..UNKNOWNS {
                x[i] -= self.matrix[i][j] * x[j];
            }
            x[i] /= self.matrix[i][i];
        }
        x
    }
}

impl Element for FiberFrame2D {
    fn kind(&self) -> &'static str {
        "frame2d.fiber"
    }

    fn contract(&self) -> ContractId {
        ContractId::new("element", 1, 0)
    }

    fn n_nodes(&self) -> usize {
        2
    }

    fn dofs_per_node(&self) -> &'static [Dof] {
        &[Dof::Ux, Dof::Uy, Dof::Rz]
    }

    fn state_len(&self) -> usize {
        UNKNOWNS + SECTIONS * self.sections[0].state_len()
    }

    fn initial_state(&self) -> Vec<Real> {
        let mut state = vec![0.0; UNKNOWNS];
        for section in &self.sections {
            state.extend(section.initial_state());
        }
        state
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
        let g = self.geometry(ctx)?;
        let basic = self.basic(&g.local_vector(u_e)?);
        let span = self.span(&g, loads)?;
        let solved = self.solve(&basic, committed, &span)?;
        let mut force = self.ends(&basic, &solved.unknowns, &span);
        for (value, equivalent) in force.iter_mut().zip(span.equivalent) {
            *value = finite(*value + equivalent, "Internal force")?;
        }
        let tangent = self.tangent(&basic, &solved, &span)?;
        let rate = if rate.is_empty() {
            [0.0; 6]
        } else {
            g.global_vector(&self.rate(&basic, &solved, &self.span(&g, rate)?))?
        };
        let mut trial_state = Vec::with_capacity(self.state_len());
        trial_state.extend_from_slice(&solved.unknowns);
        for section in &solved.responses {
            trial_state.extend_from_slice(&section.trial_state);
        }
        let response = ElementResponse {
            internal_force: g.global_vector(&force)?.to_vec(),
            tangent: g.global_matrix(&tangent)?,
            trial_state,
        };
        Ok((response, rate.to_vec()))
    }

    fn mass(&self, ctx: &ElementCtx<'_>, _kind: MassKind) -> EResult<Option<DMat>> {
        self.geometry(ctx).map(|_| None)
    }

    fn self_weight(&self, acceleration: [Real; 3]) -> EResult<MemberLoad> {
        let Some(mass) = self.mass_per_length else {
            return Err(unsupported(
                "frame2d.fiber: its section needs a density to weigh it.",
            ));
        };
        if acceleration[2] != 0.0 {
            return Err(unsupported("Self-weight is outside the XY plane."));
        }
        let force_per_length = acceleration.map(|g| mass * g);
        crate::vector(&force_per_length, 3, "Self-weight (N/m)")?;
        Ok(MemberLoad::Uniform {
            force_per_length,
            moment_per_length: [0.0; 3],
        })
    }

    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
    ) -> EResult<Option<DMat>> {
        self.geometry(ctx).map(|_| None)
    }

    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        let g = self.geometry(ctx)?;
        let span = self.span(&g, std::slice::from_ref(load))?;
        Ok(g.global_vector(&span.equivalent)?.to_vec())
    }

    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        let g = self.geometry(ctx)?;
        let basic = self.basic(&g.local_vector(u_e)?);
        let span = self.span(&g, loads)?;
        let x = self.solve(&basic, committed, &span)?.unknowns;
        let ends = self.ends(&basic, &x, &span);
        let mut out = recover::stations(self.length, &ends, &Loads::new(&g, loads)?, stations)?;
        for station in &mut out {
            station.forces_local[5] += self.axial_moment(&basic, &x, &span, station.position);
        }
        Ok(ElementOutput {
            end_forces_local: ends.to_vec(),
            stations: out,
        })
    }

    fn section_states(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<SectionState>> {
        let g = self.geometry(ctx)?;
        let basic = self.basic(&g.local_vector(u_e)?);
        let solved = self.solve(&basic, committed, &self.span(&g, loads)?)?;
        let state = |k: usize| {
            let x = &solved.unknowns;
            let (axial_strain, curvature) = (x[2 * k], x[2 * k + 1] / self.radius);
            let resultants = &solved.responses[k].resultants;
            SectionState {
                position: self.rule.position[k],
                axial_strain,
                curvature,
                axial_force: resultants[0],
                moment: resultants[1],
                strains: self.sections[k].strain_range(axial_strain, curvature),
            }
        };
        Ok((0..SECTIONS).map(state).collect())
    }
}
