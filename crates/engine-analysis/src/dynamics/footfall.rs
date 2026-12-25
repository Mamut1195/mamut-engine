//! `footfall.modal`: vibration of floors, footbridges, and stairs by people.
//!
//! One person or a group is a load case, the weight where they are, times a sum of
//! harmonics of the pace: `Σ_h a_h cos(2π h f t + θ_h)`. The coefficients `a_h` and any
//! factor for a group are given by the caller, from the guide that applies.
//!
//! For each pace [`Footfall`] gives:
//!
//! - the steady vibration, which the floor reaches after many steps in the same place, and
//! - if asked, the one from rest during the time that the walk lasts, which is less than the
//!   steady one near a resonance with little damping, and can be more far from it.
//!
//! Floors with high frequencies answer to each step as to a blow: that is
//! [`Footfall::impulse`]. Only the modes requested move, so request those up to well above
//! the last harmonic.

use super::comfort::running_rms;
use super::complex::Complex;
use super::damping::ModalDamping;
use super::excitation::{forces, Excitation};
use super::history::node_dofs;
use super::invalid;
use super::modes::{ModeOptions, Modes};
use super::random::FrequencyTable;
use crate::finite;
use crate::oscillator::Propagator;
use crate::patterns::resultant;
use crate::superposition::accumulate;
use engine_assembly::LinearSystem;
use engine_contracts::CaseRef;
use engine_core::math;
use engine_core::{EResult, NodeId, Real};
use engine_linalg::LinAlgBackend;
use std::f64::consts::TAU;

/// Points in the shortest cycle, of the load or of the modes, when looking for a peak: it can
/// miss 0.3 %.
const POINTS_PER_CYCLE: Real = 40.0;
const MAX_POINTS: Real = 1e6;

/// Harmonic of the force of a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepHarmonic {
    /// Number of cycles per step: 1, 2, 3…; a half is the one of a pair of steps.
    pub multiple: Real,
    /// Amplitude over the weight.
    pub coefficient: Real,
    /// Angle ahead, rad.
    pub phase: Real,
}

/// Walk from rest. The harmonics start at once: a phase of −π/2, which makes each one a sine,
/// avoids a blow at t = 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Walk {
    /// Time that it lasts, s.
    pub duration: Real,
    /// Time of the running RMS, s; one second is usual.
    pub window: Real,
}

/// Options without defaults.
#[derive(Clone, Debug)]
pub struct FootfallOptions {
    /// Modes that respond.
    pub modes: ModeOptions,
    /// Damping of each one, positive.
    pub damping: ModalDamping,
    /// Weight of the person or group where they walk, as a load case.
    pub weight: CaseRef,
    /// Factor of the weight, such as the one of a group.
    pub scale: Real,
    /// Harmonics of the force.
    pub harmonics: Vec<StepHarmonic>,
    /// Vibration from rest besides the steady one.
    pub walk: Option<Walk>,
}

/// Acceleration of a node at one pace, by component `[Ux, Uy, Uz, Rx, Ry, Rz]`, m/s² and
/// rad/s².
#[derive(Clone, Debug, PartialEq)]
pub struct FootfallResponse {
    /// Steps per second, Hz.
    pub pace: Real,
    /// Steady acceleration by harmonic, in their order.
    pub harmonics: Vec<[Complex; 6]>,
    /// RMS of the steady acceleration.
    pub rms: [Real; 6],
    /// Peak of the steady acceleration, with the angles of the harmonics.
    pub peak: [Real; 6],
    /// From rest: peak, and greatest running RMS.
    pub from_rest: Option<[[Real; 6]; 2]>,
}

/// Velocity after one step, by component, m/s and rad/s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImpulseResponse {
    /// Greatest velocity.
    pub peak: [Real; 6],
    /// RMS during the time given.
    pub rms: [Real; 6],
}

/// Modes of a floor and the weight on them, for any number of paces and nodes.
#[derive(Clone, Debug)]
pub struct Footfall {
    eigenvalues: Vec<Real>,
    ratios: Vec<Real>,
    shapes: Vec<Vec<Real>>,
    /// `φᵀ W`, with the scale.
    weights: Vec<Real>,
    /// `φᵀ W/|W|`, for a unit force where the weight is.
    unit: Option<Vec<Real>>,
    harmonics: Vec<StepHarmonic>,
    walk: Option<Walk>,
}

