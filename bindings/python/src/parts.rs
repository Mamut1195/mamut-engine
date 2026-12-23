//! Parts of the engine that Python can use without a model: elements, laws, and solvers.
//!
//! Only converts arguments and results; the calculations are those of the engine crates.
use super::python::{core_error, guarded};
use engine_contracts::{ElementCtx, ElementParams, MassKind, MemberLoad, UniaxialLaw};
use engine_core::units::{Dimension, UnitExpression, UnitSystem, QUANTITIES};
use engine_core::{Dim, Dof, EResult, EngineError, Real};
use engine_elements_frame::EulerFrame2D;
use engine_elements_frame3d::EulerFrame3D;
use engine_elements_shell::Shell;
use engine_elements_truss::LinearTruss;
use engine_laws::section::{RectangleFiberBending, RectangleFiberBendingParams, SteelBar};
use engine_laws::uniaxial::{
    CubicElastic, Elastic, KentPark, KentParkParams, MultilinearElastic, MultilinearMode,
    SteelBilinearKinematic, SteelBilinearKinematicParams,
};
use engine_linalg::{
    DMat, LinAlgBackend, ModeCount, ReferenceBackend, SparseMatrix, SymMatrix, Triplet,
};
use pyo3::prelude::*;

type Rows = Vec<Vec<Real>>;

pub(super) fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

pub(super) fn call<T: Send>(py: Python<'_>, f: impl FnOnce() -> EResult<T> + Send) -> PyResult<T> {
    guarded(py, || match py.detach(f) {
        Ok(value) => Ok(value),
        Err(error) => Err(core_error(py, &error)?),
    })
}

fn rows(matrix: &DMat) -> Rows {
    let width = matrix.cols().max(1);
    matrix.values().chunks(width).map(<[_]>::to_vec).collect()
}

/// Elastic element without a model; coordinates go in each call.
#[pyclass(frozen, module = "mamut_engine._native")]
pub struct Element {
    dim: Dim,
    inner: Box<dyn engine_contracts::Element>,
}

