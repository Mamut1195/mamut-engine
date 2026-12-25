//! `random.modal`: stationary random vibration, by modes.
//!
//! The excitation is Gaussian with zero mean, and known by its spectral density: `S_kl(f)`
//! is the co-spectrum of sources k and l, **one-sided and per Hz**, so that the variance of
//! source k is `∫₀^∞ S_kk df`. The variance of a response `r = Σ_k H_k P_k` is
//! `∫ Σ_kl H_k S_kl H_l* df`. Every mode acts with all the others and with the static part, and
//! every response of the model comes from one matrix of covariances.
//!
//! The integral covers only the frequencies of the density, with panels that shrink towards
//! each resonance. The largest value expected in a time comes from [`peak_factor`].

use super::complex::Complex;
use super::damping::ModalDamping;
use super::excitation::{distinct, forces, Excitation};
use super::gauss::integrate;
use super::history::{node_dofs, states};
use super::invalid;
use super::modes::{elastic, Elastic, ModeOptions, Modes};
use crate::finite;
use crate::results::CaseResults;
use crate::static_state::StaticState;
use crate::superposition::{ModelParts, Responses};
use engine_assembly::LinearSystem;
use engine_contracts::CaseRef;
use engine_core::math;
use engine_core::{EResult, NodeId, Real};
use engine_linalg::LinAlgBackend;
use std::f64::consts::TAU;

/// Function of the frequency by straight segments between points `[f, value]`, f in Hz, and
/// zero outside them.
#[derive(Clone, Debug, PartialEq)]
pub struct FrequencyTable {
    points: Vec<[Real; 2]>,
}

impl FrequencyTable {
    /// Points in strictly ascending frequency.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 with fewer than two points, a negative number, or frequencies out of
    /// order; ENG-E-0008 for nonfinite values.
    pub fn new(points: Vec<[Real; 2]>) -> EResult<Self> {
        finite(points.as_flattened())?;
        if points.len() < 2
            || points.as_flattened().iter().any(|v| *v < 0.0)
            || points.windows(2).any(|p| p[1][0] <= p[0][0])
        {
            return Err(invalid(
                "a table by frequency needs two points or more, ascending, without negative numbers.",
            ));
        }
        Ok(Self { points })
    }

    /// Points `[f, value]`.
    pub fn points(&self) -> &[[Real; 2]] {
        &self.points
    }

    /// Value at a frequency.
    pub fn at(&self, f: Real) -> Real {
        let next = self.points.partition_point(|p| p[0] <= f);
        if next == 0 {
            return 0.0;
        }
        let [f0, v0] = self.points[next - 1];
        match self.points.get(next) {
            Some([f1, v1]) => v0 + (v1 - v0) * ((f - f0) / (f1 - f0)),
            None if f == f0 => v0,
            None => 0.0,
        }
    }
}

/// Spectral density of several sources that act together.
pub trait SpectralDensity {
    /// Number of sources.
    fn size(&self) -> usize;
    /// Frequencies, Hz, where the density changes its expression, ascending. The first and
    /// the last one are the range of the integrals.
    fn frequencies(&self) -> &[Real];
    /// One-sided co-spectra at a frequency, by rows: symmetric, in the units of the two
    /// sources per Hz.
    fn fill(&self, frequency: Real, density: &mut [Real]) -> EResult<()>;
}

/// Density given at some frequencies, and linear between them.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectralMatrix {
    size: usize,
    frequencies: Vec<Real>,
    values: Vec<Vec<Real>>,
}

impl SpectralMatrix {
    /// One symmetric matrix, by rows, per frequency.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for sizes that do not agree, frequencies out of order, or a matrix that is
    /// not a density: asymmetric, with a negative diagonal, or `S_kl² > S_kk S_ll`;
    /// ENG-E-0008 for nonfinite values.
    pub fn new(size: usize, frequencies: Vec<Real>, values: Vec<Vec<Real>>) -> EResult<Self> {
        finite(&frequencies)?;
        if size == 0
            || frequencies.len() < 2
            || frequencies.len() != values.len()
            || frequencies[0] < 0.0
            || frequencies.windows(2).any(|f| f[1] <= f[0])
            || values.iter().any(|v| v.len() != size * size)
        {
            return Err(invalid(
                "a spectral matrix needs two ascending frequencies or more, and a square matrix for each one.",
            ));
        }
        for matrix in &values {
            finite(matrix)?;
            for i in 0..size {
                for j in 0..=i {
                    let (a, b) = (matrix[i * size + j], matrix[j * size + i]);
                    let limit = matrix[i * size + i] * matrix[j * size + j];
                    if a != b || matrix[i * size + i] < 0.0 || a * a > limit * (1.0 + 1e-9) {
                        return Err(invalid(
                            "a spectral matrix must be symmetric, with a positive diagonal and S_kl² ≤ S_kk S_ll.",
                        ));
                    }
                }
            }
        }
        Ok(Self {
            size,
            frequencies,
            values,
        })
    }

