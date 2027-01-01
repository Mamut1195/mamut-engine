//! Masonry walls: plain, reinforced, and confined, and infills of frames.
//!
//! Each file answers one question and can be used alone:
//!
//! | Module | Question |
//! | --- | --- |
//! | [`bending`] | Axial force and moment that a wall without bars resists. |
//! | [`slender`] | How much its height takes from a wall that bends out of its plane. |
//! | [`pier`] | Shear in the plane, by mode of failure. |
//! | [`confinement`] | Forces of the concrete ties once the masonry cracks along its diagonal. |
//! | [`stiffness`] | Stiffness in the plane, solid or with openings. |
//! | [`floors`] | Which part of the lateral load each wall of a building takes. |
//! | [`building`] | Whether each wall of a whole building resists, and how it fails. |
//! | [`infill`] | Diagonal strut of an infill and what it does to its frame. |
//! | [`arching`] | Pressure that a wall resists as an arch between supports. |
//! | [`yield_line`] | Pressure that a panel held on one to four sides resists. |
//! | [`mechanism`] | Acceleration and displacement that overturn a wall. |
//!
//! A wall with bars, or with concrete ties at its ends, is a [`Section`](crate::section::Section)
//! like any other: masonry is the curve of its outline, and each tie a region with its own.
//! Strengths, friction, and every factor come from the caller. Compression is a positive
//! magnitude in these modules, except in [`bending`], which follows
//! [`section`](crate::section).
//!
//! ```
//! use engine_design::section::*;
//! // Confined wall of 3 m, 0.12 m thick, with a tie of 0.15 m at each end. Illustrative values.
//! let (length, thickness, tie) = (3.0, 0.12, 0.15);
//! let end = |y: f64| Shape::polygon(vec![
//!     [y - tie / 2.0, -thickness / 2.0], [y + tie / 2.0, -thickness / 2.0],
//!     [y + tie / 2.0, thickness / 2.0], [y - tie / 2.0, thickness / 2.0],
//! ]);
//! let concrete = Concrete::parabola(15e6, 0.002, 2.0)?;
//! let y = (length - tie) / 2.0;
//! let bars = [-y, y].map(|y| Bar { y, z: 0.0, area: 4.0 * 71e-6 });
//! let wall = Section::new(Shape::rectangle(thickness, length)?, Concrete::parabola(3e6, 0.002, 2.0)?)
//!     .with_region(end(-y)?, concrete.clone())?
//!     .with_region(end(y)?, concrete)?
//!     .with_bars(bars.to_vec(), Steel::elastic_plastic(200e9, 420e6)?)?;
//! let limits = StrainLimits { crushing: 0.003, uniform: None, steel: None };
//! let strength = SectionStrength::new(wall, limits, Reduction::none())?;
//! let bent = strength.moment_strength(-200e3, [0.0, 1.0])?.expect("it resists the weight");
//! assert!(bent.force[2] > 200e3 * 1.3 + 284e-6 * 420e6 * 2.6);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
pub mod arching;
pub mod bending;
pub mod building;
pub mod confinement;
pub mod demand;
pub mod floors;
pub mod infill;
pub mod mechanism;
pub mod pier;
pub mod slender;
pub mod stiffness;
pub mod yield_line;

use crate::{finite, invalid};
use engine_core::{EResult, Real};

/// A value that can be zero but not negative.
fn magnitude(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? < 0.0 {
        return Err(invalid(format!("{name} cannot be negative.")));
    }
    Ok(value)
}

/// Place and value of the least `f` between two ends: the best of some samples, then a golden
/// section around it. It finds the least of a function with one valley, and of one with more
/// when the samples tell them apart.
fn least(f: impl Fn(Real) -> Real, [from, to]: [Real; 2]) -> (Real, Real) {
    const SAMPLES: usize = 64;
    const GOLDEN: Real = 0.618_033_988_749_894_9;
    let at = |i: usize| from + (to - from) * i as Real / SAMPLES as Real;
    let mut best = (from, f(from));
    let mut index = 0;
    for i in 1..=SAMPLES {
        let value = f(at(i));
        if value < best.1 {
            best = (at(i), value);
            index = i;
        }
    }
    let (mut low, mut high) = (at(index.saturating_sub(1)), at((index + 1).min(SAMPLES)));
    for _ in 0..80 {
        let step = GOLDEN * (high - low);
        let (a, b) = (high - step, low + step);
        let (fa, fb) = (f(a), f(b));
        for (x, value) in [(a, fa), (b, fb)] {
            if value < best.1 {
                best = (x, value);
            }
        }
        if fa < fb {
            high = b;
        } else {
            low = a;
        }
    }
    best
}
