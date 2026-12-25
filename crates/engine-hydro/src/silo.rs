//! Pressure of a bulk solid on a silo: Janssen in the bin and Walker in the hopper.
//!
//! Both come from the balance of a horizontal slice, with a fixed ratio between the pressure on
//! the wall and the mean vertical stress. They are for concentric filling and discharge. The
//! solid at rest is what they describe; in discharge the pressures are larger and uneven, and
//! the caller gives the [`Factors`]. Eccentric discharge, patch loads, homogenizing silos and
//! dust explosions are not here.
//!
//! ```
//! use engine_hydro::silo::*;
//! let silo = Silo {
//!     section: BinSection::circular(6.0)?,
//!     unit_weight: 8e3, wall_friction: 0.4, lateral_ratio: 0.5, surcharge: 0.0,
//! };
//! let deep = silo.at(200.0)?;
//! assert!((deep.horizontal - 8e3 * 1.5 / 0.4).abs() < 1e-6); // γ·(A/U)/μ
//! let hopper = Hopper {
//!     shape: HopperShape::Conical, height: 5.0, half_angle: 0.5, unit_weight: 8e3,
//!     wall_friction: 0.4, wall_ratio: walker_filling(0.5, 0.4)?, top_stress: silo.at(20.0)?.vertical,
//! };
//! assert_eq!(hopper.at(5.0)?.vertical, hopper.top_stress);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::{FRAC_PI_2, PI};

/// Horizontal section of the bin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BinSection {
    area: Real,
    perimeter: Real,
}

impl BinSection {
    /// Circle of an inner diameter, m.
    ///
    /// # Errors
    /// `ENG-E-0008` for a value that is not finite, and `ENG-E-0010` for one not positive.
    pub fn circular(diameter: Real) -> EResult<Self> {
        let d = positive(diameter, "diameter of the silo (m)")?;
        Self::new(PI * d * d / 4.0, PI * d)
    }

    /// Rectangle of inner sides, m. The pressure is the mean around the perimeter: the longer
    /// walls take somewhat more, and flexible walls less at their middle.
    ///
    /// # Errors
    /// Those of [`Self::circular`].
    pub fn rectangular(a: Real, b: Real) -> EResult<Self> {
        positive(a, "side a of the silo (m)")?;
        positive(b, "side b of the silo (m)")?;
        Self::new(a * b, 2.0 * (a + b))
    }

    /// Any other section, from its area, m², and the perimeter of its walls, m.
    ///
    /// # Errors
    /// Those of [`Self::circular`].
    pub fn new(area: Real, perimeter: Real) -> EResult<Self> {
        Ok(Self {
            area: positive(area, "area of the silo (m²)")?,
            perimeter: positive(perimeter, "perimeter of the silo (m)")?,
        })
    }

    /// Area over perimeter, m.
    pub fn hydraulic_radius(&self) -> Real {
        self.area / self.perimeter
    }
}

/// Bin with vertical walls, filled with a solid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Silo {
    /// Horizontal section.
    pub section: BinSection,
    /// Unit weight of the solid, N/m³. The upper value of its range gives the largest pressures.
    pub unit_weight: Real,
    /// Friction coefficient between solid and wall, not negative. The lower value gives the
    /// largest horizontal pressure and the largest load on the bottom; the upper value, the
    /// largest force down the walls.
    pub wall_friction: Real,
    /// Horizontal pressure on the wall over the mean vertical stress. The upper value gives the
    /// largest pressures on the wall; the lower value, the largest vertical stress.
    pub lateral_ratio: Real,
    /// Vertical stress at depth 0, Pa, not negative.
    pub surcharge: Real,
}

/// Pressures at a depth of a [`Silo`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidPressure {
    /// On the wall, Pa.
    pub horizontal: Real,
    /// Friction down the wall, Pa.
    pub friction: Real,
    /// Mean vertical stress in the solid, Pa.
    pub vertical: Real,
    /// Sum of the friction from the surface down to here, N/m of perimeter: compression in the
    /// wall besides its own weight.
    pub wall_force: Real,
}

