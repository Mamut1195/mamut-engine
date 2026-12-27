//! Period and damping of a structure on ground that yields under its footing.
//!
//! The structure is one mass on a column, `m` at a height `h`, fixed to a rigid footing whose
//! ground has the springs and dashpots of [`Base::dynamic`]. A force at the mass moves it by the
//! bending of the column, by the slide of the footing and by its rotation, so
//!
//! `T̃/T = √(1 + k/kx + k·h²/kθ)`
//!
//! and each part damps in proportion to the energy that it holds, as in equations 2-7, 2-10, and
//! 2-11 of NIST GCR 12-917-21, with exponents of 2 for the ground. The stiffness of the ground is
//! that at `T̃`, by iteration. The mass and the inertia of the footing do not count, nor does the
//! change of the motion of the ground that a wide or deep footing sees.
//!
//! Units are N, m, kg, s and rad.
use crate::base_springs::{Base, Dynamic};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};
use std::f64::consts::TAU;

/// Direction of the motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Along `x`: the footing turns about `y`.
    X,
    /// Along `y`: it turns about `x`.
    Y,
}

/// A mass on a column with its base fixed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oscillator {
    /// Mass that moves with the mode, kg.
    pub mass: Real,
    /// Stiffness with a fixed base, N/m: `m·(2π/T)²`.
    pub stiffness: Real,
    /// From the base of the footing to the center of the forces of the mode, m.
    pub height: Real,
    /// Part of critical damping with a fixed base.
    pub damping: Real,
    /// 2 for the damping of a real structure, by hysteresis, or 3 for a viscous one.
    pub exponent: Real,
}

/// The same mass on its ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coupled {
    /// `T̃`, s.
    pub period: Real,
    /// `T̃/T`.
    pub lengthening: Real,
    /// `β0 = βf + βi/(T̃/T)^n`.
    pub damping: Real,
    /// `βf`, what the ground adds.
    pub foundation_damping: Real,
    /// Ground at `T̃`.
    pub ground: Dynamic,
    /// Steps of the iteration.
    pub iterations: usize,
}

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Soil-structure: {message}"))
}

fn finite(value: Real, what: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Soil-structure: {what} = {value} is not finite; give a finite value or check for overflow."),
        ))
    }
}

fn positive(value: Real, what: &str) -> EResult<()> {
    if finite(value, what)? > 0.0 {
        Ok(())
    } else {
        Err(invalid(&format!("{what} = {value} must be positive.")))
    }
}

fn ratio(value: Real, what: &str) -> EResult<()> {
    if (0.0..1.0).contains(&finite(value, what)?) {
        Ok(())
    } else {
        Err(invalid(&format!(
            "{what} = {value} must be from 0 to 1, as a part of critical damping."
        )))
    }
}

impl Oscillator {
    /// The structure on the ground of a footing. `soil_damping` is that of the ground by
    /// hysteresis, a part of critical damping, for the strain that `base` has in its modulus.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for data out of range, or when the iteration does not end.
    pub fn on(
        &self,
        base: &Base,
        density: Real,
        soil_damping: Real,
        direction: Direction,
    ) -> EResult<Coupled> {
        positive(self.mass, "mass (kg)")?;
        positive(self.stiffness, "stiffness of the structure (N/m)")?;
        positive(self.height, "height of the mass (m)")?;
        ratio(self.damping, "damping of the structure")?;
        ratio(soil_damping, "damping of the ground")?;
        if !(2.0..=3.0).contains(&finite(self.exponent, "exponent of the damping")?) {
            return Err(invalid(
                "the exponent of the damping goes from 2, by hysteresis, to 3, viscous.",
            ));
        }
        let fixed = math::sqrt(self.stiffness / self.mass);
        positive(fixed, "angular frequency of the structure (rad/s)")?;
        let mut lengthening = 1.0;
        for iterations in 1..=100 {
            let ground = base.dynamic(density, fixed / lengthening)?;
            let (k, radiation) = (ground.stiffness, ground.radiation);
            let (slide, turn, slides, turns) = match direction {
                Direction::X => (k.x, k.rotation_y, radiation.x, radiation.rotation_y),
                Direction::Y => (k.y, k.rotation_x, radiation.y, radiation.rotation_x),
            };
            // Parts of the movement of the mass over that of the column alone.
            let slide = self.stiffness / slide;
            let turn = self.stiffness * self.height * self.height / turn;
            let square = finite(1.0 + slide + turn, "square of the lengthening")?;
            let next = math::sqrt(square);
            let change = (next - lengthening).abs();
            lengthening = next;
            if change <= 1e-12 * next {
                let foundation_damping =
                    ((slide + turn) * soil_damping + slide * slides + turn * turns) / square;
                return Ok(Coupled {
                    period: TAU / fixed * lengthening,
                    lengthening,
                    damping: foundation_damping
                        + self.damping / math::powf(lengthening, self.exponent),
                    foundation_damping,
                    ground,
                    iterations,
                });
            }
        }
        Err(invalid(
            "the period does not settle with the stiffness of the ground at it; check the data.",
        ))
    }
}
