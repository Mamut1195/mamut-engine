#![forbid(unsafe_code)]
//! Design mechanics shared by every code of practice.
//!
//! This crate answers how much a part resists. It does not know which forces reach it, so it
//! does not depend on the analysis, and it does not decide whether a part is acceptable, so
//! it names no code and carries none of its coefficients: material curves, strain limits, and
//! reductions come from the caller. SI units; tension is positive.
//!
//! [`section`] gives the axial and biaxial bending strength of reinforced concrete sections,
//! their cracked state under service loads, and the curve of confined concrete. [`shear`]
//! gives the strength to shear and torsion of their webs. [`member`] turns the curvatures of a
//! member into deflections and adds the moments of a slender one. [`capacity`] gives the shear of
//! members and joints whose neighbors have yielded. [`struts`] gives the
//! strength of deep parts, such as low walls, as a truss. [`slab`] gives the bars that a slab
//! needs for its moments and torsion. [`punching`] gives the control perimeter of a column in a
//! slab or footing and the punching shear stress on it. [`steel`] gives the properties, the
//! buckling, and the strength of thin-walled steel members. [`masonry`] gives the strength and
//! stiffness of masonry walls and infills, in their plane and out of it. [`composite`] gives the
//! stresses of sections of several materials that are built by stages.
#![deny(missing_docs)]

use engine_core::{EResult, EngineError, Real};

pub mod capacity;
pub mod composite;
pub mod masonry;
pub mod member;
pub mod punching;
pub mod section;
pub mod shear;
pub mod slab;
pub mod steel;
pub mod struts;

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message.into())
}

fn finite(value: Real, name: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("{name} must be finite."),
        ))
    }
}

fn positive(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? > 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{name} must be strictly positive.")))
    }
}
