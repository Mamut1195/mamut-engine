//! Struts and ties for Python, from `engine-design`.
//!
//! Only converts arguments and results.
use super::parts::call;
use engine_design::struts::{strut_width, NodeForce, Truss, TrussBar};
use pyo3::prelude::*;

/// Nodes, bars with their strengths in compression and tension, and supports.
type TrussValues = (
    Vec<[f64; 2]>,
    Vec<([usize; 2], f64, f64)>,
    Vec<(usize, [bool; 2])>,
);
/// Factor, forces, and reactions.
type Resisted = (f64, Vec<f64>, Vec<[f64; 2]>);

#[pyfunction]
pub fn truss_strength(
    py: Python<'_>,
    truss: TrussValues,
    fixed: Vec<NodeForce>,
    load: Vec<NodeForce>,
) -> PyResult<Option<Resisted>> {
    let (nodes, bars, supports) = truss;
    call(py, || {
        let bar = |(nodes, compression, tension)| TrussBar {
            nodes,
            compression,
            tension,
        };
        let truss = Truss::new(nodes, bars.into_iter().map(bar).collect(), supports)?;
        let strength = truss.strength(&fixed, &load)?;
        Ok(strength.map(|s| (s.factor, s.forces, s.reactions)))
    })
}

#[pyfunction]
pub fn truss_strut_width(py: Python<'_>, bearing: f64, tie: f64, angle: f64) -> PyResult<f64> {
    call(py, || strut_width(bearing, tie, angle))
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(truss_strength, module)?)?;
    module.add_function(wrap_pyfunction!(truss_strut_width, module)?)
}
