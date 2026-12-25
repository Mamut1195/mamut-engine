//! Direct solution of a sweep with one factorization of K.
//!
//! The displacement is sought as `V y`, with `Vᵀ K V = I`. The balance on V gives a small
//! complex system, and what is left out of balance, `K⁻¹ (P − Z V y)`, joins V if it matters.
//! Its real and imaginary parts are the next vectors of the Krylov space of the problem, and
//! they serve the other frequencies too.

use super::basis::{energy_norm, Basis};
use super::complex::{self, Complex};
use super::damping::Elongation;
use super::excitation::Excitation;
use super::harmonic::{HarmonicDirectOptions, HarmonicSweep, Loads};
use super::invalid;
use super::matrices::{is_zero, localized, times, Matrices};
use super::modes::{dot, solve as solve_static, Elastic};
use engine_assembly::LinearSystem;
use engine_core::{EResult, Real};
use engine_linalg::{LinAlgBackend, SparseMatrix, SymFactorization};
use std::f64::consts::TAU;

/// Forces out of balance against the load, in the norm of their strain energy.
const TOLERANCE: Real = 1e-10;
/// Limit on the vectors, by the memory and the small systems.
const MAX_VECTORS: usize = 1500;

/// A matrix of the problem seen from the basis.
struct Projected<'a> {
    matrix: &'a SparseMatrix,
    /// `K⁻¹ A v` of each vector.
    images: Vec<Vec<Real>>,
    /// `vᵢᵀ A vⱼ`, by rows of growing length: its lower triangle.
    rows: Vec<Vec<Real>>,
}

impl Projected<'_> {
    fn grow(
        &mut self,
        basis: &Basis,
        factor: &dyn SymFactorization,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<()> {
        if is_zero(self.matrix) {
            return Ok(());
        }
        let first = self.rows.len();
        let mut products = Vec::with_capacity(basis.len() - first);
        for v in &basis.vectors[first..] {
            let product = times(self.matrix, v)?;
            let known = &basis.vectors[..=self.rows.len()];
            self.rows
                .push(known.iter().map(|u| dot(u, &product)).collect());
            products.push(product);
        }
        self.images.extend(solve_static(factor, &products, check)?);
        Ok(())
    }

    fn at(&self, i: usize, j: usize) -> Real {
        let (i, j) = (i.max(j), i.min(j));
        self.rows.get(i).map_or(0.0, |row| row[j])
    }
}

