//! From the curve of a pushover to one degree of freedom, and the displacement that an
//! earthquake asks of it: `pushover.performance`.
//!
//! With the pattern `F = M φ`, and `φ = 1` at the control displacement, a structure that keeps
//! that shape moves as one mass: `m* = φᵀ M r`, `Γ = m*/(φᵀ M φ)`, `d* = d/Γ`, and `F* = V/Γ`,
//! with V the resultant of the pattern along r. A bilinear curve with the same energy gives its
//! period and its strength, and a [`DemandRule`] the displacement. Nothing here is of a code:
//! the spectrum and the coefficients come from the caller.
//!
//! It serves structures that move mostly with one shape. It does not see higher modes, the
//! duration of the earthquake, or the loss of strength of repeated cycles.
//! Derivation in `provenance/ENG-ANL-016.md`.

use crate::spectrum::TabulatedSpectrum;
use crate::{finite, patterns::multiply};
use engine_assembly::LinearSystem;
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::{DofIndex, EResult, EngineError, Real};
use engine_linalg::{DMat, LinAlgBackend, SparseMatrix, SymMatrix, Triplet};
use std::f64::consts::TAU;

/// Iterations of the displacement over which the curve is fitted.
const MAX_ITERATIONS: usize = 200;
/// Relative change of that displacement that ends them.
const TOLERANCE: Real = 1e-10;

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

/// Structure that moves with one shape.
#[derive(Clone, Debug, PartialEq)]
pub struct EquivalentOscillator {
    /// `m* = φᵀ M r`, kg.
    pub mass: Real,
    /// `Γ = m*/(φᵀ M φ)`.
    pub participation: Real,
    /// Resultant of the pattern along the direction for a factor of 1, N.
    pub unit_force: Real,
}

impl EquivalentOscillator {
    /// For a lateral `pattern`, by global index, along `direction`; `control` is the
    /// displacement of the curve, a sum with weights.
    ///
    /// ENG-E-0010 for a force on a displacement without mass, a pattern that does not move
    /// the control displacement, or a shape against the direction.
    pub fn new<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        kind: MassKind,
        pattern: &[Real],
        direction: [Real; 3],
        control: &[(DofIndex, Real)],
    ) -> EResult<Self> {
        let mut rigid = engine_loads::mass::rigid_translation(system.dof_map(), direction)?;
        for (value, held) in rigid
            .iter_mut()
            .zip(system.constraints().prescribed_values())
        {
            if held.is_some() {
                *value = 0.0;
            }
        }
        let unit_force: Real = pattern.iter().zip(&rigid).map(|(f, r)| f * r).sum();
        let force = system.constraints().project_force(pattern)?;
        let moved = multiply(system.global_mass(kind), &rigid)?;
        let moved = system.constraints().project_force(&moved)?;
        let n = force.len();
        let mut reduced = SymMatrix::from_lower(SparseMatrix::from_triplets(n, n, &[])?)?;
        engine_contracts::SystemView::mass(system, kind, &mut reduced)?;
        let lower = reduced
            .lower()
            .ok_or_else(|| EngineError::new("ENG-E-0012", "The reduced mass is not sparse."))?;
        let mut entries = Vec::new();
        let mut massive = vec![false; n];
        for row in 0..n {
            for at in lower.row_offsets()[row]..lower.row_offsets()[row + 1] {
                let (col, value) = (lower.column_indices()[at], lower.values()[at]);
                if value != 0.0 {
                    (massive[row], massive[col]) = (true, true);
                    entries.push(Triplet { row, col, value });
                }
            }
        }
        let most = force.iter().fold(0.0, |m: Real, f| m.max(f.abs()));
        for (row, known) in massive.iter().enumerate() {
            if !known {
                if force[row].abs() > 1e-9 * most {
                    return Err(invalid(
                        "Equivalent oscillator: the lateral pattern has a force on a displacement without mass; put the mass where the pattern acts.",
                    ));
                }
                entries.push(Triplet {
                    row,
                    col: row,
                    value: 1.0,
                });
            }
        }
        let mass = SymMatrix::from_lower(SparseMatrix::from_triplets(n, n, &entries)?)?;
        let factor = system.factorize_reduced(&mass)?;
        let shape = factor.solve(&DMat::new(n, 1, force.clone())?)?;
        let shape = shape.values();
        let mut at = 0.0;
        for (dof, weight) in control {
            let row = system.constraints().free_transformation_row(*dof)?;
            at += weight
                * row
                    .iter()
                    .map(|(i, a)| a * shape[i.0 as usize])
                    .sum::<Real>();
        }
        // φ = shape/at, so M φ = force/at.
        let own: Real = shape.iter().zip(&force).map(|(s, f)| s * f).sum::<Real>() / (at * at);
        let along: Real = shape.iter().zip(&moved).map(|(s, m)| s * m).sum::<Real>() / at;
        let found = Self {
            mass: along.abs(),
            participation: along.abs() / own,
            unit_force: unit_force.abs(),
        };
        finite(&[found.mass, found.participation, found.unit_force])
            .ok()
            .filter(|()| found.mass > 0.0 && found.participation > 0.0 && found.unit_force > 0.0)
            .ok_or_else(|| {
                invalid(
                    "Equivalent oscillator: the lateral pattern must push the masses along the direction and move the control displacement.",
                )
            })?;
        Ok(found)
    }
}