/// Factors of the caller for the pressures of discharge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Factors {
    /// On the horizontal pressure.
    pub horizontal: Real,
    /// On the friction and on its sum.
    pub friction: Real,
    /// On the vertical stress.
    pub vertical: Real,
}

impl SolidPressure {
    /// The pressures times the factors. With factors other than 1 the slice is no longer in
    /// balance, as is usual in an envelope of discharge.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for negative factors.
    pub fn times(&self, factors: &Factors) -> EResult<Self> {
        let horizontal = not_negative(factors.horizontal, "factor of the horizontal pressure")?;
        let friction = not_negative(factors.friction, "factor of the friction")?;
        let vertical = not_negative(factors.vertical, "factor of the vertical stress")?;
        Ok(Self {
            horizontal: finite(self.horizontal * horizontal, "horizontal pressure (Pa)")?,
            friction: finite(self.friction * friction, "friction (Pa)")?,
            vertical: finite(self.vertical * vertical, "vertical stress (Pa)")?,
            wall_force: finite(self.wall_force * friction, "force down the wall (N/m)")?,
        })
    }
}

impl Silo {
    /// Pressures of Janssen at a depth below the equivalent surface, m: the level the top of the
    /// solid would have if it were flat.
    ///
    /// Friction is fully mobilized. In a squat silo, where the depth is not large beside the
    /// width, the real surface and the friction near it count and this is only approximate.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a unit weight or a
    /// lateral ratio that is not positive, or a negative friction, surcharge or depth.
    pub fn at(&self, depth: Real) -> EResult<SolidPressure> {
        let gamma = positive(self.unit_weight, "unit weight of the solid (N/m³)")?;
        let mu = not_negative(self.wall_friction, "friction coefficient of the wall")?;
        let ratio = positive(self.lateral_ratio, "ratio of horizontal to vertical stress")?;
        let q = not_negative(self.surcharge, "stress at the surface (Pa)")?;
        let z = not_negative(depth, "depth in the silo (m)")?;
        let radius = self.section.hydraulic_radius();
        // Depth over the depth of reference of Janssen, zero without friction.
        let u = z * mu * ratio / radius;
        // (1 − e^-u)/u, 1 at zero.
        let part = if u > 0.0 { -math::exp_m1(-u) / u } else { 1.0 };
        let vertical = gamma * z * part + q * math::exp(-u);
        let horizontal = ratio * vertical;
        // Weight and surcharge that do not reach this depth; its own form for a small u.
        let lost = if u < 1e-3 {
            gamma * z * u * (0.5 - u / 6.0 + u * u / 24.0) - q * math::exp_m1(-u)
        } else {
            gamma * z * (1.0 - part) - q * math::exp_m1(-u)
        };
        Ok(SolidPressure {
            horizontal: finite(horizontal, "horizontal pressure (Pa)")?,
            friction: finite(mu * horizontal, "friction (Pa)")?,
            vertical: finite(vertical, "vertical stress (Pa)")?,
            wall_force: finite(lost * radius, "force down the wall (N/m)")?,
        })
    }
}

/// Shape of a hopper; all its walls have the same slope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HopperShape {
    /// Cone.
    Conical,
    /// Square pyramid.
    Square,
    /// Two sloping walls over a slot, per metre of its length.
    Wedge,
}

/// Hopper full of solid under a bin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hopper {
    /// Its shape.
    pub shape: HopperShape,
    /// Height from the apex, where the walls would meet, to the bin, m.
    pub height: Real,
    /// Angle of the walls from the vertical, rad, in `(0, π/2)`.
    pub half_angle: Real,
    /// Unit weight of the solid, N/m³.
    pub unit_weight: Real,
    /// Friction coefficient that acts on the wall; see [`mobilized_friction`].
    pub wall_friction: Real,
    /// Pressure normal to the wall over the mean vertical stress: [`walker_filling`],
    /// [`walker_discharge`] or another value.
    pub wall_ratio: Real,
    /// Mean vertical stress at the bin, Pa: that of [`Silo::at`] with the factor of the caller.
    pub top_stress: Real,
}

