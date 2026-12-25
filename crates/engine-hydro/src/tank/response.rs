//! Liquid of a tank under given accelerations: what its parts do together.
use super::basin::{Basin, Convective, Impulsive};
use super::housner::{housner, Housner};
use super::potential::{Potential, SloshingMode};
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};

/// How maxima that do not come at the same time add up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Root of the sum of the squares, for periods far apart.
    Srss,
    /// Sum of the sizes: never below the real one.
    Sum,
}

impl Rule {
    /// The maxima together, not negative.
    pub fn join(self, values: impl IntoIterator<Item = Real>) -> Real {
        let values = values.into_iter();
        match self {
            Self::Srss => values.fold(0.0, math::hypot),
            Self::Sum => values.fold(0.0, |sum, v| sum + v.abs()),
        }
    }
}

/// Liquid of a tank as an impulsive mass and one or more convective ones, by either method.
#[derive(Clone, Debug, PartialEq)]
pub struct Liquid {
    basin: Basin,
    method: Method,
}

#[derive(Clone, Debug, PartialEq)]
enum Method {
    Housner(Housner),
    Potential(Potential, Vec<SloshingMode>),
}

/// Accelerations of a tank, m/s².
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion<'a> {
    /// Horizontal, of the tank and of the liquid that moves with it.
    pub impulsive: Real,
    /// Of each convective mass, as many as [`Liquid::convective`] has.
    pub convective: &'a [Real],
    /// Vertical, of a rigid tank.
    pub vertical: Real,
}

/// Largest pressures at a point, Pa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidPressure {
    /// Of the liquid that moves with the tank.
    pub impulsive: Real,
    /// Of the sloshing modes together.
    pub convective: Real,
    /// Of the vertical motion: the acceleration times the density and the depth.
    pub vertical: Real,
    /// The three together, without the one at rest.
    pub total: Real,
}

/// Forces of the liquid on a tank, with the rule of the caller, none negative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidForces {
    /// Horizontal force, N.
    pub shear: Real,
    /// Moment at the base of the walls, N·m.
    pub moment_walls: Real,
    /// Moment under the floor, with its pressure, N·m.
    pub moment_with_floor: Real,
    /// Height of the wave at the wall, m, with the pressure at the surface of each mode: for small
    /// waves.
    pub wave: Real,
}

impl Liquid {
    /// By [`housner`], with one convective mass.
    ///
    /// # Errors
    /// Those of [`housner`].
    pub fn housner(basin: &Basin) -> EResult<Self> {
        Ok(Self {
            basin: *basin,
            method: Method::Housner(housner(basin)?),
        })
    }

    /// By [`Potential`], with its first `modes` sloshing modes.
    ///
    /// # Errors
    /// Those of [`Potential::new`] and [`Potential::mode`].
    pub fn potential(basin: &Basin, modes: usize) -> EResult<Self> {
        let exact = Potential::new(basin)?;
        let modes = (1..=modes)
            .map(|n| exact.mode(n))
            .collect::<EResult<Vec<_>>>()?;
        Ok(Self {
            basin: *basin,
            method: Method::Potential(exact, modes),
        })
    }

    /// The impulsive mass.
    pub fn impulsive(&self) -> Impulsive {
        match &self.method {
            Method::Housner(h) => h.impulsive,
            Method::Potential(p, _) => p.impulsive,
        }
    }

    /// The convective masses, the longest period first.
    pub fn convective(&self) -> Vec<Convective> {
        match &self.method {
            Method::Housner(h) => vec![h.convective],
            Method::Potential(_, modes) => modes.iter().map(|m| m.lumped).collect(),
        }
    }

    fn check(&self, motion: &Motion<'_>) -> EResult<()> {
        let count = match &self.method {
            Method::Housner(_) => 1,
            Method::Potential(_, modes) => modes.len(),
        };
        if motion.convective.len() != count {
            return Err(invalid(format!(
                "Tank liquid: give one acceleration per convective mass, {count} in all."
            )));
        }
        finite(motion.impulsive, "impulsive acceleration (m/s²)")?;
        finite(motion.vertical, "vertical acceleration (m/s²)")?;
        for &a in motion.convective {
            finite(a, "convective acceleration (m/s²)")?;
        }
        Ok(())
    }