pub(super) fn solve<B: LinAlgBackend>(
    system: &mut LinearSystem<B>,
    loads: Loads,
    frequencies: &[Real],
    options: &HarmonicDirectOptions,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<HarmonicSweep> {
    let matrices = Matrices::of(system, options.mass_kind)?;
    let (map, constraints) = (system.dof_map(), system.constraints());
    let dampers = options.damping.dashpots.iter();
    let dampers = dampers
        .map(|d| d.elongation(map, constraints))
        .collect::<EResult<Vec<Elongation>>>()?;
    let damping = &options.damping;
    let viscous = matrices.damping(constraints, damping.rayleigh, &damping.blocks, &dampers)?;
    let hysteretic = localized(constraints, matrices.mass.rows(), &options.hysteretic, &[])?;
    let reduced = loads
        .forces
        .iter()
        .map(|f| constraints.project_force(&f.global))
        .collect::<EResult<Vec<_>>>()?;
    let factor = system.factorize_free()?;
    let factor = factor.as_ref();
    let statics = solve_static(factor, &reduced, check)?;

    let mut basis = Basis::default();
    // Static responses as sums of the basis.
    let mut static_parts = Vec::with_capacity(statics.len());
    for known in &statics {
        let size = energy_norm(known, &times(&matrices.stiffness, known)?);
        static_parts.push(basis.add(&matrices.stiffness, known.clone(), 1e-12 * size)?);
    }
    let mut projected = [&matrices.mass, &viscous, &hysteretic].map(|matrix| Projected {
        matrix,
        images: Vec::new(),
        rows: Vec::new(),
    });
    for p in &mut projected {
        p.grow(&basis, factor, check)?;
    }
    let part = |parts: &[Real], i: usize| parts.get(i).copied().unwrap_or(0.0);
    let mut solutions = Vec::with_capacity(frequencies.len());
    for (at, &f) in frequencies.iter().enumerate() {
        let omega = TAU * f;
        let own = Complex::new(1.0, options.loss_factor);
        // Factors of K⁻¹M, K⁻¹C, and K⁻¹H in the balance.
        let factors = [
            Complex::new(-omega * omega, 0.0),
            Complex::new(0.0, omega),
            Complex::new(0.0, 1.0),
        ];
        let load: Vec<_> = loads.series.iter().map(|s| s[at]).collect();
        let mut previous = Real::INFINITY;
        let mut stalled = 0;
        let solution = loop {
            check()?;
            let m = basis.len();
            let rhs: Vec<_> = (0..m)
                .map(|i| {
                    let terms = load.iter().zip(&static_parts);
                    terms.fold(Complex::default(), |sum, (p, parts)| {
                        sum + p.scaled(part(parts, i))
                    })
                })
                .collect();
            let size = energy(&rhs);
            if size == 0.0 {
                break vec![Complex::default(); m];
            }
            let mut matrix = Vec::with_capacity(m * m);
            for i in 0..m {
                for j in 0..m {
                    let mut value = if i == j { own } else { Complex::default() };
                    for (p, factor) in projected.iter().zip(factors) {
                        value = value + factor.scaled(p.at(i, j));
                    }
                    matrix.push(value);
                }
            }
            let y = complex::solve(matrix, rhs.clone())?;
            // K⁻¹ P − (1 + iη) V y − Σ factor K⁻¹ A V y.
            let n = matrices.mass.rows();
            let mut left = [vec![0.0; n], vec![0.0; n]];
            let mut add = |vector: &[Real], c: Complex| {
                for (sum, factor) in left.iter_mut().zip([c.re, c.im]) {
                    for (sum, v) in sum.iter_mut().zip(vector) {
                        *sum += factor * v;
                    }
                }
            };
            for ((v, y), rhs) in basis.vectors.iter().zip(&y).zip(&rhs) {
                add(v, *rhs - own * *y);
            }
            for (p, factor) in projected.iter().zip(factors) {
                for (image, y) in p.images.iter().zip(&y) {
                    add(image, -(factor * *y));
                }
            }
            let mut square = 0.0;
            for part in &left {
                square += dot(part, &times(&matrices.stiffness, part)?).max(0.0);
            }
            let error = engine_core::math::sqrt(square) / size;
            if error <= TOLERANCE || m >= n {
                break y;
            }
            // Rounding sets a floor when the response is much greater than the load.
            stalled = if error > 0.5 * previous {
                stalled + 1
            } else {
                0
            };
            previous = previous.min(error);
            let amplification = energy(&y) / size;
            if stalled >= 3 && error <= 1e-13 * amplification * m as Real {
                break y;
            }
            let before = m;
            for part in left {
                basis.add(&matrices.stiffness, part, 0.01 * error * size)?;
            }
            if basis.len() == before || basis.len() > MAX_VECTORS {
                return Err(invalid(
                    "the frequency is too far above the first modes for the direct solution; use modes, or lower frequencies.",
                ));
            }
            for p in &mut projected {
                p.grow(&basis, factor, check)?;
            }
        };
        solutions.push(solution);
    }

    // The loads give their static response themselves, and the basis only the rest. It needs
    // fewer vectors than the search.
    let mut columns: Vec<Vec<Real>> = Vec::with_capacity(2 * frequencies.len());
    for (at, y) in solutions.iter().enumerate() {
        let mut dynamic = y.clone();
        dynamic.resize(basis.len(), Complex::default());
        for (series, parts) in loads.series.iter().zip(&static_parts) {
            for (value, part) in dynamic.iter_mut().zip(parts) {
                *value = *value - series[at].scaled(*part);
            }
        }
        columns.push(dynamic.iter().map(|c| c.re).collect());
        columns.push(dynamic.iter().map(|c| c.im).collect());
    }
    let columns = basis.compress(&mut columns, 0.1 * TOLERANCE);
    let coordinate = |i: usize| -> Vec<Complex> {
        let pairs = columns.chunks_exact(2);
        pairs.map(|y| Complex::new(y[0][i], y[1][i])).collect()
    };
    let coordinates: Vec<_> = (0..basis.len()).map(coordinate).collect();
    let damper_forces = dampers
        .iter()
        .map(|damper| {
            let mut forces = vec![Complex::default(); frequencies.len()];
            let shapes = basis.vectors.iter().chain(&statics);
            for (shape, series) in shapes.zip(coordinates.iter().chain(&loads.series)) {
                let elongation = damper.of(shape);
                for (sum, c) in forces.iter_mut().zip(series) {
                    *sum = *sum + c.scaled(elongation);
                }
            }
            for (force, f) in forces.iter_mut().zip(frequencies) {
                *force = *force * Complex::new(0.0, TAU * f * damper.coefficient);
            }
            forces
        })
        .collect();
    let mut sweep = HarmonicSweep {
        frequencies: frequencies.to_vec(),
        natural: Vec::new(),
        damper_forces,
        elastic: basis.patterns(system)?,
        elastic_series: coordinates.clone(),
        loaded: Vec::new(),
        loaded_series: Vec::new(),
        shapes: Vec::with_capacity(basis.len() + statics.len()),
        ground: Vec::new(),
    };
    for (v, c) in basis.vectors.iter().zip(coordinates) {
        sweep.shapes.push((system.constraints().expand(v)?, c));
    }
    let sources = loads
        .sources
        .into_iter()
        .zip(loads.forces)
        .zip(loads.series);
    for (((source, force), series), free) in sources.zip(statics) {
        let shape = system.constraints().expand(&free)?;
        sweep.shapes.push((shape, series.clone()));
        if let Some(ground) = force.ground {
            sweep.ground.push((ground, series.clone()));
            let force = force.global;
            sweep.elastic.push(Elastic { free, force });
            sweep.elastic_series.push(series);
        } else if matches!(source, Excitation::Case(_)) {
            sweep.loaded.push(source);
            sweep.loaded_series.push(series);
        }
    }
    Ok(sweep)
}

/// Norm of a displacement from its coordinates.
fn energy(y: &[Complex]) -> Real {
    let squares = y.iter().map(|c| c.re * c.re + c.im * c.im);
    engine_core::math::sqrt(squares.sum())
}