impl Element {
    fn with<T>(
        &self,
        coordinates: &[[Real; 3]],
        f: impl FnOnce(&dyn engine_contracts::Element, &ElementCtx<'_>) -> EResult<T>,
    ) -> EResult<T> {
        if coordinates.len() != self.inner.n_nodes() {
            return Err(invalid("Wrong number of nodes for this element."));
        }
        let params = ElementParams::default();
        let ctx = ElementCtx {
            dim: self.dim,
            coords: coordinates,
            params: &params,
        };
        f(self.inner.as_ref(), &ctx)
    }
}

#[pymethods]
impl Element {
    #[getter]
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    #[getter]
    fn dofs(&self) -> Vec<String> {
        let dofs = self.inner.dofs_per_node().iter();
        dofs.map(|dof: &Dof| format!("{dof:?}")).collect()
    }
    fn stiffness(&self, py: Python<'_>, coordinates: Vec<[Real; 3]>) -> PyResult<Rows> {
        call(py, || {
            self.with(&coordinates, |element, ctx| {
                let size = element.n_nodes() * element.dofs_per_node().len();
                let response = element.respond(ctx, &vec![0.0; size], &[])?;
                Ok(rows(&response.tangent))
            })
        })
    }
    fn mass(
        &self,
        py: Python<'_>,
        coordinates: Vec<[Real; 3]>,
        consistent: bool,
    ) -> PyResult<Option<Rows>> {
        let kind = if consistent {
            MassKind::Consistent
        } else {
            MassKind::Lumped
        };
        call(py, || {
            self.with(&coordinates, |element, ctx| {
                Ok(element.mass(ctx, kind)?.as_ref().map(rows))
            })
        })
    }
    fn geometric_stiffness(
        &self,
        py: Python<'_>,
        coordinates: Vec<[Real; 3]>,
        displacements: Vec<Real>,
    ) -> PyResult<Option<Rows>> {
        call(py, || {
            self.with(&coordinates, |element, ctx| {
                let matrix = element.geometric_stiffness(ctx, &displacements, &[])?;
                Ok(matrix.as_ref().map(rows))
            })
        })
    }
    fn forces(
        &self,
        py: Python<'_>,
        coordinates: Vec<[Real; 3]>,
        displacements: Vec<Real>,
    ) -> PyResult<Vec<Real>> {
        call(py, || {
            self.with(&coordinates, |element, ctx| {
                Ok(element.respond(ctx, &displacements, &[])?.internal_force)
            })
        })
    }
    fn uniform_load(
        &self,
        py: Python<'_>,
        coordinates: Vec<[Real; 3]>,
        force: [Real; 3],
    ) -> PyResult<Vec<Real>> {
        let load = if self.inner.n_nodes() == 4 {
            MemberLoad::Surface {
                force_per_area: force,
            }
        } else {
            MemberLoad::Uniform {
                force_per_length: force,
                moment_per_length: [0.0; 3],
            }
        };
        call(py, || {
            self.with(&coordinates, |element, ctx| element.load_vector(ctx, &load))
        })
    }
}

fn element(
    py: Python<'_>,
    dim: Dim,
    build: impl FnOnce() -> EResult<Box<dyn engine_contracts::Element>> + Send,
) -> PyResult<Element> {
    call(py, || {
        Ok(Element {
            dim,
            inner: build()?,
        })
    })
}

#[pyfunction]
pub fn truss(py: Python<'_>, dim: u8, e: f64, area: f64, rho: f64) -> PyResult<Element> {
    let dim = if dim == 2 { Dim::D2 } else { Dim::D3 };
    element(py, dim, || {
        Ok(Box::new(LinearTruss::new(dim, e, area, rho)?))
    })
}

#[pyfunction]
pub fn frame2d(
    py: Python<'_>,
    e: f64,
    area: f64,
    inertia: f64,
    rho: f64,
    shear: Option<(f64, f64)>,
) -> PyResult<Element> {
    element(py, Dim::D2, || {
        let beam = EulerFrame2D::new(e, area, inertia, rho, Default::default())?;
        Ok(Box::new(match shear {
            Some((g, shear_area)) => beam.with_shear(g, shear_area)?,
            None => beam,
        }))
    })
}

#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub fn frame3d(
    py: Python<'_>,
    e: f64,
    g: f64,
    area: f64,
    j: f64,
    iy: f64,
    iz: f64,
    rho: f64,
    orientation: [f64; 3],
    shear_areas: [Option<f64>; 2],
) -> PyResult<Element> {
    element(py, Dim::D3, || {
        let beam = EulerFrame3D::new(e, g, area, j, iy, iz, rho, orientation, Default::default())?;
        Ok(Box::new(beam.with_shear_areas(shear_areas)?))
    })
}

#[pyfunction]
pub fn shell(
    py: Python<'_>,
    e: f64,
    nu: f64,
    thickness: f64,
    rho: f64,
    axis: Option<[f64; 3]>,
) -> PyResult<Element> {
    element(py, Dim::D3, || {
        Ok(Box::new(Shell::new(e, nu, thickness, rho, axis)?))
    })
}

/// Uniaxial law without a model; the caller keeps its history.
#[pyclass(frozen, module = "mamut_engine._native")]
pub struct Law {
    inner: Box<dyn UniaxialLaw>,
}

#[pymethods]
impl Law {
    #[getter]
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    #[getter]
    fn initial_state(&self) -> Vec<f64> {
        self.inner.initial_state()
    }
    fn respond(
        &self,
        py: Python<'_>,
        strain: f64,
        state: Vec<f64>,
    ) -> PyResult<(f64, f64, Vec<f64>)> {
        call(py, || {
            let response = self.inner.respond(strain, &state)?;
            Ok((response.stress, response.tangent, response.trial_state))
        })
    }
}

fn law<T: UniaxialLaw + 'static>(
    py: Python<'_>,
    build: impl FnOnce() -> EResult<T> + Send,
) -> PyResult<Law> {
    call(py, || {
        Ok(Law {
            inner: Box::new(build()?),
        })
    })
}

#[pyfunction]
pub fn law_elastic(py: Python<'_>, e: f64) -> PyResult<Law> {
    law(py, || Elastic::new(e))
}

#[pyfunction]
pub fn law_cubic(py: Python<'_>, e: f64, c: f64) -> PyResult<Law> {
    law(py, || CubicElastic::new(e, c))
}

#[pyfunction]
pub fn law_steel(py: Python<'_>, e: f64, fy: f64, hardening: f64) -> PyResult<Law> {
    law(py, || SteelBilinearKinematic::new(e, fy, hardening))
}

