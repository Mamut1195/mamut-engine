//! Concrete confined by hoops: the model of Mander, Priestley, and Park (1988).
//!
//! Hoops press on the core when it swells, and the pressure makes it stronger and more
//! ductile. Between hoops and between longitudinal bars the pressure reaches it in arches, so
//! only part of the core has it. It is a model fitted to tests, not the rule of a code; a
//! code with its own curve passes it as [`Concrete::points`].
use super::material::Concrete;
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Straight pieces of the curve before the largest stress, and after it.
const PIECES: usize = 32;
/// Largest pressure over strength in the tests behind the strength surface.
const MOST_PRESSURE: Real = 0.3;

/// Concrete without confinement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unconfined {
    /// Compressive strength, Pa.
    pub strength: Real,
    /// Strain at that strength; the authors use 0.002.
    pub peak_strain: Real,
    /// Tangent modulus at the start, Pa. It has to exceed the strength over its strain.
    pub modulus: Real,
}

/// Shape of the hoops, measured between their center lines.
#[derive(Clone, Debug, PartialEq)]
pub enum Core {
    /// Round hoops or a spiral.
    Circle {
        /// Diameter, m.
        diameter: Real,
        /// Area of the bar, m².
        area: Real,
        /// Whether it is a spiral, which holds the core better than separate hoops.
        spiral: bool,
    },
    /// Rectangular hoops with or without ties.
    Rectangle {
        /// Sides along local y and z, m.
        sides: [Real; 2],
        /// Area of all the legs that run along local y, and along z, m².
        areas: [Real; 2],
        /// Clear distances between neighboring longitudinal bars held by a corner or a tie,
        /// all around the core, m.
        gaps: Vec<Real>,
    },
}

/// Hoops and the longitudinal bars inside them.
#[derive(Clone, Debug, PartialEq)]
pub struct Hoops {
    /// Shape and bars.
    pub core: Core,
    /// Distance between hoops along the member, between centers, m.
    pub spacing: Real,
    /// The same distance, clear, m.
    pub clear_spacing: Real,
    /// Yield stress, Pa.
    pub strength: Real,
    /// Area of the longitudinal bars, m².
    pub longitudinal: Real,
}

impl Hoops {
    /// Effective pressure on the core along local y and z, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn pressures(&self) -> EResult<[Real; 2]> {
        positive(self.spacing, "hoop spacing (m)")?;
        positive(self.strength, "hoop strength (Pa)")?;
        positive(self.longitudinal, "longitudinal area (m²)")?;
        if finite(self.clear_spacing, "clear hoop spacing (m)")? < 0.0
            || self.clear_spacing > self.spacing
        {
            return Err(invalid(
                "The clear spacing of hoops goes from 0 to their spacing.",
            ));
        }
        // Share of a side that the arches between hoops, which start at 45°, leave pressed.
        let arch = |side: Real| (1.0 - self.clear_spacing / (2.0 * side)).max(0.0);
        let concrete = |area: Real| {
            let ratio = self.longitudinal / area;
            if ratio < 1.0 {
                Ok(1.0 - ratio)
            } else {
                Err(invalid("The longitudinal bars do not fit in the core."))
            }
        };
        let flow = self.strength / self.spacing;
        match &self.core {
            Core::Circle {
                diameter,
                area,
                spiral,
            } => {
                positive(*diameter, "hoop diameter (m)")?;
                positive(*area, "hoop area (m²)")?;
                let core = std::f64::consts::PI * diameter * diameter / 4.0;
                let arch = arch(*diameter);
                let share = if *spiral { arch } else { arch * arch } / concrete(core)?;
                Ok([share.min(1.0) * 2.0 * area * flow / diameter; 2])
            }
            Core::Rectangle { sides, areas, gaps } => {
                for value in sides.iter().chain(gaps) {
                    positive(*value, "side or gap of the hoops (m)")?;
                }
                for area in areas {
                    if finite(*area, "hoop area (m²)")? < 0.0 {
                        return Err(invalid("Hoop areas cannot be negative."));
                    }
                }
                let core = sides[0] * sides[1];
                let lost: Real = gaps.iter().map(|gap| gap * gap / 6.0).sum();
                let pressed = (1.0 - lost / core).max(0.0) * arch(sides[0]) * arch(sides[1]);
                let share = (pressed / concrete(core)?).min(1.0);
                // Legs along y press on the faces that look along y, which are as long as z.
                Ok([
                    share * areas[0] * flow / sides[1],
                    share * areas[1] * flow / sides[0],
                ])
            }
        }
    }
}

