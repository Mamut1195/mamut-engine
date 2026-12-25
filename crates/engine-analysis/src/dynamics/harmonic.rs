//! `harmonic.modal` and `harmonic.direct`: steady vibration under loads that follow a
//! cosine, at one frequency or many.
//!
//! A load `F cos(ωt + θ)` is the real part of `P e^(iωt)`, with `P = F e^(iθ)`, and so is
//! every response: `|U|` is its amplitude and its angle says how far it goes ahead.
//!
//! - By modes, `q = φᵀP / [ω_j² (1 + iη) − ω² + 2iζωω_j]`, and the modes left out follow the
//!   load statically, without damping: they need frequencies well above the load.
//! - [`HarmonicDirect`] solves `[K (1 + iη) + iH + iωC − ω²M] U = P` for all the modes, with
//!   damping anywhere.
//!
//! The viscous damping C resists the velocity. The hysteretic one, η and H, is a loss per
//! cycle that does not depend on the frequency, and exists only in steady vibration.
//!
//! Forces are elastic. What a machine sends to the ground is [`HarmonicResponse::base_force`]
//! plus the [`HarmonicSweep::damper_forces`] of the dampers that reach it.

use super::complex::Complex;
use super::damping::{DampingBlock, ModalDamping, StructuralDamping};
use super::excitation::{distinct, forces, Excitation, Force};
use super::history::{node_dofs, states};
use super::modes::{elastic, Elastic, ModeOptions, Modes};
use super::{harmonic_direct, invalid};
use crate::finite;
use crate::results::CaseResults;
use crate::static_state::StaticState;
use crate::superposition::{accumulate, ModelParts, Responses, Superposition};
use engine_assembly::LinearSystem;
use engine_contracts::{CaseRef, MassKind};
use engine_core::math;
use engine_core::{EResult, MemberId, NodeId, Real};
use engine_linalg::LinAlgBackend;
use std::f64::consts::TAU;

/// Harmonic load. Several can share a source; a force that turns is two of them, a quarter
/// of a cycle apart.
#[derive(Clone, Debug)]
pub struct HarmonicLoad {
    /// What acts.
    pub source: Excitation,
    /// Factor of the source at each frequency. For a ground acceleration, m/s².
    pub amplitudes: Vec<Real>,
    /// Angle ahead of `cos ωt`, rad.
    pub phase: Real,
}

/// Force of an unbalanced rotor at each frequency, `m e ω²`, N, from its unbalance `m e`,
/// kg·m. It is the amplitude of a load case of 1 N.
///
/// # Errors
///
/// ENG-E-0008 for nonfinite values.
pub fn unbalance(mass_eccentricity: Real, frequencies: &[Real]) -> EResult<Vec<Real>> {
    let force = frequencies.iter().map(|f| {
        let omega = TAU * f;
        mass_eccentricity * omega * omega
    });
    let force: Vec<_> = force.collect();
    finite(&force)?;
    Ok(force)
}

/// Options of the solution by modes.
#[derive(Clone, Debug)]
pub struct HarmonicModalOptions {
    /// Modes that respond dynamically.
    pub modes: ModeOptions,
    /// Viscous damping.
    pub damping: ModalDamping,
    /// Hysteretic loss factor η of the whole structure; at resonance it is a ratio ζ = η/2.
    pub loss_factor: Real,
}

/// Options of the direct solution.
#[derive(Clone, Debug)]
pub struct HarmonicDirectOptions {
    /// Mass type.
    pub mass_kind: MassKind,
    /// Viscous damping.
    pub damping: StructuralDamping,
    /// Hysteretic loss factor η of all the stiffness.
    pub loss_factor: Real,
    /// Hysteretic damping of some elements, besides `loss_factor`.
    pub hysteretic: Vec<DampingBlock>,
}

/// Solution by modes.
pub struct HarmonicModal;

/// Solution of the whole matrices.
pub struct HarmonicDirect;