/// How the curve becomes two straight lines with the same energy below them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BilinearFit {
    /// Horizontal after yielding, at the greatest force up to the displacement of the fit.
    Plastic,
    /// The first line crosses the curve at `secant` times the yield force, and the second
    /// one ends on the curve.
    Hardening {
        /// Above 0 and up to 1.
        secant: Real,
    },
}

/// Bilinear curve of the oscillator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bilinear {
    /// Yield displacement d*, m.
    pub displacement: Real,
    /// Yield force F*, N.
    pub force: Real,
    /// Slope after yielding over the one before.
    pub hardening: Real,
}

impl BilinearFit {
    /// Fits points `[displacement, force]` from the origin, in increasing order, up to `end`.
    ///
    /// ENG-E-0010 for fewer than two points, or a curve without force or so much softer than
    /// at its end that no line has its energy.
    pub fn fit(&self, curve: &[[Real; 2]], end: Real) -> EResult<Bilinear> {
        finite(curve.as_flattened())?;
        if curve.len() < 2 || end <= 0.0 || curve.windows(2).any(|p| p[1][0] <= p[0][0]) {
            return Err(invalid(
                "Bilinear curve: it needs two points or more with increasing displacements.",
            ));
        }
        let last = force_at(curve, end);
        let mut part: Vec<_> = curve.iter().copied().filter(|p| p[0] < end).collect();
        part.push([end, last]);
        let energy: Real = part
            .windows(2)
            .map(|p| 0.5 * (p[1][0] - p[0][0]) * (p[0][1] + p[1][1]))
            .sum();
        let most = part.iter().fold(0.0, |m: Real, p| m.max(p[1]));
        let none = || invalid("Bilinear curve: no pair of lines has the energy of the curve.");
        if most <= 0.0 || energy <= 0.0 {
            return Err(none());
        }
        match *self {
            Self::Plastic => {
                let displacement = 2.0 * (end - energy / most);
                if displacement <= 0.0 {
                    return Err(none());
                }
                Ok(Bilinear {
                    displacement: displacement.min(end),
                    force: most,
                    hardening: 0.0,
                })
            }
            Self::Hardening { secant } => {
                if !(secant > 0.0 && secant <= 1.0) {
                    return Err(invalid("Bilinear curve: secant goes from above 0 to 1."));
                }
                let stiffness = |force: Real| {
                    let level = secant * force;
                    let crossed = part.windows(2).find(|p| p[1][1] >= level);
                    crossed.map(|p| {
                        let rise = (level - p[0][1]) / (p[1][1] - p[0][1]);
                        level / (p[0][0] + rise * (p[1][0] - p[0][0]))
                    })
                };
                let excess = |force: Real| {
                    let yielded = stiffness(force).map_or(0.0, |k| force / k).min(end);
                    0.5 * (force * yielded + (force + last) * (end - yielded)) - energy
                };
                // The greatest yield force whose lines do not have more energy.
                let (mut low, mut high) = (1e-6 * most, most);
                if excess(low) > 0.0 {
                    return Err(none());
                }
                if excess(high) > 1e-12 * energy {
                    for _ in 0..200 {
                        let middle = 0.5 * (low + high);
                        if excess(middle) > 0.0 {
                            high = middle;
                        } else {
                            low = middle;
                        }
                    }
                } else {
                    low = high;
                }
                let first = stiffness(low).ok_or_else(none)?;
                let displacement = (low / first).min(end);
                let rest = end - displacement;
                Ok(Bilinear {
                    displacement,
                    force: low,
                    hardening: if rest > 1e-9 * end {
                        (last - low) / rest / first
                    } else {
                        0.0
                    },
                })
            }
        }
    }
}

