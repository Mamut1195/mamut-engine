//! Liquid of a rigid tank by linear potential flow: exact for small waves.
//!
//! Each sloshing mode is a mass on a spring, and what the modes do not take moves with the tank.
//! The pressure of a mode is that of its own acceleration, which the caller takes from a
//! spectrum at its period; the impulsive one goes with the acceleration of the tank.
use super::basin::{Basin, BasinPlan, Convective, Impulsive};
use super::bessel;
use crate::numeric::vertical_wall;
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::{FRAC_PI_2, PI};

/// Exact solution of a [`Basin`] for a horizontal motion.
///
/// Pressures are on the wall toward which the liquid pushes. In a circular tank they are those
/// of the diameter along the motion; at an angle from it, multiply by its cosine. On the
/// opposite wall the sign changes. Their force counts both walls, so in a rectangular tank each
/// one takes half.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Potential {
    basin: Basin,
    /// Liquid that moves with the tank.
    pub impulsive: Impulsive,
}

/// One sloshing mode, from [`Potential::mode`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SloshingMode {
    basin: Basin,
    /// Wave number times half the length, or the radius.
    number: Real,
    /// Pressure on the wall at the surface over density × acceleration × half the length.
    share: Real,
    /// Its mass, heights, spring and period.
    pub lumped: Convective,
}

/// `cosh(p − q)/cosh(p)` for `0 ≤ q ≤ p`, without overflow.
fn cosh_ratio(p: Real, q: Real) -> Real {
    math::exp(-q) * (1.0 + math::exp(-2.0 * (p - q))) / (1.0 + math::exp(-2.0 * p))
}

/// `1/sinh(x)` without overflow.
fn csch(x: Real) -> Real {
    -2.0 * math::exp(-x) / math::exp_m1(-2.0 * x)
}

/// Wave number and share of the `n`-th antisymmetric mode, from 1.
fn wave(plan: &BasinPlan, n: usize) -> [Real; 2] {
    match plan {
        BasinPlan::Rectangular { .. } => {
            let k = (n as Real - 0.5) * PI;
            [k, 2.0 / (k * k)]
        }
        BasinPlan::Circular { .. } => {
            let k = bessel::j1_prime_root(n);
            [k, 2.0 / (k * k - 1.0)]
        }
    }
}

/// Mass of a mode over that of the liquid, and its two heights over the depth. `p` is the wave
/// number times the depth.
fn mode_mass(p: Real, share: Real) -> (Real, [Real; 2]) {
    let t = math::tanh(p);
    // (cosh p − 1)/sinh p = tanh(p/2)
    let walls = 1.0 - math::tanh(p / 2.0) / p;
    (share * t / p, [walls, walls + csch(p) / p])
}

impl Potential {
    /// Solves the liquid of a tank.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for values that are not
    /// positive or a depth outside `[0.01, 100]` times half the length, or the radius.
    pub fn new(basin: &Basin) -> EResult<Self> {
        basin.check()?;
        let eta = basin.slenderness();
        let modes = (40.0 / (PI * eta)).ceil().max(60.0) as usize;
        let (mut mass, mut walls, mut floor) = (0.0, 0.0, 0.0);
        let mut last = 0.0;
        for n in 1..=modes {
            let [k, share] = wave(&basin.plan, n);
            let (m, h) = mode_mass(k * eta, share);
            mass += m;
            walls += m * h[0];
            floor += m * h[1];
            last = k;
        }
        // The modes left out, as integrals: their hyperbolic functions are already 1.
        let k = last + FRAC_PI_2;
        let rest = match basin.plan {
            BasinPlan::Rectangular { .. } => 1.0 / (PI * k * k * eta),
            BasinPlan::Circular { .. } => -math::ln_1p(-1.0 / (k * k)) / (PI * eta),
        };
        let lower = 2.0 / (3.0 * PI * k * k * k * eta * eta);
        let impulsive = 1.0 - mass - rest;
        let walls = 0.5 - walls - rest + lower;
        // Moment of the floor if all the liquid moved with the tank.
        let rigid = match basin.plan {
            BasinPlan::Rectangular { .. } => 1.0 / (3.0 * eta * eta),
            BasinPlan::Circular { .. } => 1.0 / (4.0 * eta * eta),
        };
        let floor = 0.5 + rigid - floor - rest + lower;
        Ok(Self {
            basin: *basin,
            impulsive: Impulsive {
                mass: finite(impulsive * basin.mass(), "impulsive mass (kg)")?,
                height_walls: finite(walls / impulsive * basin.depth, "impulsive height (m)")?,
                height_with_floor: finite(floor / impulsive * basin.depth, "impulsive height (m)")?,
            },
        })
    }

