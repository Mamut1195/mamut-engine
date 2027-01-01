//! `spectrum` response spectrum, exclusively tabulated by the user.
//!
//! Sa is pseudoacceleration in m/s² for the declared ζ of each table;
//! q_n,max=Γ_n Sa(T_n,ζ_n)/ω_n² and u_n=φ_n q_n,max. Global equivalent
//! forces are F_n=Mφ_n Γ_n Sa. K, M, and participation come from [`Modal`].
//! Modes must have ω>0; no response is assigned to rigid modes.
//!
//! R_n=(K u_n−F_n)_p at all supports, with zero prescribed perturbations.
//! Signed base shear is −Σ_apoyos R_traslacional·d̂. Consistent-mass couplings
//! to supports are included in F_p; for masses only at
//! free DOFs of a shear building, V_n=M*_n Sa_n. Static loads,
//! settlements, and M_fp r_p terms are not added to modal participation.
//!
//! SRSS/CQC combine EACH scalar after recovery, using its modal
//! sign. Their envelopes are not a simultaneous or equilibrated state:
//! combined base shear is computed from the shears per mode,
//! never by summing reaction envelopes. [`SpectrumResults::recover`] does the same with the
//! forces of members and surfaces, drifts, and story forces, and
//! [`SpectrumEnvelope::with_static`] adds gravity to them.
//!
//! `combination` knows how values add between modes and directions, `residual` the mass
//! outside the modes, `torsion` the mass out of place, and `recovery` how to obtain the values. `provenance/ENG-ANL-012.md`.
//!
//! The user chooses table(s), damping ratio(s), interpolation, extrapolation,
//! direction(s), factors, and combination. There are no codes, built-in spectra,
//! damping correction, load factors, or defaults.

mod combination;
mod recovery;
mod residual;
mod table;
mod torsion;

pub use combination::{
    combine_directions, combine_modal, cqc_correlation, Coupled, DirectionalCombination,
    ModalCombination,
};
pub use recovery::{Combination, Concurrent, Recovered, SeismicExtreme, SpectrumEnvelope};
pub use table::{Extrapolation, Interpolation, SpectrumUnits, TabulatedSpectrum};
pub use torsion::{AccidentalTorsion, FloorTorsion};

use crate::{
    finite,
    modal::{Modal, ModalResults},
    patterns::{multiply, resultant},
};
use combination::Combiner;
use engine_assembly::{LinearSystem, Reaction};
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::{DofIndex, EResult, EngineError, Real};
use engine_linalg::LinAlgBackend;

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Spectrum: {message}"))
}

fn validate_damping(zeta: Real) -> EResult<()> {
    finite(&[zeta])?;
    if !(0.0..1.0).contains(&zeta) {
        return Err(invalid("Damping ζ must be in [0,1)."));
    }
    Ok(())
}

/// Declared excitation: one common table or one table per mode, in modal order.
#[derive(Clone, Copy, Debug)]
pub struct SpectrumDirection<'a> {
    /// User global direction, finite and nonzero; normalized.
    pub direction: [Real; 3],
    /// Length 1 (common ζ) or `mode_count` (ζ/tables per mode); never empty. Equals added
    /// to the last mode use its table.
    pub spectra: &'a [TabulatedSpectrum],
    /// Acceleration of the mass outside the modes, m/s²; zero leaves it out. That mass moves
    /// with the ground, so it is usually the acceleration of the spectrum at period zero.
    pub residual_acceleration: Real,
    /// Least base shear along the direction, before its factor, N; zero asks for none. A
    /// smaller shear multiplies the spectrum, and so every response to it, by one number.
    pub minimum_base_shear: Real,
}

/// Explicit user options; does not implement Default.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectrumOptions {
    /// Nonzero number of modes requested from [`Modal::run`], which adds the equals of the
    /// last one.
    pub mode_count: usize,
    /// System mass type.
    pub mass_kind: MassKind,
    /// Combination of signed modal responses.
    pub modal_combination: ModalCombination,
    /// Combination of directional envelopes.
    pub directional_combination: DirectionalCombination,
    /// One finite nonnegative factor per direction, in the same order.
    pub directional_factors: Vec<Real>,
}