/// Pressures at a height of a [`Hopper`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HopperPressure {
    /// Mean vertical stress in the solid, Pa.
    pub vertical: Real,
    /// Pressure normal to the wall, Pa.
    pub normal: Real,
    /// Friction along the wall, Pa.
    pub friction: Real,
    /// Vertical force that the walls take from here to the bin: N, or N/m in a wedge.
    pub wall_force: Real,
}

impl Hopper {
    /// `m` and `n` of [`Self::at`], for a ratio and `μ/tan β`.
    fn exponent(&self, ratio: Real, slip: Real) -> EResult<(Real, Real)> {
        let m = match self.shape {
            HopperShape::Conical | HopperShape::Square => 2.0,
            HopperShape::Wedge => 1.0,
        };
        let n = m * (ratio * (1.0 + slip) - 1.0);
        if n < -1e-9 {
            let least = 1.0 / (1.0 + slip);
            return Err(invalid(format!(
                "Hopper: with this wall ratio the stress would grow toward the outlet; it must be at \
                 least {least}, the value of filling."
            )));
        }
        Ok((m, n))
    }

    /// Height above the apex, m, where the pressures are largest, from the outlet up.
    ///
    /// # Errors
    /// Those of [`Self::at`].
    pub fn worst_height(&self, outlet: Real) -> EResult<Real> {
        let ends = [self.at(self.height)?.vertical, self.at(outlet)?.vertical];
        let slip = self.wall_friction / math::tan(self.half_angle);
        let e = self.exponent(self.wall_ratio, slip)?.1 - 1.0;
        let load = self.top_stress / (self.unit_weight * self.height);
        // Where the derivative of the stress is zero, if it is anywhere.
        let log = if e == 0.0 {
            load - 1.0
        } else {
            -(math::ln_1p(e) + math::ln_1p(-load * e)) / e
        };
        let middle = self.height * math::exp(log);
        if middle > outlet && middle < self.height {
            let most = self.at(middle)?.vertical;
            if most > ends[0].max(ends[1]) {
                return Ok(middle);
            }
        }
        Ok(if ends[1] > ends[0] {
            outlet
        } else {
            self.height
        })
    }

    /// Pressures of Walker at a height above the apex, m, up to the bin.
    ///
    /// The stress is `γ·H·(s − sⁿ)/(n − 1) + q·sⁿ`, with `s` the height over `H` and
    /// `n = m·(F·(1 + μ/tan β) − 1)`, `m` 2 for a cone or a pyramid and 1 for a wedge.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for values outside their
    /// range, a height that is not in the hopper, or a wall ratio so low that the walls would
    /// carry less than the weight of the solid.
    pub fn at(&self, height: Real) -> EResult<HopperPressure> {
        let top = positive(self.height, "height of the hopper (m)")?;
        let tan = math::tan(half_angle(self.half_angle)?);
        let gamma = positive(self.unit_weight, "unit weight of the solid (N/m³)")?;
        let mu = not_negative(self.wall_friction, "friction coefficient of the hopper")?;
        let ratio = positive(
            self.wall_ratio,
            "ratio of normal pressure to vertical stress",
        )?;
        let q = not_negative(self.top_stress, "stress at the bin (Pa)")?;
        let x = positive(height, "height above the apex (m)")?;
        if x > top * (1.0 + 1e-9) {
            return Err(invalid(
                "Hopper: the point is above the bin; its height goes from the apex.",
            ));
        }
        let s = (x / top).min(1.0);
        let (m, n) = self.exponent(ratio, mu / tan)?;
        let log = math::ln(s);
        // (s − sⁿ)/(n − 1), which tends to −s·ln s.
        let weight = if n == 1.0 {
            -s * log
        } else {
            -s * math::exp_m1((n - 1.0) * log) / (n - 1.0)
        };
        let vertical = gamma * top * weight + q * math::exp(n * log);
        let area = |x: Real| {
            let r = x * tan;
            match self.shape {
                HopperShape::Conical => PI * r * r,
                HopperShape::Square => 4.0 * r * r,
                HopperShape::Wedge => 2.0 * r,
            }
        };
        let volume = (area(top) * top - area(x) * x) / (m + 1.0);
        Ok(HopperPressure {
            vertical: finite(vertical, "vertical stress (Pa)")?,
            normal: finite(ratio * vertical, "normal pressure (Pa)")?,
            friction: finite(mu * ratio * vertical, "friction (Pa)")?,
            wall_force: finite(
                area(top) * q + gamma * volume - area(x) * vertical,
                "force on the hopper",
            )?,
        })
    }
}

