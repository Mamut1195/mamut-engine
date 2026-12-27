//! Soil reinforced by layers: what each layer pulls, and what holds it, per metre of wall.
//!
//! The mass has a vertical face, level layers from it back, and a surface that is level or rises
//! at one slope from the top of the face. For its stability as a block, take it as the soil on the
//! heel of a [`Wall`](super::Wall) without base, whose stem is the facing.
//!
//! - [`Mass::layers`] is the Simplified Method of the FHWA (Allen and others, 2001): the vertical
//!   stress is the weight above, whatever the thrust behind does. It is for level and sloping
//!   surfaces and for every reinforcement, with its own [`Profile`] of `K/Ka`.
//! - [`tilted`] gives instead the vertical stress of the Coherent Gravity Method, which adds the
//!   tilt that the thrust behind gives to the mass. It is for metallic reinforcement and a level
//!   surface.
//!
//! Neither sees a slip surface that cuts the layers and leaves the mass: check it with
//! [`crate::slope`], each layer as an [`Anchor`](crate::slope::Anchor).
use crate::earth_pressure::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::FRAC_PI_4;

/// How the reinforcement strains next to the soil at failure, which sets where the layers pull
/// most: from there back the soil holds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stretch {
    /// Less than the soil, as steel: a vertical line at 0.3 of the height, and from half of it
    /// down a straight one to the foot of the face.
    Inextensible,
    /// More than the soil, as geogrids and geotextiles: the plane of Rankine from the foot.
    Extensible,
}

/// Reinforced soil behind a vertical face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mass {
    /// Of the face, m.
    pub height: Real,
    /// Of the surface behind the face, rad, from 0 to less than the friction angle.
    pub slope: Real,
    /// Of the reinforced soil, N/m³.
    pub unit_weight: Real,
    /// Of the reinforced soil, rad.
    pub friction_angle: Real,
    /// Of the reinforcement.
    pub stretch: Stretch,
}

/// Value that goes in a line from the top of the face to a depth and stays from there down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    /// At the top.
    pub top: Real,
    /// From `depth` down.
    pub below: Real,
    /// m; the FHWA gives 6.
    pub depth: Real,
}

/// Geometry of a layer of reinforcement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// Below the top of the face, m.
    pub depth: Real,
    /// Height of face that it holds: up and down to halfway to its neighbors, or to the end of the
    /// face, m.
    pub spacing: Real,
    /// From the face to where it pulls most, m.
    pub active: Real,
    /// Behind that, m; zero if it does not get there.
    pub embedded: Real,
    /// Vertical stress of the soil for its pull, Pa: the weight above, with a slope as an even
    /// load of half of what it rises in 0.7 of the height.
    pub pulling: Real,
    /// Mean vertical stress of the soil on `embedded`, Pa.
    pub holding: Real,
}

impl Profile {
    /// Value at a depth.
    pub fn at(&self, depth: Real) -> Real {
        if depth >= self.depth {
            self.below
        } else {
            self.top + (self.below - self.top) * depth / self.depth
        }
    }
}

impl Mass {
    fn check(&self) -> EResult<()> {
        positive(self.height, "height of the face (m)")?;
        positive(
            self.unit_weight,
            "unit weight of the reinforced soil (N/m³)",
        )?;
        let phi = finite(self.friction_angle, "friction angle (rad)")?;
        if !(phi > 0.0 && phi < 2.0 * FRAC_PI_4) {
            return Err(invalid(
                "Reinforced soil: the friction angle must be between 0 and π/2; give it in radians.",
            ));
        }
        if not_negative(self.slope, "slope of the surface (rad)")? >= phi {
            return Err(invalid(
                "Reinforced soil: the surface must rise less than the friction angle.",
            ));
        }
        Ok(())
    }

    /// `tan²(45° − φ/2)`, that of a level surface, also under a slope, whose weight counts apart.
    pub fn coefficient(&self) -> Real {
        math::powi(math::tan(FRAC_PI_4 - self.friction_angle / 2.0), 2)
    }