    /// The `n`-th sloshing mode, from 1. The first one takes most of the convective mass.
    ///
    /// # Errors
    /// `ENG-E-0010` for mode 0 or beyond 1000.
    pub fn mode(&self, n: usize) -> EResult<SloshingMode> {
        if !(1..=1000).contains(&n) {
            return Err(invalid(
                "Tank liquid: sloshing modes are numbered from 1 to 1000.",
            ));
        }
        let basin = self.basin;
        let [number, share] = wave(&basin.plan, n);
        let p = number * basin.slenderness();
        let (mass, h) = mode_mass(p, share);
        let omega_squared = basin.gravity * number / basin.reach() * math::tanh(p);
        Ok(SloshingMode {
            basin,
            number,
            share,
            lumped: Convective::new(
                mass * basin.mass(),
                h.map(|h| h * basin.depth),
                omega_squared,
            ),
        })
    }

    /// Impulsive pressure on the wall, Pa, for an acceleration of the tank, m/s², at a depth
    /// below the surface, m.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a point outside the
    /// liquid.
    pub fn wall_pressure(&self, acceleration: Real, depth: Real) -> EResult<Real> {
        finite(acceleration, "acceleration (m/s²)")?;
        let s = self.basin.check_depth(depth)? / self.basin.depth;
        let eta = self.basin.slenderness();
        // The wall of an endless reservoir, plus what the other wall changes.
        let mut value = vertical_wall(s);
        let terms = 400 + (40.0 * eta) as usize;
        for i in 0..terms {
            let a = (i as Real + 0.5) * PI;
            let change = match self.basin.plan {
                BasinPlan::Rectangular { .. } => -2.0 / (1.0 + math::exp(2.0 * a / eta)),
                BasinPlan::Circular { .. } => bessel::i1_over_slope(a / eta) - 1.0,
            };
            value += 2.0 / (a * a) * math::sin(a * s) * change;
            if change.abs() < 1e-17 {
                break;
            }
        }
        finite(
            self.basin.density * acceleration * self.basin.depth * value,
            "impulsive pressure (Pa)",
        )
    }

    /// Impulsive pressure on the floor, Pa, at a distance from the center along the motion, m,
    /// positive toward the wall that is pushed.
    ///
    /// # Errors
    /// Those of [`Self::wall_pressure`].
    pub fn floor_pressure(&self, acceleration: Real, x: Real) -> EResult<Real> {
        finite(acceleration, "acceleration (m/s²)")?;
        let x = self.basin.check_position(x)? / self.basin.reach();
        let eta = self.basin.slenderness();
        let mut value = x;
        for n in 1..=(40.0 / (PI * eta)).ceil().max(4.0) as usize {
            let [k, share] = wave(&self.basin.plan, n);
            value -= share * shape(&self.basin.plan, k, x) * cosh_ratio(k * eta, k * eta);
        }
        finite(
            self.basin.density * acceleration * self.basin.reach() * value,
            "impulsive pressure (Pa)",
        )
    }
}

/// Mode along the motion, 1 at the wall; `x` over the distance to it.
fn shape(plan: &BasinPlan, k: Real, x: Real) -> Real {
    match plan {
        BasinPlan::Rectangular { .. } => math::sin(k * x) / math::sin(k),
        BasinPlan::Circular { .. } => {
            let value = bessel::j01(k * x.abs())[1] / bessel::j01(k)[1];
            if x < 0.0 {
                -value
            } else {
                value
            }
        }
    }
}

impl SloshingMode {
    fn pressure(&self, acceleration: Real, factor: Real) -> EResult<Real> {
        finite(acceleration, "acceleration (m/s²)")?;
        finite(
            self.basin.density * acceleration * self.basin.reach() * self.share * factor,
            "convective pressure (Pa)",
        )
    }

    /// Pressure on the wall, Pa, for the acceleration of this mode, m/s², at a depth below the
    /// surface, m.
    ///
    /// # Errors
    /// Those of [`Potential::wall_pressure`].
    pub fn wall_pressure(&self, acceleration: Real, depth: Real) -> EResult<Real> {
        let d = self.basin.check_depth(depth)? / self.basin.reach();
        let p = self.number * self.basin.slenderness();
        self.pressure(acceleration, cosh_ratio(p, (self.number * d).min(p)))
    }

    /// Pressure on the floor, Pa, at a distance from the center along the motion, m.
    ///
    /// # Errors
    /// Those of [`Potential::wall_pressure`].
    pub fn floor_pressure(&self, acceleration: Real, x: Real) -> EResult<Real> {
        let x = self.basin.check_position(x)? / self.basin.reach();
        let p = self.number * self.basin.slenderness();
        self.pressure(
            acceleration,
            shape(&self.basin.plan, self.number, x) * cosh_ratio(p, p),
        )
    }

    /// Height of the wave of this mode at the wall, m, above the surface at rest. Linear: a wave
    /// that is not small beside the depth and the length comes out low.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn wave_height(&self, acceleration: Real) -> EResult<Real> {
        Ok(self.pressure(acceleration, 1.0)? / (self.basin.density * self.basin.gravity))
    }
}