impl Unconfined {
    fn check(&self) -> EResult<()> {
        positive(self.strength, "concrete strength (Pa)")?;
        positive(self.peak_strain, "peak_strain")?;
        if positive(self.modulus, "concrete modulus (Pa)")? <= self.strength / self.peak_strain {
            return Err(invalid(
                "The concrete modulus must exceed its strength over its peak strain.",
            ));
        }
        Ok(())
    }

    /// Strength under two lateral pressures, Pa.
    ///
    /// It is the surface of five parameters of William and Warnke that the authors use, which
    /// with equal pressures gives their closed formula.
    ///
    /// # Errors
    /// `ENG-E-0010` for negative pressures or beyond 0.3 times the strength, where the
    /// surface has no tests behind it.
    pub fn confined_strength(&self, pressures: [Real; 2]) -> EResult<Real> {
        self.check()?;
        let mut ratios = [0.0; 2];
        for (ratio, pressure) in ratios.iter_mut().zip(pressures) {
            *ratio = finite(pressure, "lateral pressure (Pa)")? / self.strength;
            if !(0.0..=MOST_PRESSURE).contains(ratio) {
                return Err(invalid(
                    "Each lateral pressure goes from 0 to 0.3 times the concrete strength.",
                ));
            }
        }
        // Below 1 the strength is inside the surface; at 3 it is far outside.
        let (mut low, mut high) = (0.5, 3.0);
        for _ in 0..60 {
            let middle = (low + high) / 2.0;
            if inside(ratios, middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        Ok(self.strength * ((low + high) / 2.0).max(1.0))
    }

    /// Curve of the confined concrete, up to `last_strain`.
    ///
    /// # Errors
    /// As [`Self::confined_strength`], and `ENG-E-0010` for a last strain before the peak.
    pub fn confined(&self, pressures: [Real; 2], last_strain: Real) -> EResult<Concrete> {
        let strength = self.confined_strength(pressures)?;
        let peak = self.peak_strain * (1.0 + 5.0 * (strength / self.strength - 1.0));
        if finite(last_strain, "last strain")? <= peak {
            return Err(invalid(format!(
                "The last strain must exceed that of the largest stress, {peak:.5}."
            )));
        }
        Concrete::points(&self.curve(strength, peak, last_strain))
    }

    /// Curve of the cover: the same without pressure, and from twice the peak strain a line
    /// to zero at `spalling_strain`.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn cover(&self, spalling_strain: Real) -> EResult<Concrete> {
        self.check()?;
        let falls = 2.0 * self.peak_strain;
        if finite(spalling_strain, "spalling strain")? <= falls {
            return Err(invalid(
                "The spalling strain must exceed twice the peak strain.",
            ));
        }
        let mut points = self.curve(self.strength, self.peak_strain, falls);
        points.push((spalling_strain, 0.0));
        Concrete::points(&points)
    }

    fn curve(&self, strength: Real, peak: Real, last: Real) -> Vec<(Real, Real)> {
        let r = self.modulus / (self.modulus - strength / peak);
        let at = |strain: Real| {
            let x = strain / peak;
            (strain, strength * x * r / (r - 1.0 + math::powf(x, r)))
        };
        let share = |i: usize| i as Real / PIECES as Real;
        let rise = (1..=PIECES).map(|i| at(peak * share(i)));
        let fall = (1..=PIECES).map(|i| at(peak + (last - peak) * share(i)));
        rise.chain(fall).collect()
    }
}

/// Whether three compressions, over the strength, are inside the strength surface.
fn inside([a, b]: [Real; 2], c: Real) -> bool {
    let mean = (a + b + c) / 3.0;
    let square = |v: Real| v * v;
    let shear = math::sqrt(square(a - b) + square(b - c) + square(c - a)) / 3.0;
    // Angle around the axis of equal stresses, from the least compression.
    let cos = (mean - a.min(b)) / (math::sqrt(2.0) * shear);
    // Shear at the two extremes of that angle, fitted to the tests of Schickert and Winkler.
    let least = 0.069232 + 0.661091 * mean - 0.049350 * mean * mean;
    let most = 0.122965 + 1.150502 * mean - 0.315545 * mean * mean;
    let d = 4.0 * (most * most - least * least) * cos * cos;
    let e = 2.0 * least - most;
    let root = math::sqrt((d + 5.0 * least * least - 4.0 * least * most).max(0.0));
    shear <= most * (0.5 * d / cos + e * root) / (d + e * e)
}