/// Steady response at each frequency, as a sum of static ones with complex coefficients.
#[derive(Clone, Debug)]
pub struct HarmonicSweep {
    /// Frequencies, Hz, in the order given.
    pub frequencies: Vec<Real>,
    /// Frequencies of the modes, Hz, ascending. Empty in the direct solution.
    pub natural: Vec<Real>,
    /// Force of each localized damper at each frequency, N, positive in tension. Empty by
    /// modes.
    pub damper_forces: Vec<Vec<Complex>>,
    pub(super) elastic: Vec<Elastic>,
    pub(super) elastic_series: Vec<Vec<Complex>>,
    pub(super) loaded: Vec<Excitation>,
    pub(super) loaded_series: Vec<Vec<Complex>>,
    /// Global shapes of the motion relative to the ground, and their coefficients.
    pub(super) shapes: Vec<(Vec<Real>, Vec<Complex>)>,
    /// Rigid motion of the ground, and its acceleration.
    pub(super) ground: Vec<(Vec<Real>, Vec<Complex>)>,
}

/// Different sources and the complex load of each one at each frequency.
pub(super) struct Loads {
    pub sources: Vec<Excitation>,
    pub forces: Vec<Force>,
    pub series: Vec<Vec<Complex>>,
}

fn gather<B: LinAlgBackend>(
    system: &LinearSystem<B>,
    kind: MassKind,
    loads: &[HarmonicLoad],
    frequencies: &[Real],
    loss_factor: Real,
) -> EResult<Loads> {
    finite(frequencies)?;
    finite(&[loss_factor])?;
    if loads.is_empty() || frequencies.is_empty() || frequencies.iter().any(|f| *f < 0.0) {
        return Err(invalid(
            "a harmonic analysis needs loads and frequencies that are not negative.",
        ));
    }
    if loss_factor < 0.0 {
        return Err(invalid("the loss factor must not be negative."));
    }
    let (sources, position) = distinct(loads.iter().map(|l| &l.source));
    let mut series = vec![vec![Complex::default(); frequencies.len()]; sources.len()];
    for (load, k) in loads.iter().zip(position) {
        finite(&load.amplitudes)?;
        finite(&[load.phase])?;
        if load.amplitudes.len() != frequencies.len() {
            return Err(invalid(
                "a harmonic load needs one amplitude per frequency.",
            ));
        }
        let unit = Complex::polar(1.0, load.phase);
        for (sum, amplitude) in series[k].iter_mut().zip(&load.amplitudes) {
            *sum = *sum + unit.scaled(*amplitude);
        }
    }
    Ok(Loads {
        forces: forces(system, kind, &sources)?,
        sources,
        series,
    })
}

impl HarmonicModal {
    /// Public method identifier.
    pub const KIND: &'static str = "harmonic.modal";

    /// Solves every frequency, in Hz.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for invalid options, a mode without stiffness, or a natural frequency
    /// without damping; ENG-E-0003 for a missing case; ENG-E-0008 for nonfinite values;
    /// otherwise the errors of the modes and of the factorization.
    pub fn run_with_check<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        loads: &[HarmonicLoad],
        frequencies: &[Real],
        options: &HarmonicModalOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<HarmonicSweep> {
        check()?;
        let kind = options.modes.mass_kind;
        let loads = gather(system, kind, loads, frequencies, options.loss_factor)?;
        let modes = Modes::solve(system, options.modes, check)?;
        let requested = options.modes.count;
        let ratios = options.damping.ratios(requested, &modes.eigenvalues)?;
        let projections = modes.project(&loads.forces)?;
        let mut dynamic = Vec::with_capacity(modes.len());
        let mut coordinates = Vec::with_capacity(modes.len());
        for (j, &eigenvalue) in modes.eigenvalues.iter().enumerate() {
            let mut parts = Vec::with_capacity(frequencies.len());
            let mut motion = Vec::with_capacity(frequencies.len());
            for (i, &f) in frequencies.iter().enumerate() {
                let mut force = Complex::default();
                for (projection, series) in projections[j].iter().zip(&loads.series) {
                    force = force + series[i].scaled(*projection);
                }
                let omega = TAU * f;
                let resistance = 2.0 * ratios[j] * math::sqrt(eigenvalue) * omega;
                let stiffness = Complex::new(
                    eigenvalue - omega * omega,
                    resistance + options.loss_factor * eigenvalue,
                );
                let inverse = stiffness.inverse();
                if finite(&[inverse.re, inverse.im]).is_err() {
                    return Err(invalid(
                        "a frequency is a natural frequency without damping; give it some damping or move the frequency.",
                    ));
                }
                let q = force * inverse;
                parts.push(q.scaled(eigenvalue) - force);
                motion.push(q);
            }
            dynamic.push(parts);
            coordinates.push(motion);
        }
        let natural = modes.eigenvalues.iter();
        let mut sweep = HarmonicSweep {
            frequencies: frequencies.to_vec(),
            natural: natural.map(|v| math::sqrt(*v) / TAU).collect(),
            damper_forces: Vec::new(),
            elastic: Vec::new(),
            elastic_series: dynamic,
            loaded: Vec::new(),
            loaded_series: Vec::new(),
            shapes: modes.shapes.into_iter().zip(coordinates).collect(),
            ground: Vec::new(),
        };
        let mut patterns = modes.inertia;
        for ((source, force), series) in loads
            .sources
            .into_iter()
            .zip(loads.forces)
            .zip(loads.series)
        {
            if let Some(ground) = force.ground {
                sweep.ground.push((ground, series.clone()));
                patterns.push(force.global);
                sweep.elastic_series.push(series);
            } else {
                sweep.loaded.push(source);
                sweep.loaded_series.push(series);
            }
        }
        check()?;
        let factor = system.factorize_free()?;
        sweep.elastic = elastic(system, factor.as_ref(), patterns, check)?;
        Ok(sweep)
    }
}

