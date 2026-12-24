//! Loads on the surface of an elastic half space: stress and displacement.
use super::{finite, invalid, non_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Isotropic linear elastic soil.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elastic {
    /// Young's modulus E, Pa.
    pub modulus: Real,
    /// Poisson's ratio ν, from 0 to 0.5; 0.5 is undrained.
    pub poisson: Real,
}

impl Elastic {
    pub(super) fn check(&self) -> EResult<()> {
        positive(self.modulus, "Young's modulus (Pa)")?;
        finite(self.poisson, "Poisson's ratio")?;
        if !(0.0..=0.5).contains(&self.poisson) {
            return Err(invalid(format!(
                "Poisson's ratio = {} must be from 0 to 0.5.",
                self.poisson
            )));
        }
        Ok(())
    }
}

/// Rectangle with a uniform pressure on the loaded plane, sides along `x` and `y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footing {
    /// Centre, m.
    pub x: Real,
    /// Centre, m.
    pub y: Real,
    /// Side along `x`, m.
    pub width_x: Real,
    /// Side along `y`, m.
    pub width_y: Real,
    /// Uniform pressure, Pa, positive downward. A negative one unloads.
    pub pressure: Real,
}

/// Vertical force on the loaded plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLoad {
    /// Position, m.
    pub x: Real,
    /// Position, m.
    pub y: Real,
    /// Force, N, positive downward.
    pub force: Real,
}

pub(super) fn point(x: Real, y: Real, z: Real) -> EResult<()> {
    finite(x, "x (m)")?;
    finite(y, "y (m)")?;
    non_negative(z, "depth z (m)").map(|_| ())
}

/// `atan(xy / (z R))`, written with `atan2` so that it holds at `z = 0` too.
fn solid_angle(x: Real, y: Real, z: Real, r: Real) -> Real {
    math::atan2(x * y, z * r)
}

/// `1 / (a² + z²)`, the part of [`stress_kernel`] that depends on one side only.
pub(super) fn stress_side(a: Real, z: Real) -> Real {
    1.0 / (a * a + z * z)
}

/// Integral of the point-load stress over `[0, x] × [0, y]`, over the pressure, with
/// [`stress_side`] of `x` and of `y`. Odd in `x` and in `y`, so four signed corners give any
/// rectangle; and the same, bit for bit, when `x` and `y` change places.
pub(super) fn stress_kernel(x: Real, y: Real, z: Real, side_x: Real, side_y: Real) -> Real {
    let r = math::sqrt(x * x + y * y + z * z);
    let edges = if z == 0.0 {
        0.0
    } else {
        x * y * z / r * (side_x + side_y)
    };
    (solid_angle(x, y, z, r) + edges) / (2.0 * PI)
}

/// `ln √(a² + z²)`, the part of [`Displacement::kernel`] that depends on one side only.
pub(super) fn displacement_side(a: Real, z: Real) -> Real {
    math::ln(math::hypot(a, z))
}

/// `a asinh(b / √(a² + z²))`, written with logarithms that stay finite as `a` and `z` vanish.
fn log_term(a: Real, b: Real, r: Real, side: Real) -> Real {
    if a == 0.0 || b == 0.0 {
        return 0.0;
    }
    a * b.signum() * (math::ln(b.abs() + r) - side)
}

/// Integral of the point-load displacement over a rectangle from the origin, times
/// 2πE / (1 + ν), in the two parts that do not depend on ν.
#[derive(Clone, Copy)]
pub(super) struct Displacement {
    /// `∫∫ z² / R³`.
    angle: Real,
    /// `∫∫ 1 / R`.
    inverse_distance: Real,
}

impl Displacement {
    /// Over `[0, x] × [0, y]`, with [`displacement_side`] of `x` and of `y`. Odd in `x` and in
    /// `y`, and the same, bit for bit, when they change places.
    pub(super) fn kernel(x: Real, y: Real, z: Real, side_x: Real, side_y: Real) -> Self {
        let r = math::sqrt(x * x + y * y + z * z);
        let angle = z * solid_angle(x, y, z, r);
        Self {
            angle,
            inverse_distance: log_term(x, y, r, side_x) + log_term(y, x, r, side_y) - angle,
        }
    }

    pub(super) fn with(self, poisson: Real) -> Real {
        self.angle + 2.0 * (1.0 - poisson) * self.inverse_distance
    }
}

impl Footing {
    pub(super) fn check(&self) -> EResult<()> {
        finite(self.x, "footing centre x (m)")?;
        finite(self.y, "footing centre y (m)")?;
        positive(self.width_x, "footing side along x (m)")?;
        positive(self.width_y, "footing side along y (m)")?;
        finite(self.pressure, "footing pressure (Pa)").map(|_| ())
    }

    /// Plan area, m².
    pub fn area(&self) -> Real {
        self.width_x * self.width_y
    }

    /// Sides `[x1, x2, y1, y2]` of the rectangle measured from the point.
    pub(super) fn sides_from(&self, x: Real, y: Real) -> [Real; 4] {
        [
            self.x - 0.5 * self.width_x - x,
            self.x + 0.5 * self.width_x - x,
            self.y - 0.5 * self.width_y - y,
            self.y + 0.5 * self.width_y - y,
        ]
    }

    /// Displacement for a unit value of the summed [`Displacement::with`], m.
    pub(super) fn displacement_scale(&self, soil: Elastic) -> Real {
        self.pressure * (1.0 + soil.poisson) / (2.0 * PI * soil.modulus)
    }

