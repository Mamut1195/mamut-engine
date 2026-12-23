//! Capacity design: forces that reach a part when the members around it have yielded.
//!
//! A plastic hinge holds a moment that does not depend on the loads. With one at each end of a
//! member, equilibrium gives its shear; with those of the beams around a joint, the shear of
//! the joint. How strong the steel of a hinge is, and how much more the columns must resist
//! than the beams, change with each code, so the caller gives them.
//!
//! ```
//! use engine_design::capacity::*;
//! use engine_design::section::*;
//! // Illustrative values: they are not those of any code.
//! let section = Section::new(Shape::rectangle(0.3, 0.6)?, Concrete::block(21e6, 0.85)?)
//!     .with_bars(Bar::rectangle(0.3, 0.6, 0.06, 3, 2, 5e-4)?, Steel::elastic_plastic(200e9, 525e6)?)?;
//! let limits = StrainLimits { crushing: 0.003, uniform: None, steel: None };
//! let hinge = Hinge::new(section, limits, 1.0)?;
//! let yielded = hinge.at(0.0, [0.0, 1.0])?.expect("it resists no axial force");
//! let shear = sway_shear([yielded.moment; 2], 5.4)?;
//! assert!((shear - 2.0 * yielded.moment / 5.4).abs() < 1e-9);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::section::{Reduction, Section, SectionStrength, StrainLimits};
use crate::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// Section that has yielded, with the likely strength of its materials.
#[derive(Clone, Debug)]
pub struct Hinge {
    strength: SectionStrength,
    factor: Real,
}

/// Forces that a hinge holds in one direction of bending.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Yielded {
    /// Moment, N·m, positive.
    pub moment: Real,
    /// Resultant of the bars in tension, N.
    pub tension: Real,
    /// Resultant of the concrete and the bars in compression, N, positive.
    pub compression: Real,
}

impl Hinge {
    /// Hinge of a section whose curves already have the likely strength of the materials.
    /// `factor` multiplies its forces, for codes that amplify the moment instead.
    ///
    /// # Errors
    /// Those of [`SectionStrength::new`], and `ENG-E-0010` for a factor that is not positive.
    pub fn new(section: Section, limits: StrainLimits, factor: Real) -> EResult<Self> {
        Ok(Self {
            strength: SectionStrength::new(section, limits, Reduction::none())?,
            factor: positive(factor, "hinge factor")?,
        })
    }

    /// Moment about the axis `[My, Mz]` with an axial force, N, tension positive. `None` when
    /// the section does not resist the axial force.
    ///
    /// # Errors
    /// Those of [`SectionStrength::moment_strength`].
    pub fn at(&self, axial: Real, direction: [Real; 2]) -> EResult<Option<Yielded>> {
        let point = self.strength.moment_strength(axial, direction)?;
        Ok(point.map(|point| {
            let tension = self.strength.bar_tension(&point);
            Yielded {
                moment: self.factor * engine_core::math::hypot(point.force[1], point.force[2]),
                tension: self.factor * tension,
                compression: self.factor * (tension - point.force[0]),
            }
        }))
    }
}

/// Shear, N, that hinges with these moments cause at both ends of a member that sways, by
/// equilibrium. `length` is the distance between them, m. The loads along the member add the
/// shear that they would cause in it simply supported.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn sway_shear(moments: [Real; 2], length: Real) -> EResult<Real> {
    for moment in moments {
        if finite(moment, "hinge moment (N·m)")? < 0.0 {
            return Err(invalid("Hinge moments are magnitudes."));
        }
    }
    Ok((moments[0] + moments[1]) / positive(length, "length (m)")?)
}

/// Horizontal shear inside a joint, N, with hinges in its beams.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointShear {
    /// Sum of the chords of the beams that push the joint the same way.
    pub chords: Real,
    /// Shear of the columns, which relieves the joint.
    pub columns: Real,
    /// Shear of the joint: the difference.
    pub total: Real,
}

/// Shear of a joint from its beams, one [`Yielded`] on each side.
///
/// `heights` are those of the columns above and below, m, bent to zero moment at the middle.
/// The larger chord of each beam counts, which is safe when it has an axial force.
///
/// # Errors
/// `ENG-E-0010` without columns or with a height that is not positive.
pub fn joint_shear(beams: &[Yielded], heights: &[Real]) -> EResult<JointShear> {
    if heights.is_empty() {
        return Err(invalid("A joint needs at least one column."));
    }
    let mut arm = 0.0;
    for height in heights {
        arm += positive(*height, "column height (m)")? / 2.0;
    }
    let chords: Real = beams.iter().map(|b| b.tension.max(b.compression)).sum();
    let columns = beams.iter().map(|b| b.moment).sum::<Real>() / arm;
    Ok(JointShear {
        chords,
        columns,
        total: (chords - columns).max(0.0),
    })
}