impl HarmonicDirect {
    /// Public method identifier.
    pub const KIND: &'static str = "harmonic.direct";

    /// Solves every frequency, in Hz, until the forces out of balance are 1e-10 of the load,
    /// both in the norm of the strain energy that they would cause.
    ///
    /// K is factorized once for the whole sweep, whatever the number of frequencies: the
    /// solution of each one is sought in the vectors that the others needed, and grows only
    /// if they are not enough. The number of vectors is close to that of the modes that the
    /// loads excite below the greatest frequency.
    ///
    /// # Errors
    ///
    /// Those of [`HarmonicModal::run_with_check`], and ENG-E-0006 without a positive definite
    /// stiffness.
    pub fn run_with_check<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        loads: &[HarmonicLoad],
        frequencies: &[Real],
        options: &HarmonicDirectOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<HarmonicSweep> {
        check()?;
        let loss = options.loss_factor;
        let loads = gather(system, options.mass_kind, loads, frequencies, loss)?;
        harmonic_direct::solve(system, loads, frequencies, options, check)
    }
}

impl HarmonicSweep {
    /// Load cases that act, in the order in which [`Self::recover`] takes their states.
    pub fn cases(&self) -> Vec<CaseRef> {
        let case = |source: &Excitation| match source {
            Excitation::Case(case) => Some(case.clone()),
            Excitation::Ground(_) => None,
        };
        self.loaded.iter().filter_map(case).collect()
    }

    /// Response of the whole model at each frequency. `loads` has the static state of each
    /// of [`Self::cases`] with factor 1, and `state` is a constant one around which it
    /// vibrates, such as gravity, all solved in one call.
    ///
    /// # Errors
    ///
    /// Those of [`super::history::DynamicHistory::recover`].
    pub fn recover<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        model: ModelParts<'_>,
        loads: &[StaticState],
        state: Option<&StaticState>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<HarmonicResponse<'_>> {
        let responses = states(
            system,
            model,
            &self.elastic,
            &self.loaded,
            loads,
            state,
            check,
        )?;
        let series = self.elastic_series.iter().chain(&self.loaded_series);
        Ok(HarmonicResponse {
            frequencies: &self.frequencies,
            responses,
            series: [|c: &Complex| c.re, |c: &Complex| c.im].map(|part| {
                series
                    .clone()
                    .map(|s| s.iter().map(part).collect())
                    .collect()
            }),
        })
    }

    /// Displacements of a node relative to the ground, at each frequency.
    ///
    /// By modes they lack the static part of the ones left out, which
    /// [`HarmonicResponse::displacements`] has.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn motion<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        node: NodeId,
    ) -> EResult<Vec<[Complex; 6]>> {
        self.sum(system, node, |_, relative, _| relative)
    }

    /// Absolute accelerations of a node at each frequency, m/s² and rad/s².
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn accelerations<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        node: NodeId,
    ) -> EResult<Vec<[Complex; 6]>> {
        self.sum(system, node, |omega, relative, ground| {
            ground - relative.scaled(omega * omega)
        })
    }

    fn sum<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        node: NodeId,
        value: impl Fn(Real, Complex, Complex) -> Complex,
    ) -> EResult<Vec<[Complex; 6]>> {
        let mut result = vec![[Complex::default(); 6]; self.frequencies.len()];
        for (index, dof) in node_dofs(system, node)? {
            for (i, row) in result.iter_mut().enumerate() {
                let add = |shapes: &[(Vec<Real>, Vec<Complex>)]| {
                    let parts = shapes.iter().map(|(g, c)| c[i].scaled(g[index]));
                    parts.fold(Complex::default(), |a, b| a + b)
                };
                let omega = TAU * self.frequencies[i];
                row[dof] = value(omega, add(&self.shapes), add(&self.ground));
                finite(&[row[dof].re, row[dof].im])?;
            }
        }
        Ok(result)
    }
}