    /// Sum of `kernel` over the four corners, measured from the point, with alternating signs.
    fn corners(&self, x: Real, y: Real, kernel: impl Fn(Real, Real) -> Real) -> Real {
        let [x1, x2, y1, y2] = self.sides_from(x, y);
        kernel(x2, y2) - kernel(x1, y2) - kernel(x2, y1) + kernel(x1, y1)
    }

    /// Increase of vertical stress at `(x, y)` and depth `z`, Pa, positive in compression.
    ///
    /// The point load gives `3 P z³ / (2π R⁵)`. Over `[0, x] × [0, y]` its integral is
    /// `(1/2π) [atan(xy / zR) + xyz / R · (1 / (x² + z²) + 1 / (y² + z²))]`, with
    /// `R² = x² + y² + z²`. The usual tables write the angle as `atan(2mn√V / (V − m²n²))`,
    /// which jumps by π where `m²n² = V`; `xy / zR` keeps the sign of `xy`, so the angle
    /// stays in (−π/2, π/2) and four signed corners give any point, inside or outside.
    /// At `z = 0` it is the limit from below: the pressure inside, half on a side,
    /// a quarter at a corner, zero outside.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for sides that are not
    /// positive or a negative depth.
    pub fn stress_at(&self, x: Real, y: Real, z: Real) -> EResult<Real> {
        self.check()?;
        point(x, y, z)?;
        let factor = self.corners(x, y, |a, b| {
            stress_kernel(a, b, z, stress_side(a, z), stress_side(b, z))
        });
        finite(self.pressure * factor, "stress increase (Pa)")
    }

    /// Vertical displacement at `(x, y)` and depth `z` of a flexible footing on a
    /// homogeneous half space, m, positive downward.
    ///
    /// The point load gives `P (1 + ν) / (2π E R) · [z² / R² + 2 (1 − ν)]`. Over
    /// `[0, x] × [0, y]`, `∫∫ z² / R³ = z atan(xy / zR)` and
    /// `∫∫ 1 / R = x asinh(y / √(x² + z²)) + y asinh(x / √(y² + z²)) − z atan(xy / zR)`.
    /// At `z = 0` this is `q (1 − ν²) / (π E) · [x asinh(y / x) + y asinh(x / y)]`.
    ///
    /// # Errors
    /// As [`Self::stress_at`], and `ENG-E-0010` for E ≤ 0 or ν outside `[0, 0.5]`.
    pub fn displacement_at(&self, x: Real, y: Real, z: Real, soil: Elastic) -> EResult<Real> {
        self.check()?;
        soil.check()?;
        point(x, y, z)?;
        let factor = self.corners(x, y, |a, b| {
            let sides = [displacement_side(a, z), displacement_side(b, z)];
            Displacement::kernel(a, b, z, sides[0], sides[1]).with(soil.poisson)
        });
        finite(self.displacement_scale(soil) * factor, "displacement (m)")
    }

    /// Estimate of the settlement of a rigid footing on a homogeneous half space, m:
    /// the exact rigid disc of [`rigid_disc`] with the same area and force.
    ///
    /// For a square it gives `(√π / 2) q B (1 − ν²) / E = 0.886 q B (1 − ν²) / E`, between
    /// the corner (0.561) and the centre (1.122) of the flexible square. Its error grows
    /// with the ratio of the sides and is not quantified here.
    ///
    /// # Errors
    /// As [`Self::displacement_at`].
    pub fn rigid_settlement(&self, soil: Elastic) -> EResult<Real> {
        self.check()?;
        let radius = math::sqrt(self.area() / PI);
        rigid_disc(self.pressure * self.area(), radius, soil)
    }
}

impl PointLoad {
    /// Increase of vertical stress at `(x, y)` and depth `z`, Pa: `3 P z³ / (2π R⁵)`.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a negative depth or
    /// the point of application itself, where the stress is infinite.
    pub fn stress_at(&self, x: Real, y: Real, z: Real) -> EResult<Real> {
        finite(self.x, "point load x (m)")?;
        finite(self.y, "point load y (m)")?;
        finite(self.force, "point load force (N)")?;
        point(x, y, z)?;
        let r = math::sqrt((x - self.x) * (x - self.x) + (y - self.y) * (y - self.y) + z * z);
        if r == 0.0 {
            return Err(invalid(
                "the stress of a point load is infinite at its point of application; ask at another point."
                    .into(),
            ));
        }
        let ratio = z / r;
        finite(
            3.0 * self.force / (2.0 * PI * r * r) * ratio * ratio * ratio,
            "stress increase (Pa)",
        )
    }
}

/// Increase of vertical stress of several footings at `(x, y)` and depth `z`, Pa.
///
/// # Errors
/// As [`Footing::stress_at`] for each footing.
pub fn stress_at(footings: &[Footing], x: Real, y: Real, z: Real) -> EResult<Real> {
    let mut total = 0.0;
    for footing in footings {
        total += footing.stress_at(x, y, z)?;
    }
    finite(total, "stress increase (Pa)")
}

/// Settlement of a rigid disc on a homogeneous half space, m: `P (1 − ν²) / (2 a E)`.
///
/// Exact for a frictionless rigid disc of radius `a` (Boussinesq). With `q = P / (πa²)`
/// and diameter `B` it is `q B (1 − ν²) (π/4) / E`.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a radius or modulus that
/// is not positive, or ν outside `[0, 0.5]`.
pub fn rigid_disc(force: Real, radius: Real, soil: Elastic) -> EResult<Real> {
    finite(force, "disc force (N)")?;
    positive(radius, "disc radius (m)")?;
    soil.check()?;
    let compliance = (1.0 - soil.poisson * soil.poisson) / (2.0 * radius * soil.modulus);
    finite(force * compliance, "disc settlement (m)")
}
