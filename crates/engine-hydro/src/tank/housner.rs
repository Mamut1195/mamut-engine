//! Housner's approximation for the liquid of a tank with rigid walls.
use super::basin::{Basin, BasinPlan, Convective, Impulsive};
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};

/// Result of [`housner`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Housner {
    basin: Basin,
    /// Liquid that moves with the tank.
    pub impulsive: Impulsive,
    /// Liquid that sways.
    pub convective: Convective,
}

/// Impulsive and convective masses of Housner, with their heights.
///
/// The closed forms use the constants that follow from his pressures: `√3`, `√(5/2)` for a
/// rectangle and `√(27/8)` for a circle, with convective masses of `5/6` and `27/32` in a
/// shallow tank. His paper of 1963 rounds them and prints 0.6 instead of `27/32` for the circle,
/// which leaves out 29 % of that mass; the exact value is 0.837.
///
/// The two masses do not add up to the whole: from 16 % less to 8 % more in a rectangle, and from
/// 15 % less to 6 % more in a circle. Beside [`Potential`](super::Potential), which is exact for
/// the same rigid tank, the impulsive mass is from 1 to 11 % too large for a rectangle and from
/// 4 % too small to 7 % too large for a circle; the convective one is 2 to 3 % and 1 % above that
/// of the first mode. Use it to follow a document that asks for it.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for values that are not positive
/// or a depth outside `[0.01, 100]` times half the length, or the radius.
pub fn housner(basin: &Basin) -> EResult<Housner> {
    basin.check()?;
    let eta = basin.slenderness();
    // Impulsive: x = √3·(half length)/depth.
    let x = math::sqrt(3.0) / eta;
    let walls = if eta <= 1.5 {
        0.375
    } else {
        0.5 - 0.1875 / eta
    };
    let floor = if eta <= 8.0 / 3.0 {
        x / (2.0 * math::tanh(x)) - 0.125
    } else {
        0.45
    };
    let (root, shallow) = constants(&basin.plan);
    let p = root * eta;
    let sinh = math::sinh(p);
    let height = |n: Real| {
        // (cosh p − n)/(p·sinh p), written so that tall tanks do not overflow.
        let above = 1.0 / math::tanh(p) - if sinh.is_finite() { n / sinh } else { 0.0 };
        (1.0 - above / p) * basin.depth
    };
    let mass = basin.mass();
    let omega_squared = basin.gravity * root / basin.reach() * math::tanh(p);
    Ok(Housner {
        basin: *basin,
        impulsive: Impulsive {
            mass: finite(mass * math::tanh(x) / x, "impulsive mass (kg)")?,
            height_walls: walls * basin.depth,
            height_with_floor: floor * basin.depth,
        },
        convective: Convective::new(
            finite(mass * shallow * math::tanh(p) / p, "convective mass (kg)")?,
            [height(1.0), height(2.0)],
            omega_squared,
        ),
    })
}

/// Wave number times half the length, and convective mass of a shallow tank.
fn constants(plan: &BasinPlan) -> (Real, Real) {
    match plan {
        BasinPlan::Rectangular { .. } => (math::sqrt(2.5), 5.0 / 6.0),
        BasinPlan::Circular { .. } => (math::sqrt(3.375), 27.0 / 32.0),
    }
}

impl Housner {
    /// Impulsive pressure on the wall, Pa, for an acceleration of the tank, m/s², at a depth
    /// below the surface, m. In a circular tank, on the diameter along the motion; at an angle
    /// from it, multiply by its cosine.
    ///
    /// Its center is always at 3/8 of the depth. In a tank deeper than 1.5 times half its length
    /// that no longer matches [`Impulsive::height_walls`]; there, use
    /// [`Potential`](super::Potential).
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a point outside the
    /// liquid.
    pub fn impulsive_wall(&self, acceleration: Real, depth: Real) -> EResult<Real> {
        let z = 1.0 - self.basin.check_depth(depth)? / self.basin.depth;
        let root = math::sqrt(3.0);
        self.pressure(
            acceleration * self.basin.depth,
            root / 2.0 * (1.0 - z * z) * math::tanh(root / self.basin.slenderness()),
        )
    }