/// Displacement of the inelastic oscillator from that of an elastic one with its period.
#[derive(Clone, Debug, PartialEq)]
pub enum DemandRule {
    /// N2 of Fajfar: equal displacements from `corner_period` on; below it, with R the elastic
    /// force over the yield one, `[1 + (R − 1) Tc/T]/R` times, at least once.
    N2 {
        /// End of the constant acceleration of the spectrum, s.
        corner_period: Real,
    },
    /// Coefficients of the caller for each period and each R, straight between them and
    /// constant beyond.
    Coefficients {
        /// Increasing periods, s.
        periods: Vec<Real>,
        /// Increasing R.
        strengths: Vec<Real>,
        /// One row per period, with one coefficient per R.
        values: Vec<Vec<Real>>,
    },
}

impl DemandRule {
    fn validate(&self) -> EResult<()> {
        match self {
            Self::N2 { corner_period } => {
                finite(&[*corner_period])?;
                if *corner_period <= 0.0 {
                    return Err(invalid("N2: corner_period must be positive."));
                }
            }
            Self::Coefficients {
                periods,
                strengths,
                values,
            } => {
                let grows = |v: &[Real]| !v.is_empty() && v.windows(2).all(|p| p[0] < p[1]);
                for row in values.iter().chain([periods, strengths]) {
                    finite(row)?;
                }
                if !grows(periods)
                    || !grows(strengths)
                    || values.len() != periods.len()
                    || values.iter().any(|row| row.len() != strengths.len())
                    || values.iter().flatten().any(|c| *c <= 0.0)
                {
                    return Err(invalid(
                        "Coefficients: periods and strengths must increase, and values need one row per period with one positive coefficient per strength.",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Inelastic displacement over the elastic one.
    fn ratio(&self, period: Real, strength: Real) -> Real {
        match self {
            Self::N2 { corner_period } => {
                if strength <= 1.0 || period >= *corner_period {
                    1.0
                } else {
                    ((1.0 + (strength - 1.0) * corner_period / period) / strength).max(1.0)
                }
            }
            Self::Coefficients {
                periods,
                strengths,
                values,
            } => {
                let place = |list: &[Real], x: Real| {
                    let next = list.partition_point(|v| *v <= x);
                    if next == 0 || next == list.len() {
                        let at = next.saturating_sub(1);
                        return (at, at, 0.0);
                    }
                    let part = (x - list[next - 1]) / (list[next] - list[next - 1]);
                    (next - 1, next, part)
                };
                let (a, b, along) = place(periods, period);
                let (i, j, across) = place(strengths, strength);
                let row = |k: usize| values[k][i] * (1.0 - across) + values[k][j] * across;
                row(a) * (1.0 - along) + row(b) * along
            }
        }
    }
}

/// What the performance point needs besides the curve.
#[derive(Clone, Debug)]
pub struct Demand {
    /// Elastic spectrum with the damping of the structure.
    pub spectrum: TabulatedSpectrum,
    /// From the elastic displacement to the inelastic one.
    pub rule: DemandRule,
    /// How the curve is made bilinear.
    pub fit: BilinearFit,
    /// Fits the curve up to the displacement found, repeating until it does not change;
    /// otherwise, up to the end of the curve.
    pub iterate: bool,
    /// Control displacement over that of the oscillator; by default, Γ.
    pub control_ratio: Option<Real>,
}

/// Displacement that the earthquake asks of the structure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Performance {
    /// The bilinear curve at the point.
    pub bilinear: Bilinear,
    /// `T* = 2π √(m* dy/Fy)`, s.
    pub period: Real,
    /// Elastic spectral acceleration at that period, m/s².
    pub acceleration: Real,
    /// Elastic force over the yield one, R.
    pub strength_ratio: Real,
    /// Displacement of the oscillator, m.
    pub displacement: Real,
    /// It over the yield one.
    pub ductility: Real,
    /// Displacement of the control DOF from the end of gravity, positive as it is pushed, m.
    pub control_displacement: Real,
    /// Resultant of the pattern there, N; at the end of the curve if the point is beyond it.
    pub force: Real,
    /// Whether the curve reaches the point.
    pub within_curve: bool,
}

impl Demand {
    /// Performance point for the curve `[control displacement from gravity, force]`, both
    /// positive as the structure is pushed.
    ///
    /// ENG-E-0010 for invalid data or a curve that cannot be made bilinear; ENG-E-0007 if the
    /// fit does not settle, as when the demand falls where the curve drops.
    pub fn point(
        &self,
        oscillator: &EquivalentOscillator,
        curve: &[[Real; 2]],
    ) -> EResult<Performance> {
        self.rule.validate()?;
        let ratio = self.control_ratio.unwrap_or(oscillator.participation);
        finite(&[ratio])?;
        if ratio <= 0.0 {
            return Err(invalid(
                "Performance point: control_ratio must be positive.",
            ));
        }
        let gamma = oscillator.participation;
        let own: Vec<_> = curve.iter().map(|p| [p[0] / gamma, p[1] / gamma]).collect();
        let last = own.last().map_or(0.0, |p| p[0]);
        let evaluate = |end: Real| -> EResult<Performance> {
            let bilinear = self.fit.fit(&own, end)?;
            let period = TAU * math::sqrt(oscillator.mass * bilinear.displacement / bilinear.force);
            let acceleration = self.spectrum.acceleration(period)?;
            let elastic = acceleration * (period / TAU) * (period / TAU);
            let strength_ratio = acceleration * oscillator.mass / bilinear.force;
            let displacement = elastic * self.rule.ratio(period, strength_ratio);
            let control_displacement = displacement * ratio;
            let reached = curve.last().map_or(0.0, |p| p[0]);
            let found = Performance {
                bilinear,
                period,
                acceleration,
                strength_ratio,
                displacement,
                ductility: displacement / bilinear.displacement,
                control_displacement,
                force: force_at(curve, control_displacement.min(reached)),
                within_curve: control_displacement <= reached,
            };
            finite(&[period, displacement, found.ductility, found.force])?;
            Ok(found)
        };
        let mut end = last;
        let mut found = evaluate(end)?;
        if !self.iterate {
            return Ok(found);
        }
        let first = own.get(1).map_or(last, |p| p[0]);
        let mut weight = 1.0;
        let mut before = 0.0;
        for _ in 0..MAX_ITERATIONS {
            let next = found.displacement.clamp(first.min(last), last);
            let change = next - end;
            if change.abs() <= TOLERANCE * last {
                return Ok(found);
            }
            // Halves the correction when it comes back.
            if change * before < 0.0 {
                weight *= 0.5;
            }
            before = change;
            end += weight * change;
            found = evaluate(end)?;
        }
        Err(EngineError::new(
            "ENG-E-0007",
            "Performance point: the bilinear curve does not settle; fit it to the whole curve instead, or push with smaller steps.",
        ))
    }
}

/// Force of the curve at a displacement, straight between its points.
fn force_at(curve: &[[Real; 2]], at: Real) -> Real {
    let next = curve.partition_point(|p| p[0] < at);
    match (next.checked_sub(1).map(|i| curve[i]), curve.get(next)) {
        (Some(a), Some(b)) => a[1] + (b[1] - a[1]) * (at - a[0]) / (b[0] - a[0]),
        (Some(a), None) => a[1],
        (None, first) => first.map_or(0.0, |p| p[1]),
    }
}
