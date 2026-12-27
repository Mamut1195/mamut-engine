//! Stiffness of the ground under a rigid rectangular footing, for its six motions: static, and at
//! a frequency with its damping.
//!
//! The ground is an elastic half space of shear modulus `G` and Poisson's ratio `ν`, and the
//! footing is stuck to it. The caller gives a `G` that already accounts for the strain in the
//! ground. Units are N, m, Pa, and rad.
//!
//! # Axes
//!
//! `x` and `y` lie on the base along the sides `width_x` and `width_y`, `z` is vertical, and
//! the origin is the centre of the base. A rotation is about the axis that names it: turning
//! about `x` lifts one of the two edges parallel to `x`, so `width_y` is its lever arm and
//! [`Stiffness::rotation_x`] is the small one when `width_x` is the long side.
//!
//! # Expressions
//!
//! Those of Pais and Kausel (1988), as NIST GCR 12-917-21 prints them in Tables 2-2a and 2-2b.
//! With `B` half of the short side, `L` half of the long one, and `D` the depth of the base:
//!
//! | Motion | At the surface | Factor for the depth |
//! |---|---|---|
//! | vertical | `GB/(1−ν) [3.1 (L/B)^0.75 + 1.6]` | `1 + (0.25 + 0.25 B/L)(D/B)^0.8` |
//! | along the long side | `GB/(2−ν) [6.8 (L/B)^0.65 + 2.4]` | `1 + (0.33 + 1.34/(1 + L/B))(D/B)^0.8` |
//! | along the short side | `GB/(2−ν) [6.8 (L/B)^0.65 + 0.8 L/B + 1.6]` | the same |
//! | about the long side | `GB³/(1−ν) [3.2 L/B + 0.8]` | `1 + D/B + 1.6/(0.35 + L/B) (D/B)²` |
//! | about the short side | `GB³/(1−ν) [3.73 (L/B)^2.4 + 0.27]` | `1 + D/B + 1.6/(0.35 + (L/B)⁴) (D/B)²` |
//! | about the vertical | `GB³ [4.25 (L/B)^2.45 + 4.06]` | `1 + (1.3 + 1.32 B/L)(D/B)^0.9` |
//!
//! They fit numerical solutions. At the surface they stay within 11 % of those that Gazetas
//! (1983) collects for `L/B` of 1, 2, and 4. The sources read give no range of validity. The
//! torsion of a deep footing is the least certain: Gazetas (1991) differs by up to 42 %.
//!
//! # Limits
//!
//! - The factors for the depth need soil in full contact with vertical sides as deep as the
//!   footing. With loose backfill or a thin slab under a column, `depth: 0.0` is the safe side.
//! - Below the surface a horizontal force also turns the footing. The reference solutions add a
//!   coupling `K_horizontal D/3` between both, which these six separate springs leave out:
//!   without it a rotation under a moment comes out up to 2 % small for `D = B/2`, 7 % for
//!   `D = B`, and 15 % for `D = 2B`.
//! - Each footing is alone. [`Ground::flexibility`](crate::settlement::Ground::flexibility) has
//!   the vertical effect of neighbours, layers, and consolidation; do not add this vertical
//!   spring to it, because both contain the settlement of the footing under its own load.
//! - No uplift, sliding, or yielding of the ground. [`Base::dynamic`] has the effect of the
//!   frequency of the motion.
//!
//! ```
//! use engine_geo::base_springs::Base;
//! let base = Base { width_x: 2.0, width_y: 2.0, depth: 0.0, shear_modulus: 10e6, poisson: 0.3 };
//! let k = base.stiffness()?;
//! // Square with B = 1 m at the surface: 4.7 G B / (1 − ν).
//! assert!((k.z / (4.7 * 10e6 / 0.7) - 1.0).abs() < 1e-12);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

mod dynamic;

pub use dynamic::{Damping, Dynamic};

/// Rigid rectangular footing and the ground around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Base {
    /// Side along `x`, m.
    pub width_x: Real,
    /// Side along `y`, m.
    pub width_y: Real,
    /// Depth of the base below the ground surface, with soil against the sides, m.
    pub depth: Real,
    /// Shear modulus of the ground, `E / (2 (1 + ν))`, Pa.
    pub shear_modulus: Real,
    /// Poisson's ratio of the ground, from 0 to 0.5.
    pub poisson: Real,
}

