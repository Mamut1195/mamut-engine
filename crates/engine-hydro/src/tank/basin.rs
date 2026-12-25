//! Liquid of a tank and the masses that stand for it in an earthquake.
use crate::{invalid, positive};
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Shape of the tank seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BasinPlan {
    /// Rectangle.
    Rectangular {
        /// Inner length along the motion, m.
        length: Real,
        /// Inner width across the motion, m.
        width: Real,
    },
    /// Circle.
    Circular {
        /// Inner radius, m.
        radius: Real,
    },
}

/// Liquid with a free surface in a tank with rigid walls, a flat floor and nothing inside.
///
/// Flexible walls, such as those of tall steel tanks, change the impulsive pressure and not the
/// convective one. A roof lower than the wave of the surface also changes both masses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Basin {
    /// Shape seen from above.
    pub plan: BasinPlan,
    /// Depth of the liquid, m, between 0.01 and 100 times half the length, or the radius.
    pub depth: Real,
    /// Density of the liquid, kg/m³.
    pub density: Real,
    /// Acceleration of gravity, m/s².
    pub gravity: Real,
}

/// Liquid that moves with the tank.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impulsive {
    /// Mass, kg.
    pub mass: Real,
    /// Height above the floor that gives the moment of the pressure on the walls, m: for the
    /// base of the walls.
    pub height_walls: Real,
    /// Height that adds the moment of the pressure on the floor, m: for what is below the floor,
    /// such as the foundation or the shaft of an elevated tank.
    pub height_with_floor: Real,
}

/// Liquid that sways with the surface, as a mass on a spring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Convective {
    /// Mass, kg.
    pub mass: Real,
    /// As in [`Impulsive::height_walls`], m.
    pub height_walls: Real,
    /// As in [`Impulsive::height_with_floor`], m.
    pub height_with_floor: Real,
    /// Stiffness of its spring, N/m.
    pub stiffness: Real,
    /// Period, s.
    pub period: Real,
}

impl Basin {
    pub(super) fn check(&self) -> EResult<()> {
        match self.plan {
            BasinPlan::Rectangular { length, width } => {
                positive(length, "length of the tank (m)")?;
                positive(width, "width of the tank (m)")?;
            }
            BasinPlan::Circular { radius } => {
                positive(radius, "radius of the tank (m)")?;
            }
        }
        positive(self.depth, "depth of the liquid (m)")?;
        positive(self.density, "density of the liquid (kg/m³)")?;
        positive(self.gravity, "acceleration of gravity (m/s²)")?;
        if !(0.01..=100.0).contains(&self.slenderness()) {
            return Err(invalid(
                "Tank liquid: the depth must be between 0.01 and 100 times half the length, or the \
                 radius.",
            ));
        }
        Ok(())
    }

    /// Half the length, or the radius, m.
    pub(super) fn reach(&self) -> Real {
        match self.plan {
            BasinPlan::Rectangular { length, .. } => length / 2.0,
            BasinPlan::Circular { radius } => radius,
        }
    }

    /// Depth over [`Self::reach`].
    pub(super) fn slenderness(&self) -> Real {
        self.depth / self.reach()
    }

    /// Mass of all the liquid, kg.
    pub fn mass(&self) -> Real {
        let area = match self.plan {
            BasinPlan::Rectangular { length, width } => length * width,
            BasinPlan::Circular { radius } => PI * radius * radius,
        };
        area * self.depth * self.density
    }

    /// Depth of a point of the wall below the surface.
    pub(super) fn check_depth(&self, depth: Real) -> EResult<Real> {
        if crate::not_negative(depth, "depth below the surface (m)")? > self.depth * (1.0 + 1e-9) {
            return Err(invalid(
                "Tank liquid: the point is below the floor; give its depth below the surface.",
            ));
        }
        Ok(depth.min(self.depth))
    }

    /// Distance from the center along the motion.
    pub(super) fn check_position(&self, x: Real) -> EResult<Real> {
        if crate::finite(x, "distance from the center (m)")?.abs() > self.reach() * (1.0 + 1e-9) {
            return Err(invalid(
                "Tank liquid: the point of the floor is beyond the wall; give its distance from the \
                 center.",
            ));
        }
        Ok(x.clamp(-self.reach(), self.reach()))
    }
}

impl Convective {
    pub(super) fn new(mass: Real, heights: [Real; 2], omega_squared: Real) -> Self {
        Self {
            mass,
            height_walls: heights[0],
            height_with_floor: heights[1],
            stiffness: mass * omega_squared,
            period: 2.0 * PI / engine_core::math::sqrt(omega_squared),
        }
    }
}
