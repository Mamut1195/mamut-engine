//! Axial force and bending of masonry without bars, about any axis.
//!
//! The work is that of [`crate::section`]: any outline, holes, zones of different masonry, and
//! any curve. Masonry here has no tension, so it resists a moment only with compression, and
//! at most until its resultant reaches the edge. For a wall that is not to crack, compare
//! [`Shape::elastic_stresses`](crate::section::Shape::elastic_stresses) with the bond of its
//! joints instead.
//!
//! ```
//! use engine_design::masonry::bending;
//! use engine_design::section::*;
//! // Wall of 2 m by 0.2 m with a uniform block of 2 MPa over the whole compressed depth.
//! let wall = Section::new(Shape::rectangle(0.2, 2.0)?, Concrete::block(2e6, 1.0)?);
//! let limits = StrainLimits { crushing: 0.003, uniform: None, steel: None };
//! let strength = bending::unreinforced(wall, limits)?;
//! let bent = strength.moment_strength(-100e3, [0.0, 1.0])?.expect("less than crushing");
//! // N/2 (L − N/(σ t)).
//! assert!((bent.force[2] - 50e3 * (2.0 - 0.25)).abs() < 1.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::invalid;
use crate::section::{Bar, Reduction, Section, SectionStrength, Steel, StrainLimits};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Share of the area, and stress in Pa, of the bar that stands for no bars. Its force is that
/// of 0.001 Pa over the wall, about a billionth of what masonry resists.
const TRACE: (Real, Real) = (1e-9, 1e6);

/// Strength of a section without bars, with the signs of [`SectionStrength`]: compression is
/// negative.
///
/// [`SectionStrength`] needs some tension to search from, so the section gets a bar with a
/// billionth of its strength. Tension, or a resultant outside the outline, gives a utilization
/// of millions. Codes that reduce masonry pass curves already reduced.
///
/// # Errors
/// Those of [`SectionStrength::new`], and `ENG-E-0010` for a section that already has bars or
/// a limit for the strain of steel.
pub fn unreinforced(section: Section, limits: StrainLimits) -> EResult<SectionStrength> {
    if section.bars().len() > 0 {
        return Err(invalid(
            "This section has bars: use SectionStrength::new instead.",
        ));
    }
    if limits.steel.is_some() {
        return Err(invalid(
            "Masonry without bars has no steel strain limit: leave it empty.",
        ));
    }
    let shape = section.shape();
    let properties = shape.properties();
    let [y, z] = properties.centroid;
    // Some of the area is closer to the centroid than the radius of gyration.
    let gyration = math::sqrt((properties.iy + properties.iz) / properties.area);
    let around = (0..=400).flat_map(|ring| {
        (0..if ring == 0 { 1 } else { 180 }).map(move |i| {
            let (sine, cosine) = math::sin_cos(2.0 * PI * i as Real / 180.0);
            let radius = gyration * ring as Real / 400.0;
            [y + radius * cosine, z + radius * sine]
        })
    });
    let mut inside = around.filter(|p| shape.contains(*p));
    let Some([y, z]) = inside.next() else {
        return Err(invalid("The walls of this section are too thin for it."));
    };
    let (share, stress) = TRACE;
    let trace = Bar {
        y,
        z,
        area: share * properties.area,
    };
    let steel = Steel::elastic_plastic(1e3 * stress, stress)?;
    SectionStrength::new(
        section.with_bars(vec![trace], steel)?,
        limits,
        Reduction::none(),
    )
}