fn half_angle(angle: Real) -> EResult<Real> {
    if positive(angle, "angle of the hopper from the vertical (rad)")? >= FRAC_PI_2 {
        return Err(invalid(
            "Hopper: the angle of the walls from the vertical must be below π/2; give it in radians.",
        ));
    }
    Ok(angle)
}

/// Wall ratio of Walker after filling, `1/(1 + μ/tan β)`: the vertical stress grows downward as
/// in a liquid.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for an angle outside
/// `(0, π/2)` or a negative friction.
pub fn walker_filling(half_angle_from_vertical: Real, wall_friction: Real) -> EResult<Real> {
    let tan = math::tan(half_angle(half_angle_from_vertical)?);
    let mu = not_negative(wall_friction, "friction coefficient of the hopper")?;
    Ok(1.0 / (1.0 + mu / tan))
}

/// Wall ratio of Walker in discharge, with the solid yielding toward the outlet:
/// `(1 + sin φ·cos ε)/(1 − sin φ·cos(2β + ε))`, `ε = δ + asin(sin δ/sin φ)`. Angles in rad:
/// `half_angle_from_vertical` is β, `wall_angle` is the friction angle δ of the wall and
/// `internal_angle` that of the solid, φ. For hoppers steep enough for the solid to slide on
/// them.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for β outside `(0, π/2)`, φ
/// outside `(0, π/2)`, δ negative or above φ, or a hopper so flat that the solid does not slide
/// on it, `2β + ε > π`.
pub fn walker_discharge(
    half_angle_from_vertical: Real,
    wall_angle: Real,
    internal_angle: Real,
) -> EResult<Real> {
    let beta = half_angle(half_angle_from_vertical)?;
    let phi = positive(internal_angle, "internal friction angle (rad)")?;
    let delta = not_negative(wall_angle, "friction angle of the wall (rad)")?;
    if phi >= FRAC_PI_2 || delta > phi {
        return Err(invalid(
            "Hopper: the friction angle of the wall must not pass that of the solid, and this must \
             be below π/2; give them in radians.",
        ));
    }
    let sin = math::sin(phi);
    let epsilon = delta + math::asin((math::sin(delta) / sin).min(1.0));
    if 2.0 * beta + epsilon > PI {
        return Err(invalid(
            "Hopper: it is too flat for the solid to slide on its walls, and this ratio does not \
             apply.",
        ));
    }
    Ok((1.0 + sin * math::cos(epsilon)) / (1.0 - sin * math::cos(2.0 * beta + epsilon)))
}

/// Friction coefficient that acts on the wall of a hopper: all of it if the hopper is steep, and
/// `(1 − K)/(2·tan β)` if it is so flat that the solid does not slide, with `K` the lateral ratio
/// of the solid.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for an angle outside
/// `(0, π/2)`, a negative friction or a ratio outside `(0, 1]`.
pub fn mobilized_friction(
    half_angle_from_vertical: Real,
    wall_friction: Real,
    lateral_ratio: Real,
) -> EResult<Real> {
    let tan = math::tan(half_angle(half_angle_from_vertical)?);
    let mu = not_negative(wall_friction, "friction coefficient of the hopper")?;
    if positive(lateral_ratio, "ratio of horizontal to vertical stress")? > 1.0 {
        return Err(invalid("Hopper: the lateral ratio must not be above 1."));
    }
    Ok(mu.min((1.0 - lateral_ratio) / (2.0 * tan)))
}