    /// Cotangent of the plane of Rankine over the horizontal, that of the largest thrust with the
    /// force parallel to the surface.
    fn plane(&self) -> Real {
        let (phi, beta) = (self.friction_angle, self.slope);
        let lean = math::asin(math::sin(beta) / math::sin(phi));
        1.0 / math::tan(FRAC_PI_4 + (phi + beta - lean) / 2.0)
    }

    /// Distance of the vertical part of the line, and the height where it starts, for
    /// inextensible reinforcement: 0.3 of the height of the surface above it.
    fn elbow(&self) -> [Real; 2] {
        let whole = self.height / (1.0 - 0.3 * math::tan(self.slope));
        [0.3 * whole, whole / 2.0]
    }

    /// From the face to where the layers pull most, at a depth from its top, m.
    pub fn active(&self, depth: Real) -> Real {
        let up = (self.height - depth).max(0.0);
        match self.stretch {
            Stretch::Extensible => up * self.plane(),
            Stretch::Inextensible => {
                let [far, half] = self.elbow();
                far * (up / half).min(1.0)
            }
        }
    }

    /// Weight of the soil between the face and that line, up to the surface, N/m.
    pub fn active_weight(&self) -> EResult<Real> {
        self.check()?;
        let rise = math::tan(self.slope);
        let area = match self.stretch {
            Stretch::Extensible => {
                // Triangle whose far corner is where the plane meets the surface.
                let run = self.plane();
                self.height * self.height * run / (2.0 * (1.0 - rise * run))
            }
            Stretch::Inextensible => {
                let [far, half] = self.elbow();
                // The line reaches the surface at twice the elbow.
                far * (self.height + rise * far / 2.0 - half / 2.0)
            }
        };
        Ok(self.unit_weight * area)
    }

    /// Layers of reinforcement by their depth and length from the face, m, from the top down.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a height, weight, angle
    /// or slope out of range, no layers, or layers out of order or of the face.
    pub fn layers(&self, layers: &[[Real; 2]]) -> EResult<Vec<Layer>> {
        self.check()?;
        let rise = math::tan(self.slope);
        let mut last = 0.0;
        for (i, [depth, length]) in layers.iter().enumerate() {
            positive(*length, "length of a layer (m)")?;
            let after = i == 0 || *depth > last;
            if !after || !(0.0..=self.height).contains(&finite(*depth, "depth of a layer (m)")?) {
                return Err(invalid(
                    "Reinforced soil: give the layers from the top down, inside the face.",
                ));
            }
            last = *depth;
        }
        if layers.is_empty() {
            return Err(invalid("Reinforced soil: it needs at least one layer."));
        }
        let halfway = |i: usize| (layers[i][0] + layers[i + 1][0]) / 2.0;
        let found = layers.iter().enumerate().map(|(i, [depth, length])| {
            let from = if i == 0 { 0.0 } else { halfway(i - 1) };
            let to = if i + 1 == layers.len() {
                self.height
            } else {
                halfway(i)
            };
            let active = self.active(*depth);
            let embedded = (length - active).max(0.0);
            Layer {
                depth: *depth,
                spacing: to - from,
                active,
                embedded,
                pulling: self.unit_weight * (depth + 0.35 * self.height * rise),
                holding: self.unit_weight * (depth + (active + embedded / 2.0) * rise),
            }
        });
        Ok(found.collect())
    }
}

/// Even vertical stress, Pa, on a level of a mass `length` long, m, that carries `stress` there and
/// that the thrust behind tips with a moment about it, N·m/m: the whole force over
/// `length − 2e`, as Meyerhof. It is that of the Coherent Gravity Method.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a stress or a length out of
/// range, or a thrust that tips the mass.
pub fn tilted(stress: Real, length: Real, moment: Real) -> EResult<Real> {
    let force =
        not_negative(stress, "vertical stress (Pa)")? * positive(length, "length of the mass (m)")?;
    let moment = finite(moment, "moment of the thrust (N·m/m)")?;
    if force == 0.0 && moment == 0.0 {
        return Ok(0.0);
    }
    let kept = length - 2.0 * moment / force;
    if force == 0.0 || kept <= 0.0 {
        return Err(invalid(
            "Reinforced soil: the thrust behind tips the mass; make the layers longer.",
        ));
    }
    Ok(force / kept)
}