    /// Sources without relation between them, each one with its table.
    ///
    /// # Errors
    ///
    /// Those of [`Self::new`].
    pub fn independent(tables: &[FrequencyTable]) -> EResult<Self> {
        let size = tables.len();
        let frequencies = merged(tables.iter());
        let matrix = |f: &Real| {
            let mut matrix = vec![0.0; size * size];
            for (i, table) in tables.iter().enumerate() {
                matrix[i * size + i] = table.at(*f);
            }
            matrix
        };
        let values = frequencies.iter().map(matrix).collect();
        Self::new(size, frequencies, values)
    }
}

/// Frequencies of several tables, ascending and without repeating any.
pub(super) fn merged<'a>(tables: impl Iterator<Item = &'a FrequencyTable>) -> Vec<Real> {
    let mut all: Vec<_> = tables.flat_map(|t| &t.points).map(|p| p[0]).collect();
    all.sort_by(Real::total_cmp);
    all.dedup();
    all
}

impl SpectralDensity for SpectralMatrix {
    fn size(&self) -> usize {
        self.size
    }

    fn frequencies(&self) -> &[Real] {
        &self.frequencies
    }

    fn fill(&self, f: Real, density: &mut [Real]) -> EResult<()> {
        let last = self.frequencies.len() - 1;
        let next = self.frequencies.partition_point(|x| *x <= f).clamp(1, last);
        let (f0, f1) = (self.frequencies[next - 1], self.frequencies[next]);
        let part = ((f - f0) / (f1 - f0)).clamp(0.0, 1.0);
        let values = self.values[next - 1].iter().zip(&self.values[next]);
        for (slot, (a, b)) in density.iter_mut().zip(values) {
            *slot = a + (b - a) * part;
        }
        Ok(())
    }
}

/// Expected greatest value of a Gaussian process in a time, over its RMS: Davenport's
/// `g = √(2 ln νT) + 0.5772/√(2 ln νT)`, from its mean frequency ν, Hz, and the time T, s.
///
/// It is for many cycles, and too large for a process of narrow band. Where it would grow
/// again, below 1.33 cycles, it keeps its least value, 1.52.
///
/// # Errors
///
/// ENG-E-0010 for a negative frequency or a time that is not positive; ENG-E-0008 for
/// nonfinite values.
pub fn peak_factor(frequency: Real, duration: Real) -> EResult<Real> {
    const EULER: Real = 0.577_215_664_901_532_9;
    finite(&[frequency, duration])?;
    if frequency < 0.0 || duration <= 0.0 {
        return Err(invalid(
            "a peak factor needs a positive time and a frequency that is not negative.",
        ));
    }
    let cycles = frequency * duration;
    let square = if cycles > 1.0 {
        2.0 * math::ln(cycles)
    } else {
        0.0
    };
    let root = math::sqrt(square.max(EULER));
    Ok(root + EULER / root)
}

/// Gaussian process with zero mean.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RandomValue {
    /// Root of its mean square.
    pub rms: Real,
    /// Mean number of upward crossings of zero, Hz.
    pub frequency: Real,
}

impl RandomValue {
    fn new(variance: Real, rate: Real) -> Self {
        // Rounding of a sum that cancels.
        let (variance, rate) = (variance.max(0.0), rate.max(0.0));
        let frequency = if variance > 0.0 {
            math::sqrt(rate / variance) / TAU
        } else {
            0.0
        };
        Self {
            rms: math::sqrt(variance),
            frequency,
        }
    }

    /// Greatest value expected in `duration` seconds, with [`peak_factor`].
    ///
    /// # Errors
    ///
    /// Those of [`peak_factor`].
    pub fn peak(&self, duration: Real) -> EResult<Real> {
        Ok(peak_factor(self.frequency, duration)? * self.rms)
    }
}

