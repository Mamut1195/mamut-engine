//! Pressure of layered ground with water and a uniform surcharge.
use super::{
    at_rest, finite, invalid, not_negative, positive, rankine_active, rankine_passive,
    Distribution, Segment,
};
use engine_core::math;
use engine_core::{EResult, Real};

/// What a layer pushes with: effective pressure
/// `p' = coefficient·σ'v + cohesion + cohesion_gradient·z`, `z` from the top of the layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lateral {
    /// Coefficient K, not negative.
    pub coefficient: Real,
    /// Part that does not depend on the vertical stress, Pa: `−2c√Ka` in the active case,
    /// `+2c√Kp` in the passive one. At the top of the layer.
    pub cohesion: Real,
    /// What `cohesion` changes per metre below the top of the layer, Pa/m: `∓2` times that of the
    /// undrained strength of a clay.
    pub cohesion_gradient: Real,
}

impl Lateral {
    /// A coefficient from any method, without cohesion.
    pub const fn cohesionless(coefficient: Real) -> Self {
        Self {
            coefficient,
            cohesion: 0.0,
            cohesion_gradient: 0.0,
        }
    }

    /// The same where `cohesion` changes by this much per metre below the top of the layer, Pa/m.
    pub const fn with_gradient(self, cohesion_gradient: Real) -> Self {
        Self {
            cohesion_gradient,
            ..self
        }
    }

    /// The same for a layer whose top is `depth` lower, m.
    pub fn lowered(self, depth: Real) -> Self {
        Self {
            cohesion: self.cohesion + self.cohesion_gradient * depth,
            ..self
        }
    }

    /// Wall that does not move, level ground; see [`at_rest`]. Cohesion does not count.
    ///
    /// # Errors
    /// Those of [`at_rest`].
    pub fn at_rest(friction_angle: Real, overconsolidation_ratio: Real) -> EResult<Self> {
        at_rest(friction_angle, overconsolidation_ratio).map(Self::cohesionless)
    }

    /// Wall that yields, vertical and smooth, level ground, friction φ (rad) and cohesion `c`
    /// (Pa): `Ka·σ'v − 2c√Ka`.
    ///
    /// # Errors
    /// Those of [`rankine_active`], and `ENG-E-0010` for a negative cohesion.
    pub fn rankine_active(friction_angle: Real, cohesion: Real) -> EResult<Self> {
        let k = rankine_active(friction_angle, 0.0)?;
        let c = not_negative(cohesion, "cohesion (Pa)")?;
        Ok(Self {
            coefficient: k,
            cohesion: -2.0 * c * math::sqrt(k),
            cohesion_gradient: 0.0,
        })
    }

    /// Wall pushed against the ground, vertical and smooth, level ground: `Kp·σ'v + 2c√Kp`.
    ///
    /// # Errors
    /// Those of [`rankine_passive`], and `ENG-E-0010` for a negative cohesion.
    pub fn rankine_passive(friction_angle: Real, cohesion: Real) -> EResult<Self> {
        let k = rankine_passive(friction_angle, 0.0)?;
        let c = not_negative(cohesion, "cohesion (Pa)")?;
        Ok(Self {
            coefficient: k,
            cohesion: 2.0 * c * math::sqrt(k),
            cohesion_gradient: 0.0,
        })
    }
}

/// Layer of constant thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// Vertical thickness, m.
    pub thickness: Real,
    /// Total unit weight above the water table, N/m³.
    pub unit_weight: Real,
    /// Total unit weight below the water table, N/m³, water included.
    pub saturated_unit_weight: Real,
    /// Its lateral pressure.
    pub lateral: Lateral,
}

/// Still water in the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    /// Depth of the water table, m, not negative. It may be below the layers.
    pub depth: Real,
    /// Unit weight, N/m³.
    pub unit_weight: Real,
}

/// What is in the crack that cohesion opens from the surface, down to where the effective
/// pressure stops being negative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Crack {
    /// Nothing but the groundwater, if the crack goes below its table.
    Dry,
    /// Water up to the surface, of this unit weight, N/m³, instead of the groundwater.
    Filled {
        /// Unit weight of the water, N/m³.
        unit_weight: Real,
    },
}

/// Layers from the surface down, with their water and a uniform load on the surface.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    /// Layers in order, reaching at least the foot of the wall.
    pub layers: Vec<Layer>,
    /// Water table, or none.
    pub water: Option<Water>,
    /// Uniform vertical load on the surface, Pa, not negative.
    pub surcharge: Real,
}

/// Pressures of a [`Ground`], each from the surface to the bottom of the layers. Their sum is
/// the total pressure.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundPressure {
    /// Effective pressure of the weight of the soil with its cohesion, never negative.
    pub soil: Distribution,
    /// What the surcharge adds to it. With cohesion it is less than `K·q` where `soil` is zero.
    pub surcharge: Distribution,
    /// Groundwater, and the water of a filled crack.
    pub water: Distribution,
    /// Depth of the crack with the surcharge in place, m, zero without a crack.
    pub crack_depth: Real,
}

