//! Deflections and slender members for Python, from `engine-design`.
//!
//! Only converts arguments and results.
use super::parts::{call, invalid};
use engine_design::member::{deflections, slender_moments, Piece, Reference, Slender};
use pyo3::prelude::*;

type Pieces = Vec<(f64, f64, [f64; 3])>;
/// Length, stiffness, compression, and bow.
type SlenderValues = (f64, f64, f64, f64);

fn as_pieces(pieces: Pieces) -> Vec<Piece> {
    let piece = |(from, to, values)| Piece { from, to, values };
    pieces.into_iter().map(piece).collect()
}

fn as_slender((length, stiffness, compression, bow): SlenderValues) -> Slender {
    Slender {
        length,
        stiffness,
        compression,
        bow,
    }
}

#[pyfunction]
pub fn member_deflections(py: Python<'_>, pieces: Pieces, reference: String) -> PyResult<Vec<f64>> {
    call(py, || {
        let reference = match reference.as_str() {
            "chord" => Reference::Chord,
            "start" => Reference::Start,
            "end" => Reference::End,
            _ => return Err(invalid("The reference is chord, start, or end.")),
        };
        deflections(&as_pieces(pieces), reference)
    })
}

#[pyfunction]
pub fn member_buckling_load(py: Python<'_>, member: SlenderValues) -> PyResult<f64> {
    call(py, || as_slender(member).buckling_load())
}

/// Added moments in the middle and at the end of each piece.
#[pyfunction]
pub fn member_slender(
    py: Python<'_>,
    pieces: Pieces,
    member: SlenderValues,
) -> PyResult<Vec<(f64, f64)>> {
    let added = call(py, || {
        slender_moments(&as_pieces(pieces), &as_slender(member))
    })?;
    Ok(added.into_iter().map(|a| (a.middle, a.end)).collect())
}

#[pyfunction]
pub fn member_bow_moment(py: Python<'_>, at: f64, member: SlenderValues) -> PyResult<f64> {
    call(py, || as_slender(member).bow_moment(at))
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(member_deflections, module)?)?;
    module.add_function(wrap_pyfunction!(member_buckling_load, module)?)?;
    module.add_function(wrap_pyfunction!(member_slender, module)?)?;
    module.add_function(wrap_pyfunction!(member_bow_moment, module)?)
}