/// Springs at the centre of the base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stiffness {
    /// Horizontal force per displacement along `x`, N/m.
    pub x: Real,
    /// Horizontal force per displacement along `y`, N/m.
    pub y: Real,
    /// Vertical force per displacement, N/m.
    pub z: Real,
    /// Moment per rotation about the `x` axis, N·m/rad.
    pub rotation_x: Real,
    /// Moment per rotation about the `y` axis, N·m/rad.
    pub rotation_y: Real,
    /// Torque per rotation about the vertical, N·m/rad.
    pub rotation_z: Real,
}

fn invalid(message: String) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Base springs: {message}"))
}

fn finite(value: Real, what: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Base springs: {what} = {value} is not finite; give a finite value or check for overflow."),
        ))
    }
}

fn positive(value: Real, what: &str) -> EResult<()> {
    if finite(value, what)? > 0.0 {
        Ok(())
    } else {
        Err(invalid(format!("{what} = {value} must be positive.")))
    }
}

impl Base {
    fn check(&self) -> EResult<()> {
        positive(self.width_x, "side along x (m)")?;
        positive(self.width_y, "side along y (m)")?;
        positive(self.shear_modulus, "shear modulus (Pa)")?;
        if finite(self.depth, "depth of the base (m)")? < 0.0 {
            return Err(invalid(format!(
                "depth of the base (m) = {} must not be negative; give 0 at the surface.",
                self.depth
            )));
        }
        if !(0.0..=0.5).contains(&finite(self.poisson, "Poisson's ratio")?) {
            return Err(invalid(format!(
                "Poisson's ratio = {} must be from 0 to 0.5.",
                self.poisson
            )));
        }
        Ok(())
    }

    /// Stiffness for the six motions, each one on its own.
    ///
    /// # Errors
    /// `ENG-E-0008` for data or results that are not finite; `ENG-E-0010` for sides or a
    /// modulus that are not positive, a negative depth, or ν outside `[0, 0.5]`.
    pub fn stiffness(&self) -> EResult<Stiffness> {
        self.check()?;
        let half = 0.5 * self.width_x.min(self.width_y);
        let slenderness = 0.5 * self.width_x.max(self.width_y) / half;
        let depth = self.depth / half;
        let power = |exponent| math::powf(slenderness, exponent);

        let force = self.shear_modulus * half;
        let moment = force * half * half;
        let vertical = force / (1.0 - self.poisson) * (3.1 * power(0.75) + 1.6);
        let horizontal = force / (2.0 - self.poisson);
        let along_long = horizontal * (6.8 * power(0.65) + 2.4);
        let along_short = horizontal * (6.8 * power(0.65) + 0.8 * slenderness + 1.6);
        let rocking = moment / (1.0 - self.poisson);
        let about_long = rocking * (3.2 * slenderness + 0.8);
        let about_short = rocking * (3.73 * power(2.4) + 0.27);
        let torsion = moment * (4.25 * power(2.45) + 4.06);

        let deep = math::powf(depth, 0.8);
        let sway = 1.0 + (0.33 + 1.34 / (1.0 + slenderness)) * deep;
        let rock = |shape: Real| 1.0 + depth + 1.6 / (0.35 + shape) * depth * depth;
        let along_long = along_long * sway;
        let along_short = along_short * sway;
        let about_long = about_long * rock(slenderness);
        let about_short = about_short * rock(power(4.0));

        let long_x = self.width_x >= self.width_y;
        let in_axes = |long, short| if long_x { (long, short) } else { (short, long) };
        let (x, y) = in_axes(along_long, along_short);
        let (rotation_x, rotation_y) = in_axes(about_long, about_short);
        Ok(Stiffness {
            x: finite(x, "horizontal stiffness along x (N/m)")?,
            y: finite(y, "horizontal stiffness along y (N/m)")?,
            z: finite(
                vertical * (1.0 + (0.25 + 0.25 / slenderness) * deep),
                "vertical stiffness (N/m)",
            )?,
            rotation_x: finite(rotation_x, "stiffness about x (N·m/rad)")?,
            rotation_y: finite(rotation_y, "stiffness about y (N·m/rad)")?,
            rotation_z: finite(
                torsion * (1.0 + (1.3 + 1.32 / slenderness) * math::powf(depth, 0.9)),
                "stiffness about the vertical (N·m/rad)",
            )?,
        })
    }
}
