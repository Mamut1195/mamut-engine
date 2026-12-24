//! Bending of slabs with bars in two directions: what the bars need to resist the moments
//! together with their torsion, and whether some bars resist them.
//!
//! Moments are per unit width, N·m/m, and a positive one stretches the bottom face, or the
//! face that the caller calls positive. `x` bends the strip along x, so bars along x resist
//! it. The moment of a bar is per unit width across the bar.
//!
//! A face resists when, in every direction, the bars give at least the moment of the slab
//! (Johansen's criterion). [`Mesh::required`] takes the least steel that does, as Wood and
//! Armer do, and for bars at any angle.
//!
//! With tension in the plane too, [`StripStrength`] gives what the bars have left for bending.
//!
//! ```
//! use engine_design::slab::*;
//! let moments = Moments { x: 10e3, y: -8e3, xy: 3e3 };
//! let needed = Mesh::ORTHOGONAL.required(moments)?;
//! assert_eq!(needed.positive, [11_125.0, 0.0]); // 10 + 3²/8
//! assert_eq!(needed.negative, [0.0, 8_900.0]); // 8 + 3²/10
//! # Ok::<(), engine_core::EngineError>(())
//! ```
mod tension;

use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};

pub use tension::{strip_utilization, Demand, StripStrength};

/// Moments of a slab at a point, per unit width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moments {
    /// Bends the strip along x.
    pub x: Real,
    /// Bends the strip along y.
    pub y: Real,
    /// Torsion.
    pub xy: Real,
}

/// Moments of the bars of each face, per unit width across each direction, not negative.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceMoments {
    /// Bars of the face that a positive moment stretches.
    pub positive: [Real; 2],
    /// Bars of the other face.
    pub negative: [Real; 2],
}

/// Two directions of bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mesh {
    /// For each direction, the vector normal to the other one whose product with it is 1.
    duals: [[Real; 2]; 2],
}

impl Mesh {
    /// Bars along x and along y.
    pub const ORTHOGONAL: Self = Self {
        duals: [[1.0, 0.0], [0.0, 1.0]],
    };

    /// Bars at two angles from x toward y, rad.
    ///
    /// # Errors
    /// `ENG-E-0008` for angles that are not finite, and `ENG-E-0010` for directions less than
    /// about half a degree apart.
    pub fn new(angles: [Real; 2]) -> EResult<Self> {
        let [first, second] = angles;
        let (s1, c1) = math::sin_cos(finite(first, "bar angle (rad)")?);
        let (s2, c2) = math::sin_cos(finite(second, "bar angle (rad)")?);
        let sine = c1 * s2 - s1 * c2;
        if sine.abs() < 0.01 {
            return Err(invalid("The two directions of the bars are parallel."));
        }
        Ok(Self {
            duals: [[s2 / sine, -c2 / sine], [-s1 / sine, c1 / sine]],
        })
    }

    /// Moments that the bars need, with the least sum in each face.
    ///
    /// # Errors
    /// `ENG-E-0008` for moments that are not finite.
    pub fn required(&self, moments: Moments) -> EResult<FaceMoments> {
        let parts = self.parts(moments)?;
        Ok(FaceMoments {
            positive: least(parts),
            negative: least(parts.map(|v| -v)),
        })
    }

    /// Moments that are enough for the bars of each direction without counting on more from the
    /// other one than its own: the moment plus the torsion. They are never less than those of
    /// [`Self::required`] together, and one can be negative.
    ///
    /// # Errors
    /// `ENG-E-0008` for moments that are not finite.
    pub fn apart(&self, moments: Moments) -> EResult<FaceMoments> {
        let [a, b, c] = self.parts(moments)?;
        let torsion = c.abs();
        Ok(FaceMoments {
            positive: [a + torsion, b + torsion],
            negative: [torsion - a, torsion - b],
        })
    }

    /// Demand over strength of bars that resist some moments: up to 1 they resist. `None` when
    /// they do not resist these moments at any scale, as without bars in a face that needs them.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for negative strengths.
    pub fn utilization(&self, moments: Moments, resisted: FaceMoments) -> EResult<Option<Real>> {
        for value in resisted.positive.iter().chain(&resisted.negative) {
            if finite(*value, "moment of the bars (N·m/m)")? < 0.0 {
                return Err(invalid("The moments of the bars are magnitudes."));
            }
        }
        let parts = self.parts(moments)?;
        let positive = share(parts, resisted.positive);
        let negative = share(parts.map(|v| -v), resisted.negative);
        Ok(positive.zip(negative).map(|(a, b)| a.max(b)))
    }

    /// `[a, b, c]` with moments = a·u₁u₁ᵀ + b·u₂u₂ᵀ + c·(u₁u₂ᵀ + u₂u₁ᵀ) for bars along u₁, u₂.
    fn parts(&self, m: Moments) -> EResult<[Real; 3]> {
        for value in [m.x, m.y, m.xy] {
            finite(value, "slab moment (N·m/m)")?;
        }
        let [p, q] = self.duals;
        let between = |a: [Real; 2], b: [Real; 2]| {
            a[0] * b[0] * m.x + a[1] * b[1] * m.y + (a[0] * b[1] + a[1] * b[0]) * m.xy
        };
        Ok([between(p, p), between(q, q), between(p, q)])
    }
}

/// Least r₁ + r₂, neither negative, with `(r₁ − a)(r₂ − b) ≥ c²`, r₁ ≥ a, and r₂ ≥ b.
fn least([a, b, c]: [Real; 3]) -> [Real; 2] {
    let torsion = c.abs();
    if a + torsion < 0.0 {
        [0.0, (b - c * c / a).max(0.0)]
    } else if b + torsion < 0.0 {
        [(a - c * c / b).max(0.0), 0.0]
    } else {
        // Adding zero turns −0 into 0.
        [a + torsion + 0.0, b + torsion + 0.0]
    }
}

/// Inverse of the largest scale s with `(r₁ − s a)(r₂ − s b) ≥ (s c)²` and both not negative.
fn share([a, b, c]: [Real; 3], [first, second]: [Real; 2]) -> Option<Real> {
    // With bars in one direction only, `alone` is what the other one leaves to them.
    let alone = |none: Real, other: Real, bars: Real| {
        let asked = if none < 0.0 {
            other - c * c / none
        } else if none == 0.0 && c == 0.0 {
            other
        } else {
            return None;
        };
        if asked <= 0.0 {
            Some(0.0)
        } else if bars > 0.0 {
            Some(asked / bars)
        } else {
            None
        }
    };
    if first == 0.0 {
        return alone(a, b, second);
    }
    if second == 0.0 {
        return alone(b, a, first);
    }
    // Largest eigenvalue of the moments scaled by the strength of each direction.
    let (a, b) = (a / first, b / second);
    let c = c / math::sqrt(first) / math::sqrt(second);
    Some(((a + b) / 2.0 + math::hypot((a - b) / 2.0, c)).max(0.0))
}