/// Responses of the whole model at each frequency. Amplitudes and angles are those of the
/// vibration, without the constant state.
#[derive(Clone, Debug)]
pub struct HarmonicResponse<'a> {
    frequencies: &'a [Real],
    responses: Responses,
    /// Real and imaginary parts of the coefficients of each pattern.
    series: [Vec<Vec<Real>>; 2],
}

impl HarmonicResponse<'_> {
    /// Names of the cases that [`Self::at`] returns.
    pub const NAMES: [&'static str; 2] = ["amplitude", "phase"];

    /// Amplitude of every response at a frequency, and its angle ahead of `cos ωt`, rad. In
    /// the case of angles only the values mean something, not their extremes.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 if there is no such frequency; ENG-E-0008 for nonfinite values.
    pub fn at(&self, frequency: usize) -> EResult<[CaseResults; 2]> {
        if frequency >= self.frequencies.len() {
            return Err(invalid("there is no such frequency."));
        }
        let rows = self.responses.rows();
        let values: Vec<_> = rows.map(|(row, _)| self.value(row, frequency)).collect();
        let amplitudes = values.iter().map(|v| v.amplitude());
        let phases = values.iter().map(|v| v.phase());
        Ok([
            self.responses.case(Self::NAMES[0], amplitudes)?,
            self.responses.case(Self::NAMES[1], phases)?,
        ])
    }

    /// Greatest amplitude of every response over the sweep, and the frequency of each one, in
    /// Hz. The values do not act together.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values, and those of `check`.
    pub fn envelope(&self, check: &mut dyn FnMut() -> EResult<()>) -> EResult<[CaseResults; 2]> {
        let found = self.greatest(check)?;
        Ok([
            self.responses
                .case("amplitude", found.iter().map(|f| f.0))?,
            self.responses
                .case("frequency", found.iter().map(|f| f.1))?,
        ])
    }

    /// Greatest and least value of every response over all the frequencies: the constant
    /// state plus and minus the greatest amplitude. The values do not act together.
    ///
    /// # Errors
    ///
    /// Those of [`Self::envelope`].
    pub fn extremes(&self, check: &mut dyn FnMut() -> EResult<()>) -> EResult<[CaseResults; 2]> {
        let found = self.greatest(check)?;
        let side = |i: usize, sign: Real| {
            let rows = self.responses.rows().zip(&found);
            let values = rows.map(|((_, constant), f)| constant + sign * f.0);
            self.responses.case(Superposition::NAMES[i], values)
        };
        Ok([side(0, 1.0)?, side(1, -1.0)?])
    }

    /// Every response, with the constant state, at the instant of the cycle of a frequency
    /// when `ωt = angle`, rad: values that act together.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 if there is no such frequency; ENG-E-0008 for nonfinite values.
    pub fn instant(&self, name: &str, frequency: usize, angle: Real) -> EResult<CaseResults> {
        if frequency >= self.frequencies.len() {
            return Err(invalid("there is no such frequency."));
        }
        let turn = Complex::polar(1.0, angle);
        let rows = self.responses.rows();
        let values = rows.map(|(row, state)| state + (self.value(row, frequency) * turn).re);
        self.responses.case(name, values)
    }

    /// Frequency, as its position, and angle `ωt` where the force on the ground along a
    /// global direction is greatest, and that force, N.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values.
    pub fn peak(&self, direction: [Real; 3]) -> EResult<(usize, Real, Real)> {
        let mut found = (0, 0.0, 0.0);
        for (i, force) in self.base_force()?.into_iter().enumerate() {
            let parts = force.into_iter().zip(direction);
            let along = parts.fold(Complex::default(), |sum, (f, d)| sum + f.scaled(d));
            if along.amplitude() > found.2 {
                found = (i, -along.phase(), along.amplitude());
            }
        }
        Ok(found)
    }

    /// Of every response, its greatest amplitude and the frequency where it is.
    fn greatest(&self, check: &mut dyn FnMut() -> EResult<()>) -> EResult<Vec<(Real, Real)>> {
        let start = (0.0, self.frequencies[0]);
        let peak = |row: &[Real]| {
            let mut greatest = start;
            for (k, value) in self.along(row).into_iter().enumerate() {
                let square = value.re * value.re + value.im * value.im;
                if square > greatest.0 {
                    greatest = (square, self.frequencies[k]);
                }
            }
            (math::sqrt(greatest.0), greatest.1)
        };
        self.responses.each(start, peak, check)
    }

    /// Displacements of a node relative to the ground at each frequency,
    /// `[Ux, Uy, Uz, Rx, Ry, Rz]`, m and rad.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn displacements(&self, node: NodeId) -> EResult<Vec<[Complex; 6]>> {
        self.six(self.responses.node(node)?)
    }

    /// Elastic reactions of a node at each frequency, N and N·m.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn reactions(&self, node: NodeId) -> EResult<Vec<[Complex; 6]>> {
        self.six(self.responses.node(node)? + 6)
    }

    /// `[N, Vy, Vz, T, My, Mz]` at each frequency at the section of a member that was read
    /// nearest to `position`, x/L.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the member does not exist.
    pub fn section_forces(&self, member: MemberId, position: Real) -> EResult<Vec<[Complex; 6]>> {
        self.six(self.responses.station(member, position)?)
    }

    /// Local end actions of a member at each frequency, as in `MemberResult::end_forces_local`.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the member does not exist.
    pub fn end_forces(&self, member: MemberId) -> EResult<Vec<Vec<Complex>>> {
        let (first, count) = self.responses.member(member)?;
        let mut result = vec![Vec::with_capacity(count); self.frequencies.len()];
        for k in 0..count {
            for (row, value) in result
                .iter_mut()
                .zip(self.along(self.responses.row(first + k).0))
            {
                finite(&[value.re, value.im])?;
                row.push(value);
            }
        }
        Ok(result)
    }

    /// Elastic force on the ground at each frequency, global `[X, Y, Z]`, N.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values.
    pub fn base_force(&self) -> EResult<Vec<[Complex; 3]>> {
        let mut result = vec![[Complex::default(); 3]; self.frequencies.len()];
        for axis in 0..3 {
            let (row, _) = self.responses.base(axis);
            for (slot, value) in result.iter_mut().zip(self.along(&row)) {
                finite(&[value.re, value.im])?;
                slot[axis] = value;
            }
        }
        Ok(result)
    }

    fn six(&self, first: usize) -> EResult<Vec<[Complex; 6]>> {
        let mut result = vec![[Complex::default(); 6]; self.frequencies.len()];
        for k in 0..6 {
            for (slot, value) in result
                .iter_mut()
                .zip(self.along(self.responses.row(first + k).0))
            {
                finite(&[value.re, value.im])?;
                slot[k] = value;
            }
        }
        Ok(result)
    }

    fn value(&self, row: &[Real], frequency: usize) -> Complex {
        let [re, im] = [0, 1].map(|part| {
            let parts = row.iter().zip(&self.series[part]);
            parts.map(|(value, series)| value * series[frequency]).sum()
        });
        Complex::new(re, im)
    }

    fn along(&self, row: &[Real]) -> Vec<Complex> {
        let [re, im] = [0, 1].map(|part| {
            let series: Vec<_> = self.series[part].iter().map(Vec::as_slice).collect();
            let mut sum = vec![0.0; self.frequencies.len()];
            accumulate(&mut sum, 0, row, &series);
            sum
        });
        let parts = re.into_iter().zip(im);
        parts.map(|(re, im)| Complex::new(re, im)).collect()
    }
}
