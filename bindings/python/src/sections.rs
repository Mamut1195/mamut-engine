//! Strength of reinforced concrete sections for Python, from `engine-design`.
//!
//! Only converts arguments and results.
use super::parts::{call, invalid};
use engine_core::EResult;
use engine_design::section::{
    Bar, Concrete, Reduction, SectionStrength, Shape, Steel, StrainLimits, StrengthPoint,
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

fn tuples(bars: Vec<Bar>) -> Bars {
    bars.into_iter().map(|b| (b.area, b.y, b.z)).collect()
}

/// Concrete outline.
#[pyclass(frozen, module = "mamut_engine._native")]
pub struct SectionShape {
    inner: Shape,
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

/// Section ready to give its strength.
#[pyclass(frozen, module = "mamut_engine._native")]
pub struct SectionCapacity {
    inner: SectionStrength,
}

#[pymethods]
impl SectionCapacity {
    /// `concrete` is a kind with its values; `limits` are crushing, uniform, and steel.
    #[new]
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: Python<'_>,
        shape: &SectionShape,
        bars: Bars,
        concrete: (String, Points),
        steel: Points,
        limits: (f64, Option<f64>, Option<f64>),
        factors: Points,
        compression_cap: f64,
    ) -> PyResult<Self> {
        call(py, || {
            let (kind, values) = concrete;
            let concrete = match (kind.as_str(), values.as_slice()) {
                ("block", [(stress, ratio)]) => Concrete::block(*stress, *ratio)?,
                ("parabola", [(strength, peak), (exponent, _)]) => {
                    Concrete::parabola(*strength, *peak, *exponent)?
                }
                ("points", points) => Concrete::points(points)?,
                _ => return Err(invalid("Unknown concrete curve.")),
            };
            let bars = bars.into_iter().map(|(area, y, z)| Bar { area, y, z });
            let (crushing, uniform, steel_limit) = limits;
            let limits = StrainLimits {
                crushing,
                uniform,
                steel: steel_limit,
            };
            let reduction = Reduction {
                factors,
                compression_cap,
            };
            let steel = Steel::points(&steel)?;
            let shape = shape.inner.clone();
            Ok(Self {
                inner: SectionStrength::new(
                    shape,
                    bars.collect(),
                    concrete,
                    steel,
                    limits,
                    reduction,
                )?,
            })
        })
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
    module.add_class::<SectionCapacity>()?;
    module.add_function(wrap_pyfunction!(section_polygon, module)?)?;
    module.add_function(wrap_pyfunction!(section_rectangle, module)?)?;
    module.add_function(wrap_pyfunction!(section_circle, module)?)?;
    module.add_function(wrap_pyfunction!(bars_rectangle, module)?)?;
    module.add_function(wrap_pyfunction!(bars_circle, module)?)?;
    Ok(())
}