/// Options without defaults.
#[derive(Clone, Debug)]
pub struct RandomOptions {
    /// Modes that respond dynamically.
    pub modes: ModeOptions,
    /// Damping, positive in every mode.
    pub damping: ModalDamping,
    /// Factor of the accelerations by frequency, such as the sensitivity of people; `None`
    /// leaves them as they are.
    pub acceleration_weight: Option<FrequencyTable>,
}

/// Symmetric matrices of a set of coefficients and of their derivatives in time.
#[derive(Clone, Debug)]
struct Covariance {
    size: usize,
    values: Vec<Real>,
    rates: Vec<Real>,
}

impl Covariance {
    fn new(size: usize) -> Self {
        Self {
            size,
            values: vec![0.0; size * size],
            rates: vec![0.0; size * size],
        }
    }

    /// Adds `weight · Re(T S Tᴴ)` from the rows of T, real and imaginary parts, and of S Tᴴ.
    fn add(&mut self, rows: [&[Real]; 2], products: [&[Real]; 2], count: usize, weight: [Real; 2]) {
        for i in 0..self.size {
            for j in 0..=i {
                let mut sum = 0.0;
                for (rows, products) in rows.iter().zip(products) {
                    let row = &rows[i * count..][..count];
                    let product = &products[j * count..][..count];
                    sum += row.iter().zip(product).map(|(a, b)| a * b).sum::<Real>();
                }
                self.values[i * self.size + j] += weight[0] * sum;
                self.rates[i * self.size + j] += weight[1] * sum;
            }
        }
    }

    fn value(&self, row: &[Real]) -> RandomValue {
        let form = |matrix: &[Real]| {
            let mut sum = 0.0;
            for (i, a) in row.iter().enumerate() {
                if *a == 0.0 {
                    continue;
                }
                let line = &matrix[i * self.size..][..=i];
                let below: Real = line[..i].iter().zip(row).map(|(c, b)| c * b).sum();
                sum += a * (2.0 * below + a * line[i]);
            }
            sum
        };
        RandomValue::new(form(&self.values), form(&self.rates))
    }
}

/// Response to a stationary excitation, by modes.
#[derive(Clone, Debug)]
pub struct RandomResults {
    /// Frequencies of the modes, Hz, ascending.
    pub frequencies: Vec<Real>,
    /// Damping ratio of each one.
    pub damping: Vec<Real>,
    elastic: Vec<Elastic>,
    loaded: Vec<Excitation>,
    /// Of the modal forces `ω_j² q_j` and of the sources, in the order of the patterns.
    covariance: Covariance,
    /// `φ_jᵀ F_k`, with the sources in that order.
    projections: Vec<Vec<Real>>,
    /// Of the modal accelerations and those of the ground.
    accelerations: Covariance,
    /// Global shape of each of them.
    shapes: Vec<Vec<Real>>,
}

/// Stationary random vibration.
pub struct Random;

impl Random {
    /// Public method identifier.
    pub const KIND: &'static str = "random.modal";

