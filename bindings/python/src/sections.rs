//! Strength and service state of reinforced concrete sections for Python, from
//! `engine-design`.
//!
//! Only converts arguments and results.
use super::parts::{call, invalid};
use engine_core::EResult;
use engine_design::section::{
    Bar, Bond, Concrete, Reduction, Section, SectionStrength, ServiceState, Shape, Steel,
    StrainLimits, StrengthPoint,
};
use pyo3::prelude::*;

type Points = Vec<(f64, f64)>;
type Bars = Vec<(f64, f64, f64)>;
/// Force, factor, angle, face strain, bar strain, and whether the cap governs.
type Point = ([f64; 3], f64, f64, f64, f64, bool);

fn point(p: StrengthPoint) -> Point {
    (
        p.force,
        p.factor,
        p.angle,
        p.face_strain,
        p.bar_strain,
        p.capped,
    )
}

fn corners(points: Points) -> Vec<[f64; 2]> {
    points.into_iter().map(|(y, z)| [y, z]).collect()
}

fn tuples(bars: impl IntoIterator<Item = Bar>) -> Bars {
    bars.into_iter().map(|b| (b.area, b.y, b.z)).collect()
}

/// Curve from its kind and its values.
fn concrete((kind, values): (String, Points)) -> EResult<Concrete> {
    match (kind.as_str(), values.as_slice()) {
        ("block", [(stress, ratio)]) => Concrete::block(*stress, *ratio),
        ("parabola", [(strength, peak), (exponent, _)]) => {
            Concrete::parabola(*strength, *peak, *exponent)
        }
        ("points", points) => Concrete::points(points),
        _ => Err(invalid("Unknown concrete curve.")),
    }
}

/// Concrete outline.
#[pyclass(frozen, module = "mamut_engine._native")]
pub struct SectionShape {
    pub(super) inner: Shape,
}

fn shape(py: Python<'_>, build: impl FnOnce() -> EResult<Shape> + Send) -> PyResult<SectionShape> {
    call(py, || Ok(SectionShape { inner: build()? }))
}

#[pymethods]
impl SectionShape {
    fn with_hole(&self, py: Python<'_>, points: Points) -> PyResult<Self> {
        shape(py, || self.inner.clone().with_hole(corners(points)))
    }
    fn centered(&self) -> Self {
        Self {
            inner: self.inner.clone().centered(),
        }
    }
    fn contains(&self, y: f64, z: f64) -> bool {
        self.inner.contains([y, z])
    }
    /// Area, centroid, Iy, Iz, Iyz, principal moments, and their angle.
    #[allow(clippy::type_complexity)]
    fn properties(&self) -> (f64, [f64; 2], f64, f64, f64, [f64; 2], f64) {
        let p = self.inner.properties();
        (p.area, p.centroid, p.iy, p.iz, p.iyz, p.principal, p.angle)
    }
}

#[pyfunction]
pub fn section_polygon(py: Python<'_>, points: Points) -> PyResult<SectionShape> {
    shape(py, || Shape::polygon(corners(points)))
}

#[pyfunction]
pub fn section_rectangle(py: Python<'_>, width: f64, height: f64) -> PyResult<SectionShape> {
    shape(py, || Shape::rectangle(width, height))
}

#[pyfunction]
pub fn section_circle(py: Python<'_>, diameter: f64) -> PyResult<SectionShape> {
    shape(py, || Shape::circle(diameter))
}

#[pyfunction]
pub fn bars_rectangle(
    py: Python<'_>,
    size: (f64, f64),
    cover: f64,
    along: (usize, usize),
    area: f64,
) -> PyResult<Bars> {
    call(py, || {
        Bar::rectangle(size.0, size.1, cover, along.0, along.1, area).map(tuples)
    })
}

#[pyfunction]
pub fn bars_circle(py: Python<'_>, radius: f64, count: usize, area: f64) -> PyResult<Bars> {
    call(py, || Bar::circle(radius, count, area).map(tuples))
}

/// Concrete zones and bars with their materials.
#[pyclass(frozen, module = "mamut_engine._native")]
pub struct SectionParts {
    inner: Section,
}

