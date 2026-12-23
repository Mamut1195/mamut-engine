//! Bars of slabs for Python, from `engine-design`.
//!
//! Only converts arguments and results.
use super::parts::call;
use engine_design::slab::{FaceMoments, Mesh, Moments};
use pyo3::prelude::*;

/// Moments along x and y, and torsion.
type MomentValues = (f64, f64, f64);
/// Moments of the bars of the positive and the negative face.
type FaceValues = ([f64; 2], [f64; 2]);

fn as_moments((x, y, xy): MomentValues) -> Moments {
    Moments { x, y, xy }
}

#[pyfunction]
pub fn slab_required(
    py: Python<'_>,
    angles: [f64; 2],
    moments: MomentValues,
) -> PyResult<FaceValues> {
    let found = call(py, || Mesh::new(angles)?.required(as_moments(moments)))?;
    Ok((found.positive, found.negative))
}

#[pyfunction]
pub fn slab_utilization(
    py: Python<'_>,
    angles: [f64; 2],
    moments: MomentValues,
    bars: FaceValues,
) -> PyResult<Option<f64>> {
    let (positive, negative) = bars;
    let bars = FaceMoments { positive, negative };
    call(py, || {
        Mesh::new(angles)?.utilization(as_moments(moments), bars)
    })
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(slab_required, module)?)?;
    module.add_function(wrap_pyfunction!(slab_utilization, module)?)
}
