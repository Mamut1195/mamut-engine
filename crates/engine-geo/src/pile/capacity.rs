//! Ultimate axial resistance of a pile by layers.
//!
//! Every method gives the same two things: the unit resistance of the shaft along the depth, as
//! [`Friction`] pieces, and the unit resistance of the toe, Pa. So each layer can use the method
//! that suits it, and methods can be compared with the same [`Shaft`]:
//!
//! - [`total_stress`]: the α method, for clay without drainage, and `Nc·su` at the toe.
//! - [`effective_stress`]: the β method, for sand and for clay in the long term, and `Nq·σ'v`.
//! - [`spt`]: Meyerhof (1976) and Brown (2001), from standard penetration tests.
//! - [`cpt`]: Eslami and Fellenius (1997), and Nottingham and Schmertmann (1975), from cone tests.
//!
//! The caller chooses α, β, Nc, Nq, and limits. A correlation with an author carries its own.
//! Resistances are ultimate, without safety factors.
//!
//! ```
//! use engine_geo::pile::capacity::*;
//! // Square pile of 0.356 m in three clays, 17.5 m deep (FHWA NHI-05-042, F.2.4.1).
//! let shaft = Shaft::new(4.0 * 0.356, vec![
//!     Friction::uniform([0.0, 5.5], 33e3),
//!     Friction::uniform([5.5, 15.0], 85e3),
//!     Friction::uniform([15.0, 17.5], 67e3),
//! ])?;
//! let area = 0.356 * 0.356;
//! let toe = area * total_stress::toe(159e3, 9.0)?;
//! let pile = Capacity::new(&shaft, &shaft, toe, 0.0)?;
//! assert!((pile.compression - 1830e3).abs() < 2e3);
//! assert!((pile.tension - 1648e3).abs() < 2e3);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::check::{finite, invalid, non_negative, positive};
use engine_core::{EResult, Real};

pub mod cpt;
pub mod effective_stress;
pub mod spt;
pub mod total_stress;

/// Unit shaft resistance that varies linearly between two depths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Friction {
    /// Depths of the top and of the bottom, m.
    pub depths: [Real; 2],
    /// Unit resistance at both, Pa.
    pub resistance: [Real; 2],
}

impl Friction {
    /// The same resistance between two depths.
    #[must_use]
    pub const fn uniform(depths: [Real; 2], resistance: Real) -> Self {
        Self {
            depths,
            resistance: [resistance; 2],
        }
    }

    /// `∫ τ dz` from its top to `depth`, N/m, zero above it and the whole below it.
    fn above(&self, depth: Real) -> Real {
        let [top, bottom] = self.depths;
        let height = depth.min(bottom) - top;
        if height <= 0.0 {
            return 0.0;
        }
        let [first, last] = self.resistance;
        let slope = (last - first) / (bottom - top);
        height * (first + 0.5 * slope * height)
    }
}

/// Unit resistances along a shaft of constant perimeter.
#[derive(Clone, Debug, PartialEq)]
pub struct Shaft {
    perimeter: Real,
    pieces: Vec<Friction>,
}

impl Shaft {
    /// Pieces in order of depth. A gap between two of them has no resistance, as in a cased or
    /// scoured length. For an H pile the caller chooses the perimeter that slides.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for a perimeter or a height that
    /// is not positive, a negative depth or resistance, or pieces that overlap.
    pub fn new(perimeter: Real, pieces: Vec<Friction>) -> EResult<Self> {
        positive(perimeter, "shaft perimeter (m)")?;
        let mut reached = 0.0;
        for (index, piece) in pieces.iter().enumerate() {
            let [top, bottom] = piece.depths;
            finite(top, "top of a shaft piece (m)")?;
            finite(bottom, "bottom of a shaft piece (m)")?;
            if top < reached || bottom <= top {
                return Err(invalid(format!(
                    "shaft piece {index} goes from {top} m to {bottom} m, but it must start at {reached} m or below and end deeper than it starts."
                )));
            }
            for value in piece.resistance {
                non_negative(value, "unit shaft resistance (Pa)")?;
            }
            reached = bottom;
        }
        let shaft = Self { perimeter, pieces };
        finite(shaft.resistance(), "shaft resistance (N)")?;
        Ok(shaft)
    }

    /// Pieces, from the top.
    #[must_use]
    pub fn pieces(&self) -> &[Friction] {
        &self.pieces
    }

    /// Resistance of the shaft above `depth`, N.
    #[must_use]
    pub fn above(&self, depth: Real) -> Real {
        self.perimeter * self.pieces.iter().map(|p| p.above(depth)).sum::<Real>()
    }

    /// Resistance of the whole shaft, N.
    #[must_use]
    pub fn resistance(&self) -> Real {
        self.above(Real::INFINITY)
    }

    /// Depth of the last piece, m; zero without pieces.
    #[must_use]
    pub fn bottom(&self) -> Real {
        self.pieces.last().map_or(0.0, |piece| piece.depths[1])
    }
}

/// Ultimate resistance of a pile, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capacity {
    /// Shaft in compression.
    pub shaft: Real,
    /// Toe.
    pub toe: Real,
    /// Shaft in tension.
    pub shaft_in_tension: Real,
    /// Weight of the pile that is counted.
    pub weight: Real,
    /// Largest load pushing the head: `shaft + toe − weight`.
    pub compression: Real,
    /// Largest load pulling the head: `shaft_in_tension + weight`. The toe does not pull.
    pub tension: Real,
}

impl Capacity {
    /// Adds up the shaft, the toe, N, and the weight, N, of [`effective_weight`].
    ///
    /// Many hand methods leave the weight out in compression, because it is close to that of the
    /// ground it replaces: give zero to do the same.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a negative toe or weight.
    pub fn new(compression: &Shaft, tension: &Shaft, toe: Real, weight: Real) -> EResult<Self> {
        non_negative(toe, "toe resistance (N)")?;
        non_negative(weight, "pile weight (N)")?;
        let (shaft, shaft_in_tension) = (compression.resistance(), tension.resistance());
        Ok(Self {
            shaft,
            toe,
            shaft_in_tension,
            weight,
            compression: finite(shaft + toe - weight, "compression capacity (N)")?,
            tension: finite(shaft_in_tension + weight, "tension capacity (N)")?,
        })
    }
}

/// Weight of a vertical pile less the push of still water, N: `A·(γ·L − γw·(L − zw))`.
///
/// `water` is the depth of the water table below the head, m, or `None` without water.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for an area, length, or unit weight
/// that is not positive, a negative water depth, or a pile that floats.
pub fn effective_weight(
    area: Real,
    length: Real,
    unit_weight: Real,
    water: Option<Water>,
) -> EResult<Real> {
    positive(area, "pile area (m²)")?;
    positive(length, "pile length (m)")?;
    positive(unit_weight, "pile unit weight (N/m³)")?;
    let mut column = unit_weight * length;
    if let Some(water) = water {
        non_negative(water.depth, "water depth (m)")?;
        positive(water.unit_weight, "water unit weight (N/m³)")?;
        column -= water.unit_weight * (length - water.depth).max(0.0);
    }
    if column < 0.0 {
        return Err(invalid(
            "the pile weighs less than the water it displaces; check the unit weights.",
        ));
    }
    finite(area * column, "pile weight (N)")
}

/// Still ground water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    /// Depth of its surface, m.
    pub depth: Real,
    /// Unit weight, N/m³.
    pub unit_weight: Real,
}