/// Displacements, reactions, and base shear of a mode or envelope.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpectrumResponse {
    /// Free displacements in reduced order, m/rad.
    pub free_displacements: Vec<Real>,
    /// Global displacements, m/rad; zero perturbations at supports.
    pub global_displacements: Vec<Real>,
    /// Reactions in global order, N/N·m; signed per mode, combined magnitudes.
    pub reactions: Vec<Reaction>,
    /// Base shear projected onto d̂, N; signed per mode, combined magnitude.
    pub base_shear: Real,
}

/// Signed peak modal response in one direction; does not represent a history.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectrumModeResponse {
    /// Damping ratio ζ declared in the table used.
    pub damping: Real,
    /// Tabulated/interpolated Sa(T_n,ζ_n), m/s², multiplied by the scale of the direction.
    pub spectral_acceleration: Real,
    /// Peak modal coordinate Γ_n Sa/ω_n²; its sign depends on the sign of φ.
    /// Units of q depend on the mass normalization of φ; φq is in m/rad.
    pub modal_displacement: Real,
    /// Global equivalent forces Mφ_n Γ_n Sa, N/N·m, including supports.
    pub equivalent_forces: Vec<Real>,
    /// Signed physical response recovered before combination.
    pub response: SpectrumResponse,
}

/// Response per direction with traceability of tables and combinations.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectrumDirectionResult {
    /// Global unit direction used.
    pub unit_direction: [Real; 3],
    /// What multiplies the spectrum to reach the minimum base shear; 1 if it already does.
    pub scale: Real,
    /// Input tables, including their interpolation/extrapolation choices.
    pub spectra: Vec<TabulatedSpectrum>,
    /// Responses per mode, in the same order as `modal.modes`.
    pub modes: Vec<SpectrumModeResponse>,
    /// Signed static response of the mass outside the modes, if a direction asks for it.
    pub residual: Option<SpectrumResponse>,
    /// SRSS or CQC envelope per component, with the residual added by SRSS.
    pub combined: SpectrumResponse,
}

/// Complete result; accepted and trial states are not modified.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectrumResults {
    /// Modes and participations from ENG-ANL-002 for these same directions.
    pub modal: ModalResults,
    /// Declared options and applied factors, without code interpretation.
    pub options: SpectrumOptions,
    /// Directional results, in input order.
    pub directions: Vec<SpectrumDirectionResult>,
    /// Directional envelope; base shear combines the projections of each direction.
    /// This is neither a projection onto a new direction nor simultaneous equilibrium.
    /// With CQC3 the base shear is the SRSS of the directional ones: each is along its axis.
    pub combined: SpectrumResponse,
    combiner: Combiner,
    /// One per row of the combination.
    sources: Vec<Excitation>,
    /// One per direction, or none.
    residuals: Vec<residual::Pattern>,
}

/// Stateless linear spectral method without a default spectrum.
pub struct Spectrum;

impl Spectrum {
    /// Public method identifier.
    pub const KIND: &'static str = "spectrum";

    /// Computes peak modal responses, envelopes, and directional combination.
    /// ENG-E-0010: empty modes/directions/tables, ω=0, zero direction,
    /// invalid factors, or period outside the table with Extrapolation::Error.
    /// ENG-E-0008: nonfinite values/overflow. Propagates errors from the modal
    /// module and assembler. Does not modify or accept system states.
    pub fn run<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        directions: &[SpectrumDirection<'_>],
        options: &SpectrumOptions,
    ) -> EResult<SpectrumResults> {
        Self::run_with(system, directions, options, |_, _| Ok(()))
    }