#[pyfunction]
pub fn law_multilinear(py: Python<'_>, points: Vec<(f64, f64)>, mode: &str) -> PyResult<Law> {
    law(py, || {
        let mode = match mode {
            "both" => MultilinearMode::Both,
            "compression_only" => MultilinearMode::CompressionOnly,
            "tension_only" => MultilinearMode::TensionOnly,
            _ => {
                return Err(invalid(
                    "mode must be both, compression_only, or tension_only.",
                ))
            }
        };
        MultilinearElastic::new(points, mode)
    })
}

#[pyfunction]
pub fn law_kent_park(
    py: Python<'_>,
    fc: f64,
    hoop_ratio: f64,
    core_width: f64,
    hoop_spacing: f64,
) -> PyResult<Law> {
    law(py, || {
        KentPark::new(fc, hoop_ratio, core_width, hoop_spacing)
    })
}

/// Moments of a rectangular fiber section at each curvature, applied in order from rest
/// with a constant axial force. Returns `(axial strain, moment)` pairs.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub fn moment_curvature(
    py: Python<'_>,
    size: (f64, f64),
    strips: usize,
    concrete: (f64, f64, f64, f64),
    steel: (f64, f64, f64),
    bars: Vec<(f64, f64)>,
    axial_force: f64,
    curvatures: Vec<f64>,
) -> PyResult<Vec<(f64, f64)>> {
    call(py, || {
        use engine_contracts::SectionLaw;
        let (fc, rho_s, b_double_prime, s_h) = concrete;
        let (e, fy, b) = steel;
        let section = RectangleFiberBending::new(
            Dim::D2,
            RectangleFiberBendingParams {
                width: size.0,
                height: size.1,
                strip_count: strips,
                concrete: KentParkParams {
                    fc,
                    rho_s,
                    b_double_prime,
                    s_h,
                },
                steel: SteelBilinearKinematicParams { e, fy, b },
                bars: bars
                    .into_iter()
                    .map(|(area, y)| SteelBar { area, y })
                    .collect(),
            },
        )?;
        // Relative to the concrete capacity, so that the limit follows the section.
        let limit = 1e-9 * fc * size.0 * size.1;
        let mut state = section.initial_state();
        let mut strain = 0.0;
        let mut result = Vec::with_capacity(curvatures.len());
        for curvature in curvatures {
            let point = section.moment_at_constant_axial(
                axial_force,
                curvature,
                strain,
                &state,
                limit,
                32,
            )?;
            strain = point.axial_strain;
            state = point.trial_state;
            result.push((strain, point.moment));
        }
        Ok(result)
    })
}

/// Both halves of a symmetric matrix as triplets; keeps the lower one.
fn symmetric(order: usize, entries: &(Vec<usize>, Vec<usize>, Vec<Real>)) -> EResult<SymMatrix> {
    let (rows, columns, values) = entries;
    if rows.len() != values.len() || columns.len() != values.len() {
        return Err(invalid("rows, columns, and values need the same length."));
    }
    let triplets = |transposed: bool| -> EResult<SparseMatrix> {
        let lower: Vec<_> = rows
            .iter()
            .zip(columns)
            .zip(values)
            .filter_map(|((&row, &col), &value)| {
                let (row, col) = if transposed { (col, row) } else { (row, col) };
                (row >= col).then_some(Triplet { row, col, value })
            })
            .collect();
        SparseMatrix::from_triplets(order, order, &lower)
    };
    let (lower, upper) = (triplets(false)?, triplets(true)?);
    let largest = lower.values().iter().fold(0.0, |m: Real, v| m.max(v.abs()));
    let same = lower.row_offsets() == upper.row_offsets()
        && lower.column_indices() == upper.column_indices()
        && lower
            .values()
            .iter()
            .zip(upper.values())
            .all(|(a, b)| (a - b).abs() <= 1e-12 * largest);
    if !same {
        return Err(invalid(
            "The matrix must be symmetric, with both halves given.",
        ));
    }
    SymMatrix::from_lower(lower)
}

type Entries = (Vec<usize>, Vec<usize>, Vec<Real>);