    /// Solves the modes and the covariances. `sources` are different, in the order of the
    /// rows of `density`.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for invalid options, a mode without damping or stiffness, or a density of
    /// another size; ENG-E-0003 for a missing case; ENG-E-0008 for nonfinite values;
    /// otherwise the errors of the modes and of the factorization.
    pub fn run_with_check<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        sources: &[Excitation],
        density: &dyn SpectralDensity,
        options: &RandomOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<RandomResults> {
        check()?;
        let count = sources.len();
        if count == 0 || density.size() != count || distinct(sources.iter()).0.len() != count {
            return Err(invalid(
                "the density needs one row per source, and the sources must be different.",
            ));
        }
        let mut matrix = vec![0.0; count * count];
        for f in density.frequencies() {
            density.fill(*f, &mut matrix)?;
            finite(&matrix)?;
            if !is_possible(&matrix, count) {
                return Err(invalid(
                    "the density gives a negative variance to a sum of its sources; its coherence is not possible.",
                ));
            }
        }
        let all = forces(system, options.modes.mass_kind, sources)?;
        let modes = Modes::solve(system, options.modes, check)?;
        let ratios = options
            .damping
            .ratios(options.modes.count, &modes.eigenvalues)?;
        if ratios.contains(&0.0) {
            return Err(invalid(
                "a random vibration needs damping in every mode: without it the response grows forever.",
            ));
        }
        let projections = modes.project(&all)?;
        let omegas: Vec<_> = modes.eigenvalues.iter().map(|v| math::sqrt(*v)).collect();
        let grounds: Vec<_> = (0..count).filter(|&k| all[k].ground.is_some()).collect();
        // First the elastic patterns, with the grounds, and then the loaded cases.
        let mut order = grounds.clone();
        order.extend((0..count).filter(|&k| all[k].ground.is_none()));
        let moving = modes.len();
        let mut covariance = Covariance::new(moving + count);
        let mut accelerations = Covariance::new(moving + grounds.len());
        let poles: Vec<_> = omegas
            .iter()
            .zip(&ratios)
            .map(|(omega, zeta)| {
                let f = omega / TAU;
                if *zeta < 1.0 {
                    [f * math::sqrt(1.0 - zeta * zeta), zeta * f]
                } else {
                    [0.0, f / (zeta + math::sqrt(zeta * zeta - 1.0))]
                }
            })
            .collect();
        let mut unit = vec![0.0; moving * count];
        // T and S Tᵀ, real and imaginary parts, for the responses and for the accelerations.
        let size = (moving + count) * count;
        let mut rows = [vec![0.0; size], vec![0.0; size]];
        let mut products = [vec![0.0; size], vec![0.0; size]];
        integrate(density.frequencies(), &poles, |f, weight| {
            check()?;
            density.fill(f, &mut matrix)?;
            finite(&matrix)?;
            // Γ S, one row per mode.
            for (row, projection) in unit.chunks_exact_mut(count).zip(&projections) {
                row.fill(0.0);
                for (value, line) in projection.iter().zip(matrix.chunks_exact(count)) {
                    for (slot, s) in row.iter_mut().zip(line) {
                        *slot += value * s;
                    }
                }
            }
            let omega = TAU * f;
            let rate = omega * omega * weight;
            // Response over force of a mode, times ω_j².
            let gain = |j: usize| {
                let ratio = omega / omegas[j];
                Complex::new(1.0 - ratio * ratio, 2.0 * ratios[j] * ratio).inverse()
            };
            let mut add = |sum: &mut Covariance,
                           factor: &dyn Fn(usize) -> Complex,
                           order: &[usize],
                           weight: [Real; 2]| {
                for j in 0..moving {
                    let h = factor(j);
                    for (part, value) in [h.re, h.im].into_iter().enumerate() {
                        for k in 0..count {
                            rows[part][j * count + k] = value * projections[j][k];
                            products[part][j * count + k] = value * unit[j * count + k];
                        }
                    }
                }
                for (i, &source) in order.iter().enumerate() {
                    let at = (moving + i) * count;
                    rows[0][at..at + count].fill(0.0);
                    rows[0][at + source] = 1.0;
                    products[0][at..at + count].copy_from_slice(&matrix[source * count..][..count]);
                    rows[1][at..at + count].fill(0.0);
                    products[1][at..at + count].fill(0.0);
                }
                let (rows, products) = ([&rows[0][..], &rows[1]], [&products[0][..], &products[1]]);
                sum.add(rows, products, count, weight);
            };
            add(&mut covariance, &gain, &order, [weight, rate]);
            let inertial = |j| {
                let ratio = omega / omegas[j];
                gain(j).scaled(-ratio * ratio)
            };
            let table = options.acceleration_weight.as_ref();
            let factor = table.map_or(1.0, |t| t.at(f));
            let square = factor * factor;
            let weights = [weight * square, rate * square];
            add(&mut accelerations, &inertial, &grounds, weights);
            Ok(())
        })?;
        for matrix in [&covariance, &accelerations] {
            finite(&matrix.values)?;
            finite(&matrix.rates)?;
        }
        let mut patterns = modes.inertia;
        let mut shapes = modes.shapes;
        let mut loaded = Vec::new();
        for (force, source) in all.into_iter().zip(sources) {
            match force.ground {
                Some(ground) => {
                    patterns.push(force.global);
                    shapes.push(ground);
                }
                None => loaded.push(source.clone()),
            }
        }
        check()?;
        let factor = system.factorize_free()?;
        Ok(RandomResults {
            frequencies: omegas.iter().map(|w| w / TAU).collect(),
            damping: ratios,
            elastic: elastic(system, factor.as_ref(), patterns, check)?,
            loaded,
            covariance,
            projections: projections
                .iter()
                .map(|p| order.iter().map(|&k| p[k]).collect())
                .collect(),
            accelerations,
            shapes,
        })
    }
}

