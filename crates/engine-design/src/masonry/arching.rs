//! Pressure that a plain wall resists out of its plane as an arch between supports that do
//! not let it grow.
//!
//! The wall cracks in the middle and at both supports, and its two halves lean on each other.
//! The thrust between the contacts gives the resistance, `8 H r / L²`, with the rise `r` that
//! the deflection leaves. The rise is lost as the masonry shortens, as a gap closes, and as
//! the supports give way. The wall fails when the contacts crush, or before, when more
//! deflection takes away more rise than the thrust it adds: a slender wall snaps through.
//!
//! It is unsafe if the thrust has nowhere to go: a wall below a light roof, or at the end of a
//! row of panels, does not arch. Check that the supports resist [`Arching::thrust`].
//!
//! ```
//! use engine_design::masonry::arching::Arch;
//! let wall = Arch {
//!     span: 2.6, thickness: 0.15, modulus: 2e9, stress: 3e6, centroid: 0.5,
//!     contact: Some(0.015), gap: 0.0, support: None,
//! };
//! let arch = wall.strength()?;
//! assert!((arch.thrust - 45e3).abs() < 1e-6 && !arch.snaps);
//! // Less than with rigid masonry: 8 × 45 kN/m × 0.135 m / (2.6 m)².
//! assert!(arch.pressure < 7189.3 && arch.pressure > 6000.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::{least, magnitude};
use crate::{invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Strip of wall between two supports, vertical or horizontal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arch {
    /// Distance between supports, m.
    pub span: Real,
    /// Thickness, m.
    pub thickness: Real,
    /// Modulus of elasticity along the span, Pa.
    pub modulus: Real,
    /// Mean compression of a contact when it crushes, Pa.
    pub stress: Real,
    /// Depth of the resultant of a contact over its depth: 0.5 for uniform stress, and a third
    /// for a triangle.
    pub centroid: Real,
    /// Depth of the contacts, m. `None` takes the depth that resists most, the upper bound of
    /// this method; tests are often below it, so codes ask for a shallow one.
    pub contact: Option<Real>,
    /// Gap to close before the wall touches its supports, m.
    pub gap: Real,
    /// Thrust per unit width that opens the supports 1 m, N/m²; `None` for rigid ones.
    pub support: Option<Real>,
}

/// Wall at its strength as an arch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arching {
    /// Uniform pressure, Pa.
    pub pressure: Real,
    /// Thrust on the supports per unit width, N/m.
    pub thrust: Real,
    /// Depth of the contacts, m.
    pub contact: Real,
    /// Deflection in the middle, m.
    pub deflection: Real,
    /// Whether it snaps through before its contacts crush.
    pub snaps: bool,
}

impl Arch {
    /// Strength under a uniform pressure. A gap too wide for the wall gives zero: it passes
    /// between its supports without arching.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strength(&self) -> EResult<Arching> {
        positive(self.span, "span (m)")?;
        positive(self.thickness, "wall thickness (m)")?;
        positive(self.modulus, "masonry modulus (Pa)")?;
        positive(self.stress, "contact stress (Pa)")?;
        magnitude(self.gap, "gap (m)")?;
        if positive(self.centroid, "centroid of the contact")? >= 1.0 {
            return Err(invalid(
                "The centroid of the contact is a share of its depth, below 1.",
            ));
        }
        if let Some(stiffness) = self.support {
            positive(stiffness, "support stiffness (N/m²)")?;
        }
        // Beyond this depth there is no rise.
        let deepest = self.thickness / (2.0 * self.centroid);
        let contact = match self.contact {
            Some(depth) if positive(depth, "contact depth (m)")? >= deepest => {
                return Err(invalid("The contacts leave no rise: reduce their depth."));
            }
            Some(depth) => depth,
            None => least(|x| -self.at(x).pressure, [0.0, deepest]).0,
        };
        Ok(self.at(contact))
    }

    /// Strongest state with a contact depth.
    fn at(&self, contact: Real) -> Arching {
        let rise = self.thickness - 2.0 * self.centroid * contact;
        // Each half is a rigid piece whose chord shortens: r² = r₀² − (L/2)(shortening).
        let half = self.span / 2.0;
        let start = rise * rise - half * self.gap;
        let give = self.support.map_or(0.0, |stiffness| contact / stiffness);
        let lost = half * (self.span / self.modulus + give);
        if start <= 0.0 || contact <= 0.0 {
            return Arching {
                pressure: 0.0,
                thrust: 0.0,
                contact,
                deflection: rise,
                snaps: true,
            };
        }
        // The most of σ √(start − lost σ).
        let peak = 2.0 * start / (3.0 * lost);
        let snaps = peak < self.stress;
        let stress = peak.min(self.stress);
        let left = math::sqrt(start - lost * stress);
        let thrust = stress * contact;
        Arching {
            pressure: 8.0 * thrust * left / (self.span * self.span),
            thrust,
            contact,
            deflection: rise - left,
            snaps,
        }
    }
}
