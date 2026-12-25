//! Uplift of spread foundations and of blocks of piles: towers, masts, and anchors.
//!
//! Three ways to fail, each on its own; the foundation holds the least that applies:
//!
//! - [`Base::cone`]: the weight of an inverted frustum of ground that opens from the base to the
//!   surface. It is the traditional method for towers, and leaves out the strength of the ground.
//!   The angle holds all the empiricism. It is unsafe for deep bases, and it has been unsafe in
//!   tests: half of 45 transmission towers did not reach their design load with it (Levy 2013).
//! - [`Base::vertical_shear`]: the weight of the prism over the base and the friction on its
//!   sides.
//! - [`Base::bearing_above`]: the base pulls through the ground above it, which governs when it is deep
//!   (USACE EM 1110-1-1905, 1992, 5-7b).
//!
//! No suction is counted under the base. Under still water use submerged unit weights.
use super::capacity::Shaft;
use super::check::{finite, invalid, non_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::{FRAC_PI_2, PI};

/// Plan of the base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Base {
    /// Sides, m. The cone keeps its corners sharp, as a pyramid.
    Rectangle([Real; 2]),
    /// Diameter, m.
    Circle(Real),
}

/// Layer of ground above the base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cover {
    /// Thickness, m.
    pub thickness: Real,
    /// Unit weight, N/m³; the submerged one under water.
    pub unit_weight: Real,
}

/// Resistance to uplift, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Uplift {
    /// Weight of the ground that goes up, as if the foundation were ground.
    pub ground: Real,
    /// Friction on the sides.
    pub friction: Real,
    /// Weight of the foundation over that of the ground it replaces, as given.
    pub foundation: Real,
    /// Sum.
    pub total: Real,
}

impl Uplift {
    fn new(ground: Real, friction: Real, foundation: Real) -> EResult<Self> {
        finite(foundation, "weight of the foundation (N)")?;
        Ok(Self {
            ground,
            friction,
            foundation,
            total: finite(ground + friction + foundation, "resistance to uplift (N)")?,
        })
    }
}

impl Base {
    fn check(&self) -> EResult<()> {
        match *self {
            Self::Rectangle(sides) => {
                for side in sides {
                    positive(side, "side of the base (m)")?;
                }
            }
            Self::Circle(diameter) => {
                positive(diameter, "diameter of the base (m)")?;
            }
        }
        Ok(())
    }

    /// Area, m².
    #[must_use]
    pub fn area(&self) -> Real {
        self.wider(0.0)
    }

    /// Perimeter, m, for the [`Shaft`] of [`Self::vertical_shear`].
    #[must_use]
    pub fn perimeter(&self) -> Real {
        match *self {
            Self::Rectangle([a, b]) => 2.0 * (a + b),
            Self::Circle(diameter) => PI * diameter,
        }
    }

    /// Area with every face `out` metres further out.
    fn wider(&self, out: Real) -> Real {
        match *self {
            Self::Rectangle([a, b]) => (a + 2.0 * out) * (b + 2.0 * out),
            Self::Circle(diameter) => {
                let r = 0.5 * diameter + out;
                PI * r * r
            }
        }
    }

    /// Weight of the ground over the base, N, opening by `slope` metres a metre.
    fn ground(&self, cover: &[Cover], slope: Real) -> EResult<Real> {
        self.check()?;
        if cover.is_empty() {
            return Err(invalid("give the ground above the base."));
        }
        let mut weight = 0.0;
        let mut below = 0.0;
        for layer in cover.iter().rev() {
            let height = positive(layer.thickness, "thickness of a layer (m)")?;
            non_negative(layer.unit_weight, "unit weight of a layer (N/m³)")?;
            let area = |z: Real| self.wider(slope * z);
            // The area is a parabola in the height: Simpson's rule is exact.
            let volume = height / 6.0
                * (area(below) + 4.0 * area(below + 0.5 * height) + area(below + height));
            weight += layer.unit_weight * volume;
            below += height;
        }
        finite(weight, "weight of the ground (N)")
    }

    /// Cone method. `cover` goes from the surface down to the base, `angle` is that of the sides
    /// of the cone with the vertical, rad, and `foundation` the weight of the foundation less that
    /// of the ground in its place, N.
    ///
    /// Where the cones of two bases meet, the ground between them counts once: lower the angle.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for no cover, sizes that are not
    /// positive, negative unit weights, or an angle outside `[0, π/2)`.
    pub fn cone(&self, cover: &[Cover], angle: Real, foundation: Real) -> EResult<Uplift> {
        non_negative(angle, "angle of the cone (rad)")?;
        if angle >= FRAC_PI_2 {
            return Err(invalid(
                "the angle of the cone must be below π/2; it is the one with the vertical, in radians.",
            ));
        }
        Uplift::new(self.ground(cover, math::tan(angle))?, 0.0, foundation)
    }

    /// Vertical shear method: the prism over the base, with the friction of `sides`, whose
    /// perimeter is that of the base and which must not go deeper than it. In sand the unit
    /// friction is `K·σ'v·tan φ` and in clay without drainage the undrained strength, lowered by
    /// the caller for a disturbed backfill.
    ///
    /// # Errors
    /// As [`Self::cone`], and `ENG-E-0010` for sides deeper than the base.
    pub fn vertical_shear(
        &self,
        cover: &[Cover],
        sides: &Shaft,
        foundation: Real,
    ) -> EResult<Uplift> {
        let ground = self.ground(cover, 0.0)?;
        let depth: Real = cover.iter().map(|layer| layer.thickness).sum();
        if sides.bottom() > depth * (1.0 + 1e-12) {
            return Err(invalid("the friction goes deeper than the base."));
        }
        Uplift::new(ground, sides.resistance(), foundation)
    }

    /// Base that pulls through the ground: `resistance` in Pa, on the area of the base around the
    /// column or shaft, whose area is given in m². For clay the source takes `Nc·su`, with Nc from
    /// 0 at the surface to 9 at 2.5 diameters. Add the friction of the shaft and the weights.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for negative ones or a shaft
    /// larger than the base.
    pub fn bearing_above(&self, shaft_area: Real, resistance: Real) -> EResult<Real> {
        self.check()?;
        non_negative(shaft_area, "area of the shaft (m²)")?;
        non_negative(resistance, "unit resistance above the base (Pa)")?;
        if shaft_area > self.area() {
            return Err(invalid("the shaft is larger than the base."));
        }
        finite((self.area() - shaft_area) * resistance, "bearing (N)")
    }
}