/// Whether every sum of the sources has a variance that is not negative. An expression of
/// coherence with different speeds can miss it by a little, which is let pass.
fn is_possible(density: &[Real], n: usize) -> bool {
    let mut left = density.to_vec();
    for k in 0..n {
        let (own, pivot) = (density[k * n + k], left[k * n + k]);
        if pivot < -1e-3 * own {
            return false;
        }
        if pivot <= 1e-9 * own {
            // What follows it all: the others cannot depend on what is left of it.
            let limit = |i: usize| 1e-3 * math::sqrt(own * density[i * n + i]);
            if (k + 1..n).any(|i| left[i * n + k].abs() > limit(i)) {
                return false;
            }
            continue;
        }
        for i in k + 1..n {
            let factor = left[i * n + k] / pivot;
            for j in k + 1..=i {
                left[i * n + j] -= factor * left[j * n + k];
            }
        }
    }
    true
}

impl RandomResults {
    /// Load cases that act, in the order in which [`Self::recover`] takes their states.
    pub fn cases(&self) -> Vec<CaseRef> {
        let case = |source: &Excitation| match source {
            Excitation::Case(case) => Some(case.clone()),
            Excitation::Ground(_) => None,
        };
        self.loaded.iter().filter_map(case).collect()
    }

    /// Response of the whole model. `loads` has the static state of each of [`Self::cases`]
    /// with factor 1, and `mean` is the constant one around which it vibrates, such as the
    /// mean wind, all solved in one call.
    ///
    /// # Errors
    ///
    /// Those of [`super::history::DynamicHistory::recover`].
    pub fn recover<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        model: ModelParts<'_>,
        loads: &[StaticState],
        mean: Option<&StaticState>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<RandomResponse> {
        let responses = states(
            system,
            model,
            &self.elastic,
            &self.loaded,
            loads,
            mean,
            check,
        )?;
        let values = responses.each(RandomValue::default(), |row| self.value(row), check)?;
        let base = std::array::from_fn(|axis| self.value(&responses.base(axis).0));
        Ok(RandomResponse {
            responses,
            values,
            base,
        })
    }

    /// A response, from its value for each pattern. The part of a source that its modes do not
    /// have is taken here, and not from two variances that cancel.
    fn value(&self, row: &[Real]) -> RandomValue {
        let mut row = row.to_vec();
        let (modes, sources) = row.split_at_mut(self.projections.len());
        for (value, projection) in modes.iter().zip(&self.projections) {
            for (left, p) in sources.iter_mut().zip(projection) {
                *left -= value * p;
            }
        }
        self.covariance.value(&row)
    }

    /// Absolute accelerations of a node, `[Ux, Uy, Uz, Rx, Ry, Rz]`, m/s² and rad/s², with
    /// the weight of the options: the measure of comfort.
    ///
    /// The static part of the modes left out adds none.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn accelerations<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        node: NodeId,
    ) -> EResult<[RandomValue; 6]> {
        let mut result = [RandomValue::default(); 6];
        for (index, dof) in node_dofs(system, node)? {
            let row: Vec<_> = self.shapes.iter().map(|s| s[index]).collect();
            result[dof] = self.accelerations.value(&row);
        }
        Ok(result)
    }
}

/// RMS and expected peaks of the whole model. The values of a case do not act together.
#[derive(Clone, Debug)]
pub struct RandomResponse {
    responses: Responses,
    values: Vec<RandomValue>,
    /// Force on the ground along each global axis, N, without the mean.
    pub base: [RandomValue; 3],
}

impl RandomResponse {
    /// RMS of every response around the mean, without sign.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values.
    pub fn rms(&self) -> EResult<CaseResults> {
        self.responses
            .case("rms", self.values.iter().map(|v| v.rms))
    }

    /// Greatest and least value of every response expected in `duration` seconds, with the
    /// mean. Each one has its own peak factor.
    ///
    /// # Errors
    ///
    /// Those of [`peak_factor`].
    pub fn extremes(&self, duration: Real) -> EResult<[CaseResults; 2]> {
        let peaks = self.values.iter().map(|v| v.peak(duration));
        let peaks = peaks.collect::<EResult<Vec<_>>>()?;
        let side = |name: &str, sign: Real| {
            let mean = self.responses.rows().map(|(_, constant)| constant);
            let values = mean.zip(&peaks).map(|(m, p)| m + sign * p);
            self.responses.case(name, values)
        };
        Ok([side("maximum", 1.0)?, side("minimum", -1.0)?])
    }
}
