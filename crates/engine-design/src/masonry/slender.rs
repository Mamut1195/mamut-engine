//! Plain wall that bends out of its plane between two floors, with the effect of its own
//! deflection.
//!
//! A strip without tension and elastic in compression, held at its two ends, carries a
//! compression that enters and leaves off center, and a uniform pressure. Where the resultant
//! leaves the middle third the joints open and the strip is more flexible, so it deflects
//! more: tall walls fail by this before their masonry crushes. The equation of the bent strip
//! is integrated along the height, without a shape assumed beforehand.
//!
//! The strip has the same compression in all its height; half the weight of the wall can go
//! with the load above. Forces are per unit width of wall, N/m. Creep is not included: a
//! modulus reduced for it gives the final state.
//!
//! ```
//! use engine_design::masonry::slender::Strip;
//! let wall = Strip { height: 2.7, thickness: 0.15, modulus: 1.5e9, eccentricities: [0.0, 0.03] };
//! let most = wall.compression_strength(3e6)?;
//! // Less than its section at the top: 3 MPa × 3 (0.075 − 0.03) / 2.
//! assert!(most < 202_500.0 && most > 100_000.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Least steps along the height.
const STEPS: usize = 80;
/// Distance from the resultant to a face, over the thickness, at which the wall counts as
/// overturned: the stress there is hundreds of times the mean one.
const EDGE: Real = 1e-3;

/// Strip of wall between two floors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    /// Free height, m.
    pub height: Real,
    /// Thickness, m.
    pub thickness: Real,
    /// Modulus of elasticity in compression, Pa.
    pub modulus: Real,
    /// Distance of the resultant from the middle of the wall at the bottom and at the top, m.
    /// The same sign is the same side.
    pub eccentricities: [Real; 2],
}

/// Wall in equilibrium in its bent shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StripState {
    /// Largest distance of the resultant from the middle of the wall, m.
    pub eccentricity: Real,
    /// Height where it is, m.
    pub at: Real,
    /// Largest compression stress, Pa.
    pub stress: Real,
}

impl Strip {
    /// The same wall seen from its other side, for a pressure from there.
    pub fn mirrored(&self) -> Self {
        Self {
            eccentricities: self.eccentricities.map(|e| -e),
            ..*self
        }
    }

