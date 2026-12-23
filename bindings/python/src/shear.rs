//! Shear and torsion of reinforced concrete for Python, from `engine-design`.
//!
//! Only converts arguments and results.
use super::parts::call;
use super::sections::SectionShape;
use engine_design::shear::{combined, combined_both, Side, Stirrups, Struts, Tube, Web};
use pyo3::prelude::*;

/// Stress and cotangent.
type StrutValues = (f64, f64);
/// Area, legs, spacing, and strength.
type StirrupValues = (f64, usize, f64, f64);
/// Width, lever arm, concrete, and struts.
type WebValues = (f64, f64, f64, StrutValues);
/// Area, perimeter, and thickness.
type TubeValues = (f64, f64, f64);
type Four = (f64, f64, f64, f64);
/// Web, stirrups, and shear.
type SideValues = (WebValues, StirrupValues, f64);

fn as_struts((stress, cot): StrutValues) -> Struts {
    Struts { stress, cot }
}

fn as_stirrups((area, legs, spacing, strength): StirrupValues) -> Stirrups {
    Stirrups {
        area,
        legs,
        spacing,
        strength,
    }
}

fn as_web((width, lever_arm, concrete, values): WebValues) -> Web {
    Web {
        width,
        lever_arm,
        concrete,
        struts: as_struts(values),
    }
}

fn as_tube((area, perimeter, thickness): TubeValues) -> Tube {
    Tube {
        area,
        perimeter,
        thickness,
    }
}

/// Concrete, steel, crushing, and total.
#[pyfunction]
pub fn shear_strength(py: Python<'_>, web: WebValues, stirrups: StirrupValues) -> PyResult<Four> {
    let s = call(py, || as_web(web).strength(&as_stirrups(stirrups)))?;
    Ok((s.concrete, s.steel, s.crushing, s.total))
}

#[pyfunction]
pub fn shear_required(
    py: Python<'_>,
    web: WebValues,
    shear: f64,
    strength: f64,
) -> PyResult<Option<f64>> {
    call(py, || as_web(web).required_stirrups(shear, strength))
}

/// Cotangent that resists most between two limits.
#[pyfunction]
pub fn shear_strongest(
    py: Python<'_>,
    web: WebValues,
    stirrups: StirrupValues,
    range: [f64; 2],
) -> PyResult<f64> {
    let web = call(py, || as_web(web).strongest(&as_stirrups(stirrups), range))?;
    Ok(web.struts.cot)
}

#[pyfunction]
pub fn torsion_tube(py: Python<'_>, shape: &SectionShape, thickness: f64) -> PyResult<TubeValues> {
    let t = call(py, || Tube::inside(&shape.inner, thickness))?;
    Ok((t.area, t.perimeter, t.thickness))
}

/// Stirrups, longitudinal bars, crushing, and total; `bars` are their area and strength.
#[pyfunction]
pub fn torsion_strength(
    py: Python<'_>,
    tube: TubeValues,
    struts: StrutValues,
    stirrups: StirrupValues,
    bars: (f64, f64),
) -> PyResult<Four> {
    let s = call(py, || {
        as_tube(tube).strength(as_struts(struts), &as_stirrups(stirrups), bars.0, bars.1)
    })?;
    Ok((s.stirrups, s.longitudinal, s.crushing, s.total))
}

#[pyfunction]
pub fn torsion_cracking(py: Python<'_>, tube: TubeValues, tensile_stress: f64) -> PyResult<f64> {
    call(py, || as_tube(tube).cracking(tensile_stress))
}

/// Stirrups, struts, and longitudinal tension; `torsion` is a tube and its torque.
#[pyfunction]
pub fn shear_combined(
    py: Python<'_>,
    web: WebValues,
    stirrups: StirrupValues,
    shear: f64,
    torsion: Option<(TubeValues, f64)>,
) -> PyResult<(f64, f64, f64)> {
    let c = call(py, || {
        let torsion = torsion.map(|(values, torque)| (as_tube(values), torque));
        let torsion = torsion.as_ref().map(|(tube, torque)| (tube, *torque));
        combined(&as_web(web), &as_stirrups(stirrups), shear, torsion)
    })?;
    Ok((c.stirrups, c.struts, c.longitudinal))
}

/// The same shares with shear in two directions.
#[pyfunction]
pub fn shear_combined_both(
    py: Python<'_>,
    sides: [SideValues; 2],
    torsion: Option<(TubeValues, f64)>,
    exponent: f64,
) -> PyResult<(f64, f64, f64)> {
    let c = call(py, || {
        let [y, z] = sides.map(|(web, stirrups, shear)| Side {
            web: as_web(web),
            stirrups: as_stirrups(stirrups),
            shear,
        });
        let torsion = torsion.map(|(values, torque)| (as_tube(values), torque));
        let torsion = torsion.as_ref().map(|(tube, torque)| (tube, *torque));
        combined_both([&y, &z], torsion, exponent)
    })?;
    Ok((c.stirrups, c.struts, c.longitudinal))
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(shear_strength, module)?)?;
    module.add_function(wrap_pyfunction!(shear_required, module)?)?;
    module.add_function(wrap_pyfunction!(torsion_tube, module)?)?;
    module.add_function(wrap_pyfunction!(torsion_strength, module)?)?;
    module.add_function(wrap_pyfunction!(torsion_cracking, module)?)?;
    module.add_function(wrap_pyfunction!(shear_combined, module)?)?;
    module.add_function(wrap_pyfunction!(shear_combined_both, module)?)?;
    module.add_function(wrap_pyfunction!(shear_strongest, module)?)?;
    Ok(())
}