#[pymethods]
impl SectionParts {
    #[new]
    fn new(py: Python<'_>, shape: &SectionShape, material: (String, Points)) -> PyResult<Self> {
        let inner = call(py, || {
            Ok(Section::new(shape.inner.clone(), concrete(material)?))
        })?;
        Ok(Self { inner })
    }
    fn with_region(
        &self,
        py: Python<'_>,
        shape: &SectionShape,
        material: (String, Points),
    ) -> PyResult<Self> {
        let inner = call(py, || {
            let section = self.inner.clone();
            section.with_region(shape.inner.clone(), concrete(material)?)
        })?;
        Ok(Self { inner })
    }
    fn with_bars(&self, py: Python<'_>, bars: Bars, steel: Points) -> PyResult<Self> {
        let bars = bars.into_iter().map(|(area, y, z)| Bar { area, y, z });
        let bars: Vec<_> = bars.collect();
        let inner = call(py, || {
            self.inner.clone().with_bars(bars, Steel::points(&steel)?)
        })?;
        Ok(Self { inner })
    }
    fn centered(&self) -> Self {
        Self {
            inner: self.inner.clone().centered(),
        }
    }
    #[getter]
    fn shape(&self) -> SectionShape {
        SectionShape {
            inner: self.inner.shape().clone(),
        }
    }
    #[getter]
    fn bars(&self) -> Bars {
        tuples(self.inner.bars())
    }
    fn service_state(&self, py: Python<'_>, force: [f64; 3]) -> PyResult<SectionState> {
        let inner = call(py, || self.inner.service_state(force))?;
        Ok(SectionState { inner })
    }
    /// Spacing, stiffening, widths at the bar and at the face, ratio, cover, and diameter.
    #[allow(clippy::type_complexity)]
    fn cracks(
        &self,
        py: Python<'_>,
        state: &SectionState,
        bond: [f64; 7],
    ) -> PyResult<Option<(f64, f64, (f64, f64), f64, f64, f64)>> {
        let [depth, cover_factor, bond_factor, tensile_strength, modular_ratio, mean_tension, least_strain] =
            bond;
        let bond = Bond {
            depth,
            cover_factor,
            bond_factor,
            tensile_strength,
            modular_ratio,
            mean_tension,
            least_strain,
        };
        let found = call(py, || self.inner.cracks(&state.inner, &bond))?;
        Ok(found.map(|c| {
            let width = (c.width.bar, c.width.face);
            (c.spacing, c.stiffening, width, c.ratio, c.cover, c.diameter)
        }))
    }
}

/// Strains and stresses of a cracked section.
#[pyclass(frozen, module = "mamut_engine._native")]
pub struct SectionState {
    inner: ServiceState,
}

#[pymethods]
impl SectionState {
    /// Strains of the plane, angle, face and far strains, concrete stresses, and bars.
    #[allow(clippy::type_complexity)]
    fn values(&self) -> ([f64; 3], f64, f64, f64, Vec<f64>, Vec<[f64; 2]>) {
        let s = self.inner.clone();
        (
            s.strains,
            s.angle,
            s.face_strain,
            s.far_strain,
            s.concrete_stress,
            s.bars,
        )
    }
    /// At the bar and at the face.
    fn crack_width(&self, py: Python<'_>, spacing: f64, stiffening: f64) -> PyResult<(f64, f64)> {
        let width = call(py, || self.inner.crack_width(spacing, stiffening))?;
        Ok((width.bar, width.face))
    }
    fn stiffness(&self, force: [f64; 3]) -> Option<f64> {
        self.inner.stiffness(force)
    }
}

/// Section ready to give its strength.
#[pyclass(frozen, module = "mamut_engine._native")]
pub struct SectionCapacity {
    inner: SectionStrength,
}

#[pymethods]
impl SectionCapacity {
    /// `limits` are crushing, uniform, and steel.
    #[new]
    fn new(
        py: Python<'_>,
        section: &SectionParts,
        limits: (f64, Option<f64>, Option<f64>),
        factors: Points,
        compression_cap: f64,
    ) -> PyResult<Self> {
        let (crushing, uniform, steel) = limits;
        let limits = StrainLimits {
            crushing,
            uniform,
            steel,
        };
        let reduction = Reduction {
            factors,
            compression_cap,
        };
        let section = section.inner.clone();
        let inner = call(py, || SectionStrength::new(section, limits, reduction))?;
        Ok(Self { inner })
    }
    #[getter]
    fn pure_compression(&self) -> f64 {
        self.inner.pure_compression()
    }
    #[getter]
    fn pure_tension(&self) -> f64 {
        self.inner.pure_tension()
    }
    fn utilizations(&self, py: Python<'_>, demands: Vec<[f64; 3]>) -> PyResult<Vec<f64>> {
        call(py, || {
            demands
                .into_iter()
                .map(|d| self.inner.utilization(d))
                .collect()
        })
    }
    fn strength_along(&self, py: Python<'_>, demand: [f64; 3]) -> PyResult<Option<Point>> {
        call(py, || Ok(self.inner.strength_along(demand)?.map(point)))
    }
    fn moment_strength(
        &self,
        py: Python<'_>,
        axial: f64,
        direction: [f64; 2],
    ) -> PyResult<Option<Point>> {
        call(py, || {
            Ok(self.inner.moment_strength(axial, direction)?.map(point))
        })
    }
    fn curve(&self, py: Python<'_>, angle: f64, points: usize) -> PyResult<Vec<Point>> {
        call(py, || {
            let curve = self.inner.curve(angle, points)?;
            Ok(curve.into_iter().map(point).collect())
        })
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<SectionShape>()?;
    module.add_class::<SectionParts>()?;
    module.add_class::<SectionState>()?;
    module.add_class::<SectionCapacity>()?;
    module.add_function(wrap_pyfunction!(section_polygon, module)?)?;
    module.add_function(wrap_pyfunction!(section_rectangle, module)?)?;
    module.add_function(wrap_pyfunction!(section_circle, module)?)?;
    module.add_function(wrap_pyfunction!(bars_rectangle, module)?)?;
    module.add_function(wrap_pyfunction!(bars_circle, module)?)?;
    Ok(())
}