impl Footfall {
    /// Public method identifier.
    pub const KIND: &'static str = "footfall.modal";

    /// Solves the modes.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for invalid options or a mode without damping or stiffness; ENG-E-0003 for
    /// a missing case; ENG-E-0008 for nonfinite values; otherwise those of the modes.
    pub fn new<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        options: &FootfallOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        finite(&[options.scale])?;
        for h in &options.harmonics {
            finite(&[h.multiple, h.coefficient, h.phase])?;
        }
        if options.harmonics.is_empty() || options.harmonics.iter().any(|h| h.multiple <= 0.0) {
            return Err(invalid("a pace needs harmonics with a positive multiple."));
        }
        if let Some(walk) = options.walk {
            finite(&[walk.duration, walk.window])?;
            if walk.window <= 0.0 || walk.duration < walk.window {
                return Err(invalid(
                    "a walk lasts at least the time of its running RMS, which is positive.",
                ));
            }
        }
        let source = [Excitation::Case(options.weight.clone())];
        let force = forces(system, options.modes.mass_kind, &source)?;
        let modes = Modes::solve(system, options.modes, check)?;
        let ratios = options
            .damping
            .ratios(options.modes.count, &modes.eigenvalues)?;
        if ratios.contains(&0.0) {
            return Err(invalid("the steady vibration needs damping in every mode."));
        }
        let projections = modes.project(&force)?;
        let [x, y, z] = resultant(system, &force[0].global)?;
        let size = math::hypot(math::hypot(x, y), z);
        finite(&[size])?;
        let unit = projections.iter().map(|p| p[0] / size);
        Ok(Self {
            ratios,
            unit: (size > 0.0).then(|| unit.collect()),
            weights: projections.iter().map(|p| p[0] * options.scale).collect(),
            eigenvalues: modes.eigenvalues,
            shapes: modes.shapes,
            harmonics: options.harmonics.clone(),
            walk: options.walk,
        })
    }

    /// Frequencies of the modes, Hz, ascending.
    pub fn frequencies(&self) -> Vec<Real> {
        let omegas = self.eigenvalues.iter().map(|v| math::sqrt(*v) / TAU);
        omegas.collect()
    }

    /// Displacement of each mode, by harmonic.
    fn steady(&self, pace: Real) -> Vec<Vec<Complex>> {
        let harmonic = |h: &StepHarmonic| {
            let omega = TAU * pace * h.multiple;
            let load = Complex::polar(h.coefficient, h.phase);
            (0..self.eigenvalues.len())
                .map(|j| {
                    let own = math::sqrt(self.eigenvalues[j]);
                    let stiffness = Complex::new(
                        self.eigenvalues[j] - omega * omega,
                        2.0 * self.ratios[j] * own * omega,
                    );
                    load.scaled(self.weights[j]) * stiffness.inverse()
                })
                .collect()
        };
        self.harmonics.iter().map(harmonic).collect()
    }

    /// Acceleration of a node at each pace, Hz.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for a pace that is not positive or a walk with too many cycles; ENG-E-0003
    /// for a missing node; ENG-E-0008 for nonfinite values.
    pub fn accelerations<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        node: NodeId,
        paces: &[Real],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<FootfallResponse>> {
        finite(paces)?;
        if paces.iter().any(|p| *p <= 0.0) {
            return Err(invalid("a pace must be positive."));
        }
        let dofs = node_dofs(system, node)?;
        let mut result = Vec::with_capacity(paces.len());
        for &pace in paces {
            check()?;
            let modes = self.steady(pace);
            let mut harmonics = vec![[Complex::default(); 6]; self.harmonics.len()];
            for ((slot, modes), h) in harmonics.iter_mut().zip(&modes).zip(&self.harmonics) {
                let omega = TAU * pace * h.multiple;
                for &(index, dof) in &dofs {
                    let parts = modes.iter().zip(&self.shapes);
                    let sum = parts.fold(Complex::default(), |sum, (q, shape)| {
                        sum + q.scaled(shape[index])
                    });
                    slot[dof] = sum.scaled(-omega * omega);
                    finite(&[slot[dof].re, slot[dof].im])?;
                }
            }
            let mut rms = [0.0; 6];
            let mut peak = [0.0; 6];
            for &(_, dof) in &dofs {
                let squares = harmonics.iter().map(|h| h[dof].amplitude());
                rms[dof] = math::sqrt(squares.map(|a| a * a / 2.0).sum());
                peak[dof] = self.steady_peak(harmonics.iter().map(|h| h[dof]).collect())?;
            }
            let from_rest = match self.walk {
                Some(walk) => Some(self.started(pace, walk, &modes, &dofs)?),
                None => None,
            };
            result.push(FootfallResponse {
                pace,
                harmonics,
                rms,
                peak,
                from_rest,
            });
        }
        Ok(result)
    }

    /// Greatest value of a sum of harmonics. If they do not repeat together soon, the sum of
    /// their amplitudes, which it can approach.
    fn steady_peak(&self, amplitudes: Vec<Complex>) -> EResult<Real> {
        let least = |a: Real, b: &StepHarmonic| a.min(b.multiple);
        let greatest = |a: Real, b: &StepHarmonic| a.max(b.multiple);
        let highest = self.harmonics.iter().fold(0.0, greatest);
        let lowest = self.harmonics.iter().fold(Real::INFINITY, least);
        // Cycles of the pace after which all repeat, for multiples of a half or a third.
        let together = |n: Real| {
            let whole = |h: &StepHarmonic| {
                let cycles = h.multiple * n;
                (cycles - cycles.round()).abs() < 1e-9 * cycles.max(1.0)
            };
            self.harmonics.iter().all(whole)
        };
        let found = (1..=12).map(Real::from).find(|n| together(*n));
        let Some(cycles) = found.filter(|n| *n * lowest > 0.0) else {
            return Ok(amplitudes.iter().map(|a| a.amplitude()).sum());
        };
        let points = (cycles * highest * 2.0 * POINTS_PER_CYCLE).ceil();
        if points > MAX_POINTS {
            return Err(invalid("the harmonics are too far apart."));
        }
        let mut peak: Real = 0.0;
        for i in 0..points as usize {
            let turn = TAU * cycles * i as Real / points;
            let parts = amplitudes.iter().zip(&self.harmonics);
            let value: Real = parts
                .map(|(a, h)| {
                    let (sine, cosine) = math::sin_cos(turn * h.multiple);
                    a.re * cosine - a.im * sine
                })
                .sum();
            peak = peak.max(value.abs());
        }
        Ok(peak)
    }

    /// The steady motion plus the free vibration that makes it start from rest.
    fn started(
        &self,
        pace: Real,
        walk: Walk,
        steady: &[Vec<Complex>],
        dofs: &[(usize, usize)],
    ) -> EResult<[[Real; 6]; 2]> {
        let highest = self
            .harmonics
            .iter()
            .fold(0.0, |a: Real, h| a.max(h.multiple));
        let own = math::sqrt(self.eigenvalues.iter().fold(0.0, |a: Real, b| a.max(*b)));
        let fastest = (highest * pace).max(own / TAU);
        let points = (walk.duration * fastest * POINTS_PER_CYCLE).ceil().max(1.0);
        if points > MAX_POINTS {
            return Err(invalid(
                "the walk has too many cycles of the last mode; request fewer modes or a shorter walk.",
            ));
        }
        let step = walk.duration / points;
        let count = points as usize + 1;
        let omegas: Vec<_> = self
            .harmonics
            .iter()
            .map(|h| TAU * pace * h.multiple)
            .collect();
        // cos and sin of each harmonic in time, shared by the modes.
        let waves: Vec<Vec<Real>> = omegas
            .iter()
            .flat_map(|omega| {
                let turn = |i: usize| math::sin_cos(omega * step * i as Real);
                let cosines = (0..count).map(|i| turn(i).1).collect();
                [cosines, (0..count).map(|i| turn(i).0).collect()]
            })
            .collect();
        let waves: Vec<_> = waves.iter().map(Vec::as_slice).collect();
        let mut series = Vec::with_capacity(self.shapes.len());
        for (j, &eigenvalue) in self.eigenvalues.iter().enumerate() {
            let zeta = self.ratios[j];
            let across = Propagator::new(eigenvalue, zeta, step);
            let mut state = [0.0; 2];
            let mut parts = Vec::with_capacity(waves.len());
            for (q, omega) in steady.iter().map(|q| q[j]).zip(&omegas) {
                state[0] -= q.re;
                state[1] += omega * q.im;
                let square = omega * omega;
                parts.extend([-square * q.re, square * q.im]);
            }
            let resistance = 2.0 * zeta * math::sqrt(eigenvalue);
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                values.push(-resistance * state[1] - eigenvalue * state[0]);
                state = across.advance(state, [0.0; 2], 0.0);
            }
            accumulate(&mut values, 0, &parts, &waves);
            series.push(values);
        }
        let series: Vec<_> = series.iter().map(Vec::as_slice).collect();
        let mut result = [[0.0; 6]; 2];
        for &(index, dof) in dofs {
            let shape: Vec<_> = self.shapes.iter().map(|s| s[index]).collect();
            let mut values = vec![0.0; count];
            accumulate(&mut values, 0, &shape, &series);
            finite(&values)?;
            result[0][dof] = super::peak(values.iter().copied());
            let running = running_rms(&values, step, walk.window)?;
            result[1][dof] = super::peak(running);
        }
        Ok(result)
    }

    /// Velocity of a node after one step taken as a blow.
    ///
    /// `impulses` gives the effective impulse, N·s, for the natural frequency of each mode;
    /// guides give it for a pace. The blow acts where the weight is, along it, and does not
    /// depend on its size or its scale. Modes outside the table do not move. `duration` is the
    /// time between steps, s.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for a duration that is not positive or has too many cycles; ENG-E-0003 for
    /// a missing node; ENG-E-0008 for nonfinite values.
    pub fn impulse<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        node: NodeId,
        impulses: &FrequencyTable,
        duration: Real,
    ) -> EResult<ImpulseResponse> {
        finite(&[duration])?;
        if duration <= 0.0 {
            return Err(invalid("the time between steps must be positive."));
        }
        let Some(unit) = &self.unit else {
            return Err(invalid("a blow needs a weight with a resultant force."));
        };
        let own: Vec<_> = self.frequencies();
        let active = (0..own.len()).filter(|&j| impulses.at(own[j]) != 0.0);
        let active: Vec<_> = active.collect();
        let fastest = active.iter().fold(0.0, |a: Real, &j| a.max(own[j]));
        let points = (duration * fastest * POINTS_PER_CYCLE).ceil().max(1.0);
        if points > MAX_POINTS {
            return Err(invalid("the time between steps has too many cycles."));
        }
        let (step, count) = (duration / points, points as usize + 1);
        let series: Vec<Vec<Real>> = active
            .iter()
            .map(|&j| {
                let across = Propagator::new(self.eigenvalues[j], self.ratios[j], step);
                let mut state = [0.0, unit[j] * impulses.at(own[j])];
                let mut velocities = Vec::with_capacity(count);
                for _ in 0..count {
                    velocities.push(state[1]);
                    state = across.advance(state, [0.0; 2], 0.0);
                }
                velocities
            })
            .collect();
        let series: Vec<_> = series.iter().map(Vec::as_slice).collect();
        let mut result = ImpulseResponse {
            peak: [0.0; 6],
            rms: [0.0; 6],
        };
        for (index, dof) in node_dofs(system, node)? {
            let shape: Vec<_> = active.iter().map(|&j| self.shapes[j][index]).collect();
            let mut values = vec![0.0; count];
            accumulate(&mut values, 0, &shape, &series);
            finite(&values)?;
            result.peak[dof] = super::peak(values.iter().copied());
            result.rms[dof] = super::comfort::rms(&values)?;
        }
        Ok(result)
    }
}