    fn pressure(
        &self,
        rule: Rule,
        motion: &Motion<'_>,
        depth: Real,
        impulsive: Real,
        convective: Vec<Real>,
    ) -> EResult<LiquidPressure> {
        let impulsive = impulsive.abs();
        let convective = rule.join(convective);
        let vertical = (self.basin.density * motion.vertical * depth).abs();
        Ok(LiquidPressure {
            impulsive,
            convective,
            vertical,
            total: finite(
                rule.join([impulsive, convective, vertical]),
                "pressure of the liquid (Pa)",
            )?,
        })
    }

    /// Pressure on the wall that the liquid pushes, at a depth below the surface, m. In a
    /// circular tank, on the diameter along the motion.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a point outside the
    /// liquid or a number of accelerations other than that of convective masses.
    pub fn wall(&self, motion: &Motion<'_>, depth: Real, rule: Rule) -> EResult<LiquidPressure> {
        self.check(motion)?;
        let a = motion.convective;
        let (rigid, waves) = match &self.method {
            Method::Housner(h) => (
                h.impulsive_wall(motion.impulsive, depth)?,
                vec![h.convective_wall(a[0], depth)?],
            ),
            Method::Potential(p, modes) => (
                p.wall_pressure(motion.impulsive, depth)?,
                modes
                    .iter()
                    .zip(a)
                    .map(|(m, a)| m.wall_pressure(*a, depth))
                    .collect::<EResult<_>>()?,
            ),
        };
        self.pressure(rule, motion, depth, rigid, waves)
    }

    /// Pressure on the floor, at a distance from the center along the motion, m.
    ///
    /// # Errors
    /// Those of [`Self::wall`].
    pub fn floor(&self, motion: &Motion<'_>, x: Real, rule: Rule) -> EResult<LiquidPressure> {
        self.check(motion)?;
        let a = motion.convective;
        let (rigid, waves) = match &self.method {
            Method::Housner(h) => (
                h.impulsive_floor(motion.impulsive, x)?,
                vec![h.convective_floor(a[0], x)?],
            ),
            Method::Potential(p, modes) => (
                p.floor_pressure(motion.impulsive, x)?,
                modes
                    .iter()
                    .zip(a)
                    .map(|(m, a)| m.floor_pressure(*a, x))
                    .collect::<EResult<_>>()?,
            ),
        };
        self.pressure(rule, motion, self.basin.depth, rigid, waves)
    }

    /// Forces of the liquid on the tank and the wave. The tank itself is not in them.
    ///
    /// # Errors
    /// Those of [`Self::wall`].
    pub fn forces(&self, motion: &Motion<'_>, rule: Rule) -> EResult<LiquidForces> {
        let still = Motion {
            impulsive: 0.0,
            vertical: 0.0,
            ..*motion
        };
        let wave = self.wall(&still, 0.0, rule)?.convective;
        let i = self.impulsive();
        let mut parts = vec![(
            motion.impulsive * i.mass,
            i.height_walls,
            i.height_with_floor,
        )];
        for (c, a) in self.convective().iter().zip(motion.convective) {
            parts.push((a * c.mass, c.height_walls, c.height_with_floor));
        }
        Ok(LiquidForces {
            shear: finite(rule.join(parts.iter().map(|p| p.0)), "shear (N)")?,
            moment_walls: finite(rule.join(parts.iter().map(|p| p.0 * p.1)), "moment (N·m)")?,
            moment_with_floor: finite(rule.join(parts.iter().map(|p| p.0 * p.2)), "moment (N·m)")?,
            wave: finite(
                wave / (self.basin.density * self.basin.gravity),
                "height of the wave (m)",
            )?,
        })
    }
}
