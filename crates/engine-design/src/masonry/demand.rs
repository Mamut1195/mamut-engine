//! Section of a wall, pier, or spandrel under the forces of an analysis that act together.
//!
//! [`super::pier`] gives the shear at which a wall fails. Here each mode is compared with its own
//! force at one section, with the shear span that its moment and its shear have there: sliding
//! and diagonal cracking with the shear, and toe crushing, rocking, and bending of bars with the
//! moment, so a section with moment and no shear is compared too.
//!
//! ```
//! use engine_design::masonry::demand::{Check, Section, SectionForces};
//! use engine_design::masonry::pier::{Joint, Masonry};
//! let section = Section { length: 1.2, thickness: 0.25 };
//! let masonry = Masonry {
//!     joint: Joint { cohesion: 0.2e6, friction: 0.5, limit: None },
//!     tension: 0.15e6, shape_factor: 1.5, crushing: 3e6,
//! };
//! let forces = SectionForces { compression: 90e3, shear: 20e3, moment: 27e3 };
//! let found = section.compare(&forces, &masonry, [1.0; 4], None)?;
//! let rocking = found.iter().find(|c| c.check == Check::Rocking).unwrap();
//! // N L / 2
//! assert!((rocking.strength - 54e3).abs() < 1e-6 && rocking.demand == 27e3);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::pier::{Axial, Ends, Masonry, Mode, Pier, Strengthening};
use crate::finite;
use engine_core::{EResult, Real};

/// Rectangular section, whose moment goes along its length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// Length in the plane of the wall, m: the height of a spandrel.
    pub length: Real,
    /// Thickness, m.
    pub thickness: Real,
}

/// Forces that act at the same time, in the plane of the wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SectionForces {
    /// N; negative in tension.
    pub compression: Real,
    /// N, with any sign.
    pub shear: Real,
    /// About the middle of the length, N·m, with any sign.
    pub moment: Real,
}

/// What is compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Check {
    /// Axial force alone: the compression against crushing of the whole section, or a tension,
    /// which masonry without bars does not resist.
    Axial,
    /// Shear against sliding along a joint.
    Sliding,
    /// Shear against cracking along the diagonal.
    Diagonal,
    /// Moment against crushing of the compressed end.
    ToeCrushing,
    /// Moment against turning about the corner.
    Rocking,
    /// Moment against the section with its bars.
    Flexure,
}

/// A force and what resists it, N or N·m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Compared {
    /// The check.
    pub check: Check,
    /// Size of the force or moment.
    pub demand: Real,
    /// Its strength, with its factor; zero when nothing resists it.
    pub strength: Real,
}

impl Section {
    /// Shear that cracks the masonry along its diagonal with a compression, without ties, bars,
    /// or factors, N; the `diagonal` of [`Pier::modes`].
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn cracking(&self, compression: Real, masonry: &Masonry) -> EResult<Real> {
        let pier = Pier {
            length: self.length,
            thickness: self.thickness,
            height: self.length,
            ends: Ends::Fixed,
        };
        let axial = Axial {
            top: compression,
            weight: 0.0,
        };
        Ok(pier.modes(&axial, masonry)?.diagonal)
    }

    /// Compares the forces with every mode that the section has, in the order of [`Check`].
    ///
    /// `factors` and `added` are those of [`Pier::strengths`]. The axial check of a section
    /// without bars takes the factor of toe crushing.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn compare(
        &self,
        forces: &SectionForces,
        masonry: &Masonry,
        factors: [Real; 4],
        added: Option<&Strengthening<'_>>,
    ) -> EResult<Vec<Compared>> {
        let n = finite(forces.compression, "compression of the section (N)")?;
        let shear = finite(forces.shear, "shear of the section (N)")?.abs();
        let moment = finite(forces.moment, "moment of the section (N·m)")?.abs();
        let axial = Axial {
            top: n,
            weight: 0.0,
        };
        // A pier as tall as its shear span has this section at its base, and nothing at its top.
        let pier = |span: Real| Pier {
            length: self.length,
            thickness: self.thickness,
            height: if span > 0.0 { span } else { 1e-9 * self.length },
            ends: Ends::Span(span),
        };
        // With a span of 1 m, the shear is the moment.
        let bending = pier(1.0).strengths(&axial, masonry, factors, added)?;
        let of = |mode: Mode| bending.modes.iter().find(|m| m.0 == mode).map(|m| m.1);
        let mut found = Vec::with_capacity(5);
        let mut add = |check, demand, strength: Option<Real>| {
            if let Some(strength) = strength {
                found.push(Compared {
                    check,
                    demand,
                    strength,
                });
            }
        };
        let flexure = of(Mode::Flexure);
        match flexure {
            // Without any moment left, the axial force is past the strength of the section.
            Some(strength) if strength <= 0.0 => add(Check::Axial, n.abs(), Some(0.0)),
            Some(_) => {}
            None => {
                let crushing = masonry.crushing * self.length * self.thickness * factors[2];
                let resists = if n < 0.0 { 0.0 } else { crushing };
                add(Check::Axial, n.abs(), Some(resists));
            }
        }
        if shear > 0.0 {
            let plain = added.map(|added| Strengthening {
                section: None,
                ..*added
            });
            let shears =
                pier(moment / shear).strengths(&axial, masonry, factors, plain.as_ref())?;
            let of = |mode: Mode| shears.modes.iter().find(|m| m.0 == mode).map(|m| m.1);
            add(Check::Sliding, shear, of(Mode::Sliding));
            add(Check::Diagonal, shear, of(Mode::Diagonal));
        }
        add(Check::ToeCrushing, moment, of(Mode::ToeCrushing));
        add(Check::Rocking, moment, of(Mode::Rocking));
        add(Check::Flexure, moment, flexure);
        Ok(found)
    }
}
