//! Properties of a perimeter, the shear stress on it, and the stress that reinforcement adds.
use super::piece::sub;
use super::{Perimeter, Point};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Length, centroid and second moments of a perimeter per unit depth; multiplied by the
/// depth they are those of the vertical surface over it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Properties {
    /// Length, m.
    pub length: Real,
    /// Centroid, m.
    pub centroid: Point,
    /// About the axis along x through the centroid, `∫ (y − yc)² ds`, m³.
    pub xx: Real,
    /// About the axis along y through the centroid, `∫ (x − xc)² ds`, m³.
    pub yy: Real,
    /// Product, `∫ (x − xc)(y − yc) ds`, m³.
    pub xy: Real,
}

/// Forces that the column gives the slab, about the column center.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loads {
    /// Positive when it pushes the slab toward +z, N.
    pub shear: Real,
    /// Moment about x, right-hand rule, N·m.
    pub moment_x: Real,
    /// Moment about y, right-hand rule, N·m.
    pub moment_y: Real,
}

/// A stress and where it acts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Stress, Pa.
    pub stress: Real,
    /// Point of the perimeter, m.
    pub point: Point,
}

/// Linear shear stress on a perimeter, positive in the sense of the shear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stresses {
    /// Centroid of the perimeter, m.
    pub centroid: Point,
    /// Moments about the centroid that eccentric shear carries: the share of the moments
    /// about the column center plus those of the shear moved to the centroid, N·m.
    pub moments: [Real; 2],
    /// Stress of the shear alone, `V / (u d)`, Pa.
    pub uniform: Real,
    /// Change of stress per meter along x and y, Pa/m.
    pub gradient: [Real; 2],
    /// Largest stress on the perimeter.
    pub largest: Spot,
    /// Least stress on the perimeter.
    pub least: Spot,
}

/// Studs or vertical stirrups that cross the perimeter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reinforcement {
    /// Area of the legs of one row around the perimeter length, m².
    pub area: Real,
    /// Distance between rows away from the column, m.
    pub spacing: Real,
    /// Stress at which they yield, Pa.
    pub strength: Real,
    /// Cotangent of the angle of the crack, or strut, with the slab plane; 1 is 45°.
    pub cot: Real,
}

impl Properties {
    /// Principal second moments, largest first, and the angle from x of the axis of the
    /// largest, rad. About these axes the product is zero.
    #[must_use]
    pub fn principal(&self) -> ([Real; 2], Real) {
        let mean = (self.xx + self.yy) / 2.0;
        let half = (self.xx - self.yy) / 2.0;
        let radius = math::hypot(half, self.xy);
        let angle = math::atan2(-self.xy, half) / 2.0;
        ([mean + radius, mean - radius], angle)
    }
}

impl Stresses {
    /// Stress at a point of the perimeter, Pa.
    #[must_use]
    pub fn at(&self, point: Point) -> Real {
        let [x, y] = sub(point, self.centroid);
        self.uniform + self.gradient[0] * x + self.gradient[1] * y
    }
}

impl Perimeter {
    /// Length, m.
    #[must_use]
    pub fn length(&self) -> Real {
        self.pieces.iter().map(|piece| piece.length()).sum()
    }

    /// Length, centroid and second moments, exact for lines and arcs.
    #[must_use]
    pub fn properties(&self) -> Properties {
        let mut sums = [0.0; 6];
        for piece in &self.pieces {
            for (sum, value) in sums.iter_mut().zip(piece.integrals(self.center)) {
                *sum += value;
            }
        }
        let [length, x, y, xx, yy, xy] = sums;
        let (xc, yc) = (x / length, y / length);
        Properties {
            length,
            centroid: [self.center[0] + xc, self.center[1] + yc],
            xx: yy - length * yc * yc,
            yy: xx - length * xc * xc,
            xy: xy - length * xc * yc,
        }
    }

    /// Shear stress that varies linearly over the perimeter: the shear spreads evenly and
    /// each moment, after moving the shear to the centroid, carries its `fractions` share,
    /// from 0 to 1, as the bending of the perimeter with its full product of inertia.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a depth that is not
    /// positive, a fraction outside 0 to 1, or moments on a perimeter that lies on one line.
    pub fn stresses(&self, loads: Loads, depth: Real, fractions: [Real; 2]) -> EResult<Stresses> {
        positive(depth, "effective depth (m)")?;
        finite(loads.shear, "shear (N)")?;
        finite(loads.moment_x, "moment about x (N·m)")?;
        finite(loads.moment_y, "moment about y (N·m)")?;
        for fraction in fractions {
            if !(0.0..=1.0).contains(&finite(fraction, "moment fraction")?) {
                return Err(invalid("Each moment fraction must be between 0 and 1."));
            }
        }
        let p = self.properties();
        let [gx, gy] = p.centroid;
        let [cx, cy] = self.center;
        let mx = fractions[0] * (loads.moment_x + loads.shear * (cy - gy));
        let my = fractions[1] * (loads.moment_y - loads.shear * (cx - gx));
        let stiffness = p.xx * p.yy - p.xy * p.xy;
        let gradient = if mx == 0.0 && my == 0.0 {
            [0.0, 0.0]
        } else if stiffness <= 1e-12 * p.xx * p.yy {
            return Err(invalid(
                "The perimeter lies on one line and cannot carry a moment; give zero fractions.",
            ));
        } else {
            [
                -(mx * p.xy + my * p.xx) / (depth * stiffness),
                (mx * p.yy + my * p.xy) / (depth * stiffness),
            ]
        };
        let mut stresses = Stresses {
            centroid: p.centroid,
            moments: [mx, my],
            uniform: loads.shear / (p.length * depth),
            gradient,
            largest: Spot {
                stress: Real::NEG_INFINITY,
                point: p.centroid,
            },
            least: Spot {
                stress: Real::INFINITY,
                point: p.centroid,
            },
        };
        for point in self
            .pieces
            .iter()
            .flat_map(|piece| piece.candidates(gradient))
        {
            let stress = stresses.at(point);
            if stress > stresses.largest.stress {
                stresses.largest = Spot { stress, point };
            }
            if stress < stresses.least.stress {
                stresses.least = Spot { stress, point };
            }
        }
        Ok(stresses)
    }
}

impl Reinforcement {
    /// Stress that the reinforcement adds over a perimeter of some length, Pa. A crack at the
    /// strut angle through the effective depth `d` spans `d·cot` away from the column and
    /// crosses `d·cot / spacing` rows, spread evenly, so their force divided by `length · d`
    /// is `area · strength · cot / (spacing · length)`: the depth cancels.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values that are not finite and positive.
    pub fn stress(&self, length: Real) -> EResult<Real> {
        positive(self.area, "reinforcement area (m²)")?;
        positive(self.spacing, "reinforcement spacing (m)")?;
        positive(self.strength, "reinforcement strength (Pa)")?;
        positive(self.cot, "strut cotangent")?;
        positive(length, "perimeter length (m)")?;
        Ok(self.area * self.strength * self.cot / (self.spacing * length))
    }
}