    /// Impulsive pressure on the floor, Pa, at a distance from the center along the motion, m.
    /// In a circular tank it is that of a strip along the motion, of the length of the diameter.
    ///
    /// # Errors
    /// Those of [`Self::impulsive_wall`].
    pub fn impulsive_floor(&self, acceleration: Real, x: Real) -> EResult<Real> {
        let x = self.basin.check_position(x)?;
        let root = math::sqrt(3.0);
        let (u, end) = (root * x / self.basin.depth, root / self.basin.slenderness());
        // sinh u/cosh end, without overflow.
        let ratio =
            (math::exp(u.abs() - end) - math::exp(-u.abs() - end)) / (1.0 + math::exp(-2.0 * end));
        self.pressure(
            acceleration * self.basin.depth,
            root / 2.0 * if u < 0.0 { -ratio } else { ratio },
        )
    }

    /// Convective pressure on the wall, Pa, for the acceleration of the convective mass, m/s². In
    /// a circular tank, on the diameter along the motion; at an angle `φ` from it, multiply by
    /// `(3 − cos²φ)·cos φ/2`.
    ///
    /// # Errors
    /// Those of [`Self::impulsive_wall`].
    pub fn convective_wall(&self, acceleration: Real, depth: Real) -> EResult<Real> {
        let (root, _) = constants(&self.basin.plan);
        let d = self.basin.check_depth(depth)? / self.basin.reach();
        let p = root * self.basin.slenderness();
        let q = (root * d).min(p);
        let ratio = math::exp(-q) * (1.0 + math::exp(-2.0 * (p - q))) / (1.0 + math::exp(-2.0 * p));
        self.pressure(acceleration * self.basin.reach(), self.crest() * ratio)
    }

    /// Convective pressure on the floor, Pa, at a distance from the center along the motion, m.
    ///
    /// # Errors
    /// Those of [`Self::impulsive_wall`].
    pub fn convective_floor(&self, acceleration: Real, x: Real) -> EResult<Real> {
        let (root, _) = constants(&self.basin.plan);
        let x = self.basin.check_position(x)? / self.basin.reach();
        let p = root * self.basin.slenderness();
        let sech = 2.0 * math::exp(-p) / (1.0 + math::exp(-2.0 * p));
        self.pressure(
            acceleration * self.basin.reach(),
            self.crest() * 1.5 * (x - x * x * x / 3.0) * sech,
        )
    }

    /// Pressure at the surface over density × acceleration × half the length.
    fn crest(&self) -> Real {
        match self.basin.plan {
            BasinPlan::Rectangular { .. } => 5.0 / 6.0,
            BasinPlan::Circular { .. } => 0.75,
        }
    }

    fn pressure(&self, scale: Real, shape: Real) -> EResult<Real> {
        finite(self.basin.density * scale * shape, "pressure (Pa)")
    }
}

/// Height of the wave at the wall, m, by the formula of Housner of 1963, for a displacement of
/// the convective mass relative to the tank, m, and its period, s. Good up to a wave of 0.2
/// times the depth and half the length, as he says.
///
/// In a circular tank its factor of 0.63 comes with his low convective mass and is unsafe: the
/// linear solution, [`SloshingMode::wave_height`](super::SloshingMode::wave_height), gives a
/// third more.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a period that is not
/// positive or a displacement so large that the formula has no value.
pub fn housner_wave_height(basin: &Basin, displacement: Real, period: Real) -> EResult<Real> {
    basin.check()?;
    let a = crate::not_negative(displacement, "displacement of the convective mass (m)")?;
    let omega = 2.0 * std::f64::consts::PI / crate::positive(period, "period (s)")?;
    let ratio = omega * omega * basin.reach() / basin.gravity;
    let (rise, bend) = match basin.plan {
        BasinPlan::Rectangular { .. } => (0.84, 1.0),
        BasinPlan::Circular { .. } => (0.63, 0.85),
    };
    let below = 1.0 - bend * a / basin.reach() * ratio * ratio;
    if below <= 0.0 {
        return Err(invalid(
            "Tank liquid: the displacement is too large for Housner's wave height; the surface \
             would break.",
        ));
    }
    finite(rise * a * ratio / below, "wave height (m)")
}