    /// Cooperative variant: modal, spectrumMode, and spectrumDirection stages.
    /// Callback after each mode/direction; `run_with_check` controls the kernels.
    /// An error stops analysis without accepting state.
    pub fn run_with<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        directions: &[SpectrumDirection<'_>],
        options: &SpectrumOptions,
        checkpoint: impl FnMut(&'static str, usize) -> EResult<()>,
    ) -> EResult<SpectrumResults> {
        Self::run_with_check(system, directions, options, checkpoint, || Ok(()))
    }

    /// Control independent of progress, including the eigensolver and CQC.
    pub fn run_with_check<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        directions: &[SpectrumDirection<'_>],
        options: &SpectrumOptions,
        mut checkpoint: impl FnMut(&'static str, usize) -> EResult<()>,
        mut check: impl FnMut() -> EResult<()>,
    ) -> EResult<SpectrumResults> {
        check()?;
        if options.mode_count == 0 || directions.is_empty() {
            return Err(invalid("Nonempty modes and directions are required."));
        }
        // Validates factors even if all responses are zero.
        let cqc3 = options.directional_combination == DirectionalCombination::Cqc3;
        combine_directions(
            &vec![0.0; directions.len()],
            &options.directional_factors,
            if cqc3 {
                DirectionalCombination::Srss
            } else {
                options.directional_combination
            },
        )?;
        let units = directions
            .iter()
            .map(|d| unit(d.direction))
            .collect::<EResult<Vec<_>>>()?;
        if cqc3 && !perpendicular(&units) {
            return Err(invalid(
                "CQC3 needs two or three mutually perpendicular directions.",
            ));
        }
        for input in directions {
            if input.spectra.len() != 1 && input.spectra.len() != options.mode_count {
                return Err(invalid("Declare one shared table or one table per mode."));
            }
            finite(&[input.residual_acceleration])?;
            if input.residual_acceleration < 0.0 {
                return Err(invalid("The residual acceleration must be nonnegative."));
            }
            finite(&[input.minimum_base_shear])?;
            if input.minimum_base_shear < 0.0 {
                return Err(invalid("The minimum base shear must be nonnegative."));
            }
        }
        let input_directions: Vec<_> = directions.iter().map(|d| d.direction).collect();
        let modal = Modal::run_with_check(
            system,
            options.mode_count,
            options.mass_kind,
            &input_directions,
            |n| checkpoint("modal", n),
            &mut check,
        )?;
        let mode_count = modal.modes.len();
        let frequencies: Vec<_> = modal.modes.iter().map(|m| m.angular_frequency).collect();
        let table = |d: usize, n: usize| {
            let spectra = directions[d].spectra;
            &spectra[n.min(spectra.len() - 1)]
        };
        let mut correlations = Vec::with_capacity(directions.len());
        let mut spectral = Vec::with_capacity(directions.len());
        for d in 0..directions.len() {
            let dampings: Vec<_> = (0..mode_count).map(|n| table(d, n).damping()).collect();
            correlations.push(combination::correlations_with_check(
                &frequencies,
                &dampings,
                options.modal_combination,
                &mut check,
            )?);
            let mut values = Vec::with_capacity(mode_count);
            for (n, mode) in modal.modes.iter().enumerate() {
                let period = mode
                    .period
                    .ok_or_else(|| invalid("Rigid mode has no finite period."))?;
                values.push(table(d, n).acceleration(period)?);
            }
            spectral.push(values);
        }
        let combiner = Combiner::new(
            correlations,
            &options.directional_factors,
            options.directional_combination,
        );
        let residuals = residual::patterns(
            system,
            &modal,
            &units,
            directions.iter().any(|d| d.residual_acceleration > 0.0),
            &mut check,
        )?;
        let mut scales = Vec::with_capacity(directions.len());
        for (d, input) in directions.iter().enumerate() {
            let mut scale = 1.0;
            if input.minimum_base_shear > 0.0 {
                let along = |force: &[Real]| -> EResult<Real> {
                    let base = resultant(system, force)?;
                    Ok(base.iter().zip(units[d]).map(|(f, u)| f * u).sum())
                };
                let mut row = combination::Row::default();
                for (mode, sa) in modal.modes.iter().zip(&spectral[d]) {
                    let force =
                        multiply(system.global_mass(options.mass_kind), &mode.global_shape)?;
                    row.modes
                        .push(along(&force)? * mode.participation[d].factor * sa);
                }
                if let Some(pattern) = residuals.get(d) {
                    row.residual = along(&pattern.force)? * input.residual_acceleration;
                }
                let shear = combiner.along(d, &row)?;
                if shear < input.minimum_base_shear {
                    scale = input.minimum_base_shear / shear;
                    if !scale.is_finite() {
                        return Err(invalid(
                            "The modes have no base shear to raise to the minimum.",
                        ));
                    }
                }
            }
            spectral[d].iter_mut().for_each(|sa| *sa *= scale);
            scales.push(scale);
        }
        let sources: Vec<_> = combiner
            .sources()
            .into_iter()
            .map(|(axis, spectrum)| Excitation {
                axis,
                modes: modal
                    .modes
                    .iter()
                    .zip(&spectral[spectrum])
                    .map(|(mode, sa)| mode.participation[axis].factor * sa)
                    .collect(),
                residual: directions[spectrum].residual_acceleration * scales[spectrum],
            })
            .collect();
        let mut results = Vec::with_capacity(directions.len());
        let mut responses = Vec::with_capacity(sources.len());
        for (d, source) in sources.iter().enumerate() {
            check()?;
            let direction = units[source.axis];
            let mut modes = Vec::with_capacity(mode_count);
            for (n, mode) in modal.modes.iter().enumerate() {
                check()?;
                let acceleration = source.modes[n];
                let q = acceleration / mode.eigenvalue;
                finite(&[acceleration, q])?;
                let global: Vec<_> = mode.global_shape.iter().map(|v| v * q).collect();
                let mut force =
                    multiply(system.global_mass(options.mass_kind), &mode.global_shape)?;
                for value in &mut force {
                    *value *= acceleration;
                }
                let response = SpectrumResponse::of(system, global, &force, direction)?;
                modes.push((q, force, response));
                if d < directions.len() {
                    checkpoint("spectrumMode", d * mode_count + n + 1)?;
                }
            }
            let residual = match residuals.get(source.axis) {
                Some(pattern) => {
                    let scale = |v: &[Real]| v.iter().map(|v| v * source.residual).collect();
                    let global = system.constraints().expand(&pattern.free)?;
                    let (global, force): (Vec<_>, Vec<_>) = (scale(&global), scale(&pattern.force));
                    Some(SpectrumResponse::of(system, global, &force, direction)?)
                }
                None => None,
            };
            let parts: Vec<_> = modes.iter().map(|(_, _, r)| r.clone()).collect();
            responses.push((parts, residual.clone()));
            if let Some(input) = directions.get(d) {
                let modes = modes.into_iter().enumerate();
                results.push(SpectrumDirectionResult {
                    unit_direction: direction,
                    scale: scales[d],
                    spectra: input.spectra.to_vec(),
                    modes: modes
                        .map(|(n, (q, force, response))| SpectrumModeResponse {
                            damping: table(d, n).damping(),
                            spectral_acceleration: spectral[d][n],
                            modal_displacement: q,
                            equivalent_forces: force,
                            response,
                        })
                        .collect(),
                    residual,
                    combined: SpectrumResponse::default(),
                });
                checkpoint("spectrumDirection", d + 1)?;
            }
        }
        let mut combined = combine_responses(&responses, &combiner, options, &mut check)?;
        let total = combined.pop().ok_or_else(|| invalid("Empty responses."))?;
        for (result, combined) in results.iter_mut().zip(combined) {
            result.combined = combined;
        }
        Ok(SpectrumResults {
            modal,
            options: options.clone(),
            directions: results,
            combined: total,
            combiner,
            sources,
            residuals,
        })
    }
}

/// Accelerations that multiply the unit patterns of one row of the combination.
#[derive(Clone, Debug, PartialEq)]
struct Excitation {
    axis: usize,
    /// Γ_n Sa_n, m/s² by the normalization of φ.
    modes: Vec<Real>,
    /// Acceleration of the mass outside the modes, m/s².
    residual: Real,
}

impl Excitation {
    /// Row of a response, from its values for the unit patterns.
    fn row(&self, modes: &[Real], residual: Real) -> combination::Row {
        combination::Row {
            modes: modes.iter().zip(&self.modes).map(|(v, a)| v * a).collect(),
            residual: residual * self.residual,
        }
    }
}

fn unit(direction: [Real; 3]) -> EResult<[Real; 3]> {
    finite(&direction)?;
    let scale = direction.iter().fold(0.0_f64, |s, v| s.max(v.abs()));
    if scale == 0.0 {
        return Err(invalid("Zero excitation direction."));
    }
    let d = direction.map(|v| v / scale);
    let norm = math::hypot(math::hypot(d[0], d[1]), d[2]);
    Ok(d.map(|v| v / norm))
}

fn perpendicular(units: &[[Real; 3]]) -> bool {
    let along = |a: &[Real; 3], b: &[Real; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let pairs = units
        .iter()
        .enumerate()
        .flat_map(|(i, a)| units[..i].iter().map(move |b| (a, b)));
    (2..=3).contains(&units.len()) && pairs.into_iter().all(|(a, b)| along(a, b).abs() < 1e-9)
}

impl SpectrumResponse {
    /// Response with these displacements to a global force.
    fn of<B: LinAlgBackend>(
        system: &LinearSystem<B>,
        global: Vec<Real>,
        force: &[Real],
        direction: [Real; 3],
    ) -> EResult<Self> {
        finite(&global)?;
        finite(force)?;
        let internal = multiply(system.stiffness(), &global)?;
        // The inertia reaches the ground through supports and grounded springs.
        let base = resultant(system, force)?;
        let base_shear = base.iter().zip(direction).map(|(f, d)| f * d).sum();
        finite(&[base_shear])?;
        let mut reactions = Vec::new();
        for (i, prescribed) in system.constraints().prescribed_values().iter().enumerate() {
            if prescribed.is_some() {
                let (node, dof) = system.dof_map().label(DofIndex(i as u32))?;
                let value = internal[i] - force[i];
                finite(&[value])?;
                reactions.push(Reaction { node, dof, value });
            }
        }
        let free = system.constraints().free_dofs();
        Ok(Self {
            free_displacements: free.iter().map(|i| global[i.0 as usize]).collect(),
            global_displacements: global,
            reactions,
            base_shear,
        })
    }

    fn values(&self) -> impl Iterator<Item = Real> + '_ {
        let reactions = self.reactions.iter().map(|r| r.value);
        let displacements = self
            .global_displacements
            .iter()
            .chain(&self.free_displacements);
        displacements.copied().chain(reactions)
    }

    fn visit(&mut self, mut visit: impl FnMut(&mut Real)) {
        self.global_displacements.iter_mut().for_each(&mut visit);
        self.free_displacements.iter_mut().for_each(&mut visit);
        self.reactions.iter_mut().for_each(|r| visit(&mut r.value));
    }
}

/// Signed responses per mode and to the mass outside the modes, for one source.
type Parts = (Vec<SpectrumResponse>, Option<SpectrumResponse>);

/// One response per direction and, last, their combination.
fn combine_responses(
    sources: &[Parts],
    combiner: &Combiner,
    options: &SpectrumOptions,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Vec<SpectrumResponse>> {
    let first = sources
        .first()
        .and_then(|(modes, _)| modes.first())
        .ok_or_else(|| invalid("Empty responses."))?;
    // One row per value and source.
    let count = first.values().count();
    let mut rows = vec![vec![combination::Row::default(); sources.len()]; count];
    for (s, (modes, residual)) in sources.iter().enumerate() {
        for mode in modes {
            for (row, value) in rows.iter_mut().zip(mode.values()) {
                row[s].modes.push(value);
            }
        }
        for (row, value) in rows
            .iter_mut()
            .zip(residual.iter().flat_map(|r| r.values()))
        {
            row[s].residual = value;
        }
    }
    let directions = options.directional_factors.len();
    let mut combined = vec![first.clone(); directions + 1];
    let mut values = Vec::with_capacity(count);
    for row in &rows {
        check()?;
        values.push(combiner.combine(row)?);
    }
    for (d, response) in combined.iter_mut().enumerate() {
        let mut values = values.iter();
        response.visit(|slot| {
            if let Some(value) = values.next() {
                *slot = value[d];
            }
        });
    }
    // Each direction has its own shear, along itself: they are combined as magnitudes.
    let mut shears = Vec::with_capacity(directions);
    for (d, (modes, residual)) in sources.iter().take(directions).enumerate() {
        let row = combination::Row {
            modes: modes.iter().map(|r| r.base_shear).collect(),
            residual: residual.as_ref().map_or(0.0, |r| r.base_shear),
        };
        shears.push(combiner.along(d, &row)?);
    }
    for (response, shear) in combined.iter_mut().zip(&shears) {
        response.base_shear = *shear;
    }
    let method = match options.directional_combination {
        DirectionalCombination::Cqc3 => DirectionalCombination::Srss,
        other => other,
    };
    let total = combine_directions(&shears, &options.directional_factors, method)?;
    combined[directions].base_shear = total;
    Ok(combined)
}
