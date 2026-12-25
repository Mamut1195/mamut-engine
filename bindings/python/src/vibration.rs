//! Records, comfort, and fatigue for Python, from `engine-analysis`.
//!
//! Only converts arguments and results.
use super::parts::call;
use engine_analysis::dynamics::comfort;
use engine_analysis::dynamics::fatigue::{self, BelowCurve, Cycle, SnCurve};
use engine_analysis::dynamics::random::peak_factor;
use engine_analysis::dynamics::response_spectrum::{broaden, response_spectrum};
use pyo3::prelude::*;

/// Period, displacement, velocity, acceleration, and pseudo-acceleration.
type Point = (f64, f64, f64, f64, f64);
/// Range, mean, count, and both ends.
type CycleValues = (f64, f64, f64, [usize; 2]);

fn cycles(values: Vec<CycleValues>) -> Vec<Cycle> {
    let cycle = |(range, mean, count, ends)| Cycle {
        range,
        mean,
        count,
        ends,
    };
    values.into_iter().map(cycle).collect()
}

fn curve(points: Vec<[f64; 2]>, extend: bool) -> engine_core::EResult<SnCurve> {
    let below = if extend {
        BelowCurve::Extend
    } else {
        BelowCurve::NoDamage
    };
    SnCurve::new(points, below)
}

#[pyfunction]
pub fn vibration_spectrum(
    py: Python<'_>,
    record: Vec<f64>,
    time_step: f64,
    periods: Vec<f64>,
    damping: f64,
) -> PyResult<Vec<Point>> {
    let found = call(py, || {
        response_spectrum(&record, time_step, &periods, damping)
    })?;
    let point = found.iter().map(|p| {
        (
            p.period,
            p.displacement,
            p.velocity,
            p.acceleration,
            p.pseudo_acceleration,
        )
    });
    Ok(point.collect())
}

#[pyfunction]
pub fn vibration_broaden(
    py: Python<'_>,
    periods: Vec<f64>,
    values: Vec<f64>,
    fraction: f64,
) -> PyResult<Vec<f64>> {
    call(py, || broaden(&periods, &values, fraction))
}

#[pyfunction]
pub fn vibration_rms(py: Python<'_>, values: Vec<f64>) -> PyResult<f64> {
    call(py, || comfort::rms(&values))
}

#[pyfunction]
pub fn vibration_running_rms(
    py: Python<'_>,
    values: Vec<f64>,
    time_step: f64,
    window: f64,
) -> PyResult<Vec<f64>> {
    call(py, || comfort::running_rms(&values, time_step, window))
}

#[pyfunction]
pub fn vibration_dose(py: Python<'_>, values: Vec<f64>, time_step: f64) -> PyResult<f64> {
    call(py, || comfort::vibration_dose(&values, time_step))
}

#[pyfunction]
pub fn vibration_peak_factor(py: Python<'_>, frequency: f64, duration: f64) -> PyResult<f64> {
    call(py, || peak_factor(frequency, duration))
}

#[pyfunction]
pub fn fatigue_rainflow(py: Python<'_>, history: Vec<f64>) -> PyResult<Vec<CycleValues>> {
    let found = call(py, || fatigue::rainflow(&history))?;
    let found = found.iter().map(|c| (c.range, c.mean, c.count, c.ends));
    Ok(found.collect())
}

/// Cycles until failure of each range; `None` without damage.
#[pyfunction]
pub fn fatigue_cycles(
    py: Python<'_>,
    points: Vec<[f64; 2]>,
    extend: bool,
    ranges: Vec<f64>,
) -> PyResult<Vec<Option<f64>>> {
    let curve = call(py, || curve(points, extend))?;
    Ok(ranges.into_iter().map(|r| curve.cycles(r)).collect())
}

#[pyfunction]
pub fn fatigue_damage(
    py: Python<'_>,
    points: Vec<[f64; 2]>,
    extend: bool,
    counted: Vec<CycleValues>,
) -> PyResult<f64> {
    call(py, || curve(points, extend)?.damage(&cycles(counted)))
}

#[pyfunction]
pub fn fatigue_equivalent(py: Python<'_>, counted: Vec<CycleValues>, slope: f64) -> PyResult<f64> {
    call(py, || fatigue::equivalent_range(&cycles(counted), slope))
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(vibration_spectrum, module)?)?;
    module.add_function(wrap_pyfunction!(vibration_broaden, module)?)?;
    module.add_function(wrap_pyfunction!(vibration_rms, module)?)?;
    module.add_function(wrap_pyfunction!(vibration_running_rms, module)?)?;
    module.add_function(wrap_pyfunction!(vibration_dose, module)?)?;
    module.add_function(wrap_pyfunction!(vibration_peak_factor, module)?)?;
    module.add_function(wrap_pyfunction!(fatigue_rainflow, module)?)?;
    module.add_function(wrap_pyfunction!(fatigue_cycles, module)?)?;
    module.add_function(wrap_pyfunction!(fatigue_damage, module)?)?;
    module.add_function(wrap_pyfunction!(fatigue_equivalent, module)?)?;
    Ok(())
}