    /// Equilibrium with a `compression`, N/m, and a `pressure` toward the positive side, Pa.
    /// `None` when there is none: the wall buckles or overturns.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn state(&self, compression: Real, pressure: Real) -> EResult<Option<StripState>> {
        self.check()?;
        positive(compression, "wall compression (N/m)")?;
        finite(pressure, "pressure (Pa)")?;
        Ok(self.bend(compression, pressure))
    }

    /// Largest compression without pressure, N/m, with a largest compression `stress`, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn compression_strength(&self, stress: Real) -> EResult<Real> {
        self.check()?;
        positive(stress, "masonry strength (Pa)")?;
        Ok(largest(stress * self.thickness, |compression| {
            self.resists(compression, 0.0, stress)
        }))
    }

    /// Largest pressure toward the positive side with a `compression`, Pa, and a largest
    /// compression `stress`, Pa. `None` when the wall does not resist the compression alone.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn pressure_strength(&self, compression: Real, stress: Real) -> EResult<Option<Real>> {
        self.check()?;
        positive(compression, "wall compression (N/m)")?;
        positive(stress, "masonry strength (Pa)")?;
        if !self.resists(compression, 0.0, stress) {
            return Ok(None);
        }
        // With the resultant from one face to the other in every section.
        let most = 8.0 * compression * self.thickness / (self.height * self.height);
        Ok(Some(largest(most, |pressure| {
            self.resists(compression, pressure, stress)
        })))
    }

    fn resists(&self, compression: Real, pressure: Real, stress: Real) -> bool {
        self.bend(compression, pressure)
            .is_some_and(|state| state.stress <= stress)
    }

    fn check(&self) -> EResult<()> {
        positive(self.height, "wall height (m)")?;
        positive(self.thickness, "wall thickness (m)")?;
        positive(self.modulus, "masonry modulus (Pa)")?;
        for e in self.eccentricities {
            if finite(e, "eccentricity (m)")?.abs() >= (0.5 - EDGE) * self.thickness {
                return Err(invalid(
                    "The compression leaves the wall at one end: reduce its eccentricity.",
                ));
            }
        }
        Ok(())
    }

    /// Curvature over compression, 1/(N), at an eccentricity, and its slope.
    fn flexibility(&self, e: Real) -> [Real; 2] {
        let t = self.thickness;
        if e.abs() <= t / 6.0 {
            let slope = 12.0 / (self.modulus * t * t * t);
            return [slope * e, slope];
        }
        // Triangle of stresses over three times the distance to the edge.
        let edge = (t / 2.0 - e.abs()).max(EDGE / 10.0 * t);
        let value = 2.0 / (9.0 * self.modulus * edge * edge);
        [value.copysign(e), 2.0 * value / edge]
    }

    /// Shoots from the bottom: the eccentricity e follows e″ = −κ(e) − p/N. `z` is how much it
    /// moves with the slope at the start; when it returns to zero the strip has buckled.
    fn bend(&self, compression: Real, pressure: Real) -> Option<StripState> {
        let [bottom, top] = self.eccentricities;
        let (n, limit) = (compression, self.thickness / 2.0);
        let load = pressure / n;
        let change = |[e, slope, z, turn]: [Real; 4]| {
            let [curvature, stiffness] = self.flexibility(e);
            [slope, -n * curvature - load, turn, -n * stiffness * z]
        };
        let longest = self.height / STEPS as Real;
        let edge = EDGE * self.thickness;
        // The end, or on which side it stops, and the largest eccentricity on the way.
        let shoot = |start: Real| -> (Result<Real, Real>, (Real, Real)) {
            let mut y = [bottom, start, 0.0, 1.0];
            let mut most = (bottom, 0.0);
            let mut x = 0.0;
            // What the open joints of each side add to the buckling, with the sign of the side.
            let whole = self.flexibility(0.0)[1];
            let (mut opened, mut step) = (0.0, 0.0);
            while x < self.height {
                // Shorter steps near a face, where the strip bends sharply.
                let [_, stiffness] = self.flexibility(y[0]);
                opened += (stiffness - whole) * y[2] * y[2] * step * y[0].signum();
                let near = 0.1 * (limit - y[0].abs()) / y[1].abs();
                let sharp = 0.2 / math::sqrt(n * stiffness);
                let mut h = longest.min(near).min(sharp);
                if x + 1.001 * h >= self.height {
                    h = self.height - x;
                }
                let add =
                    |y: [Real; 4], k: [Real; 4], by: Real| [0, 1, 2, 3].map(|i| y[i] + by * k[i]);
                let k1 = change(y);
                let k2 = change(add(y, k1, h / 2.0));
                let k3 = change(add(y, k2, h / 2.0));
                let k4 = change(add(y, k3, h));
                y = [0, 1, 2, 3].map(|i| y[i] + h / 6.0 * (k1[i] + 2.0 * (k2[i] + k3[i]) + k4[i]));
                x += h;
                step = h;
                if y[0].is_nan() || y[0].abs() >= limit - edge {
                    return (Err(y[0]), most);
                }
                if y[2] <= 0.0 {
                    return (Err(if opened == 0.0 { y[0] } else { opened }), most);
                }
                if y[0].abs() > most.0.abs() {
                    most = (y[0], x);
                }
            }
            (Ok(y[0]), most)
        };
        // With these slopes the strip leaves the wall at once.
        let mut ends = [-1.0, 1.0].map(|s| s * 4.0 * limit / longest);
        // How far each end leaves the top, once it arrives there.
        let mut misses = [None, None];
        let mut found = None;
        for round in 0..200 {
            let middle = ends[0] + (ends[1] - ends[0]) / 2.0;
            if middle <= ends[0] || middle >= ends[1] {
                break;
            }
            // Between two that arrive, the secant and the middle take turns.
            let start = match misses {
                [Some(low), Some(high)] if round % 2 == 0 => {
                    let secant: Real = ends[0] - low * (ends[1] - ends[0]) / (high - low);
                    secant.clamp(ends[0], ends[1])
                }
                _ => middle,
            };
            let (end, most) = shoot(start);
            let miss = end.map(|e| e - top).ok();
            if miss.is_some_and(|miss| miss.abs() <= 1e-9 * self.thickness) {
                found = Some(most);
                break;
            }
            let high = usize::from(miss.or(end.err()).is_some_and(|side| side > 0.0));
            ends[high] = start;
            misses[high] = miss;
        }
        // Without equilibrium the slopes close in on a jump, and nothing is found.
        found.map(|(e, at)| {
            let area = self.thickness;
            let stress = if e.abs() <= area / 6.0 {
                n / area * (1.0 + 6.0 * e.abs() / area)
            } else {
                2.0 * n / (3.0 * (limit - e.abs()))
            };
            StripState {
                eccentricity: e,
                at,
                stress,
            }
        })
    }
}

/// Largest value up to `most` that passes, when all those below it do.
fn largest(most: Real, passes: impl Fn(Real) -> bool) -> Real {
    if passes(most) {
        return most;
    }
    let (mut low, mut high) = (0.0, most);
    for _ in 0..100 {
        if high - low <= 1e-9 * high {
            break;
        }
        let middle = (low + high) / 2.0;
        if passes(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}