impl Ground {
    /// Checks the data and returns the total thickness, m.
    pub(crate) fn check(&self) -> EResult<Real> {
        if self.layers.is_empty() {
            return Err(invalid("Earth pressure: give at least one layer."));
        }
        not_negative(self.surcharge, "surcharge (Pa)")?;
        if let Some(w) = self.water {
            not_negative(w.depth, "depth of the water table (m)")?;
            positive(w.unit_weight, "unit weight of the water (N/m³)")?;
        }
        let mut depth = 0.0;
        for layer in &self.layers {
            positive(layer.thickness, "thickness of a layer (m)")?;
            positive(layer.unit_weight, "unit weight of a layer (N/m³)")?;
            positive(
                layer.saturated_unit_weight,
                "saturated unit weight of a layer (N/m³)",
            )?;
            not_negative(layer.lateral.coefficient, "coefficient of a layer")?;
            finite(layer.lateral.cohesion, "cohesion part of a layer (Pa)")?;
            finite(
                layer.lateral.cohesion_gradient,
                "gradient of the cohesion part of a layer (Pa/m)",
            )?;
            let bottom = finite(depth + layer.thickness, "depth of the layers (m)")?;
            if bottom <= depth {
                return Err(invalid(
                    "Earth pressure: a layer is too thin for its depth.",
                ));
            }
            depth = bottom;
            if self
                .water
                .is_some_and(|w| w.depth < bottom && layer.saturated_unit_weight < w.unit_weight)
            {
                return Err(invalid(
                    "Earth pressure: a layer below the water table is lighter than water; give \
                     its total saturated unit weight, not the buoyant one.",
                ));
            }
        }
        Ok(depth)
    }

    /// Effective pressure of each layer on the wall plus the pressure of the water, exact.
    ///
    /// The soil does not pull: a negative effective pressure counts as zero. When it is negative
    /// from the surface down, a crack is open there and `crack` says what is in it. In a deeper
    /// layer it is only zero.
    ///
    /// For an undrained clay in total stresses, give φ = 0 and its total unit weights, without
    /// water in the ground.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for no layers, sizes or
    /// weights that are not positive, negative coefficients, surcharge or water depth, or a
    /// layer under water that is lighter than water.
    pub fn pressure(&self, crack: Crack) -> EResult<GroundPressure> {
        let height = self.check()?;
        if let Crack::Filled { unit_weight } = crack {
            positive(unit_weight, "unit weight of the water in the crack (N/m³)")?;
        }
        let table = self.water.map_or(height, |w| w.depth.min(height));
        let mut soil = Vec::new();
        let mut added = Vec::new();
        let mut crack_depth = 0.0;
        let mut cracked = true;
        let (mut top, mut stress) = (0.0, 0.0);
        for layer in &self.layers {
            let end = top + layer.thickness;
            let k = layer.lateral.coefficient;
            for (a, b, weight) in [
                (top, end.min(table), layer.unit_weight),
                (
                    top.max(table),
                    end,
                    layer.saturated_unit_weight - self.water.map_or(0.0, |w| w.unit_weight),
                ),
            ] {
                if b <= a {
                    continue;
                }
                // Effective pressure p(z) before cutting its negative part, without the
                // surcharge and with it.
                let own = layer.lateral.lowered(a - top);
                let start = k * stress + own.cohesion;
                let slope = k * weight + own.cohesion_gradient;
                let q = k * self.surcharge;
                stress += weight * (b - a);
                let bare = |z: Real| start + slope * (z - a);
                let loaded = |z: Real| start + q + slope * (z - a);
                let zero = |value: Real| {
                    // A strength that grows fast can also take the pressure down to zero.
                    (value < 0.0 && slope > 0.0 || value > 0.0 && slope < 0.0)
                        .then(|| a - value / slope)
                        .filter(|z| *z < b)
                };
                let (loaded_zero, bare_zero) = (zero(start + q), zero(start));
                if cracked && start + q < 0.0 {
                    crack_depth = loaded_zero.unwrap_or(b);
                    cracked = loaded_zero.is_none();
                } else {
                    cracked = false;
                }
                let zeros = if slope < 0.0 {
                    [bare_zero, loaded_zero]
                } else {
                    [loaded_zero, bare_zero]
                };
                let mut from = a;
                for to in zeros.into_iter().chain([Some(b)]).flatten() {
                    if to <= from {
                        continue;
                    }
                    let piece = |p: &dyn Fn(Real) -> Real| {
                        // The sign is that of the middle: rounding at a zero must not matter.
                        let on = p((from + to) / 2.0) > 0.0;
                        let at = |z: Real| if on { p(z).max(0.0) } else { 0.0 };
                        [at(from), at(to)]
                    };
                    let (without, with) = (piece(&bare), piece(&loaded));
                    let segment = |at: [Real; 2]| Segment {
                        top: from,
                        bottom: to,
                        at_top: at[0],
                        at_bottom: at[1],
                    };
                    soil.push(segment(without));
                    added.push(segment([with[0] - without[0], with[1] - without[1]]));
                    from = to;
                }
            }
            top = end;
        }
        Ok(GroundPressure {
            soil: Distribution::new(soil)?,
            surcharge: Distribution::new(added)?,
            water: self.water_pressure(crack, crack_depth, height)?,
            crack_depth,
        })
    }

    fn water_pressure(
        &self,
        crack: Crack,
        crack_depth: Real,
        height: Real,
    ) -> EResult<Distribution> {
        let mut segments = Vec::new();
        let mut line = |top: Real, bottom: Real, weight: Real, table: Real| {
            if bottom > top {
                segments.push(Segment {
                    top,
                    bottom,
                    at_top: weight * (top - table),
                    at_bottom: weight * (bottom - table),
                });
            }
        };
        let mut from = 0.0;
        if let Crack::Filled { unit_weight } = crack {
            line(0.0, crack_depth, unit_weight, 0.0);
            from = crack_depth;
        }
        let (table, weight) = self
            .water
            .map_or((height, 0.0), |w| (w.depth.min(height), w.unit_weight));
        line(from, table, 0.0, 0.0);
        line(from.max(table), height, weight, table);
        Distribution::new(segments)
    }
}