/// Solves A x = b for each right-hand side.
#[pyfunction]
pub fn solve(
    py: Python<'_>,
    order: usize,
    matrix: Entries,
    loads: Vec<Vec<f64>>,
) -> PyResult<Vec<Vec<f64>>> {
    call(py, || {
        if loads.iter().any(|b| b.len() != order) {
            return Err(invalid("Each right-hand side needs one value per row."));
        }
        let factor = ReferenceBackend.factorize(&symmetric(order, &matrix)?)?;
        let columns = loads.len();
        let values = (0..order)
            .flat_map(|row| loads.iter().map(move |b| b[row]))
            .collect();
        let x = factor.solve(&DMat::new(order, columns, values)?)?;
        Ok((0..columns)
            .map(|c| (0..order).filter_map(|r| x.get(r, c)).collect())
            .collect())
    })
}

/// Lowest eigenvalues of K v = w M v and their vectors, one per row.
#[pyfunction]
pub fn lowest_modes(
    py: Python<'_>,
    order: usize,
    stiffness: Entries,
    mass: Entries,
    count: usize,
) -> PyResult<(Vec<f64>, Rows)> {
    call(py, || {
        let k = symmetric(order, &stiffness)?;
        let m = symmetric(order, &mass)?;
        let mut backend = ReferenceBackend;
        // As in the engine: the sparse route first, and the dense one if it cannot certify.
        let found = match backend.sparse_lowest_modes_with_check(
            &k,
            &m,
            ModeCount::Exactly(count),
            &mut || Ok(()),
        )? {
            Some(found) => found,
            None => backend.lowest_modes(&k, &m, count)?,
        };
        let vectors = (0..count)
            .map(|c| (0..order).filter_map(|r| found.vectors.get(r, c)).collect())
            .collect();
        Ok((found.eigenvalues, vectors))
    })
}

/// Name, symbol, and ratio to SI of each quantity in a system.
#[pyfunction]
pub fn unit_system(
    py: Python<'_>,
    system: &str,
) -> PyResult<Vec<(&'static str, String, f64, f64)>> {
    call(py, || {
        let system = UnitSystem::parse(system)?;
        Ok(QUANTITIES
            .iter()
            .map(|(name, dimension)| {
                let (numerator, denominator) = system.unit(*dimension).ratio();
                (*name, system.symbol(*dimension), numerator, denominator)
            })
            .collect())
    })
}

/// Reads a value such as `200 GPa` and returns it in the system.
#[pyfunction]
pub fn read_quantity(py: Python<'_>, text: &str, quantity: &str, system: &str) -> PyResult<f64> {
    call(py, || {
        let dimension = Dimension::named(quantity)
            .ok_or_else(|| invalid(&format!("Unknown quantity «{quantity}».")))?;
        UnitSystem::parse(system)?.read(text, dimension)
    })
}

/// Converts between two units of the same quantity.
#[pyfunction]
pub fn convert_units(py: Python<'_>, value: f64, unit: &str, to: &str) -> PyResult<f64> {
    call(py, || {
        UnitExpression::parse(unit)?.convert(value, UnitExpression::parse(to)?)
    })
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<Element>()?;
    module.add_class::<Law>()?;
    module.add_function(wrap_pyfunction!(truss, module)?)?;
    module.add_function(wrap_pyfunction!(frame2d, module)?)?;
    module.add_function(wrap_pyfunction!(frame3d, module)?)?;
    module.add_function(wrap_pyfunction!(shell, module)?)?;
    module.add_function(wrap_pyfunction!(law_elastic, module)?)?;
    module.add_function(wrap_pyfunction!(law_cubic, module)?)?;
    module.add_function(wrap_pyfunction!(law_steel, module)?)?;
    module.add_function(wrap_pyfunction!(law_multilinear, module)?)?;
    module.add_function(wrap_pyfunction!(law_kent_park, module)?)?;
    module.add_function(wrap_pyfunction!(moment_curvature, module)?)?;
    module.add_function(wrap_pyfunction!(solve, module)?)?;
    module.add_function(wrap_pyfunction!(lowest_modes, module)?)?;
    module.add_function(wrap_pyfunction!(unit_system, module)?)?;
    module.add_function(wrap_pyfunction!(read_quantity, module)?)?;
    module.add_function(wrap_pyfunction!(convert_units, module)?)?;
    Ok(())
}
