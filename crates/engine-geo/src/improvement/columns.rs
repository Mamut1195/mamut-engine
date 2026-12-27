//! Stone columns.
//!
//! Priebe (1995) takes the column at failure inside a soil that pushes back as a liquid, and
//! gives the settlement of the soil alone over that of the improved ground, `n`:
//!
//! 1. `n0`, with a column that only bulges;
//! 2. `n1`, with the compression of the stone, whose constrained modulus is `Dc`;
//! 3. `n2 = fd·n1`, with the weight of the ground over that depth, that holds the column.
//!
//! `n` is never over that of a column and a soil that shorten together.
use super::{finite, friction, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Grid of columns with the load over them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    /// Area of a column over that of its cell.
    pub area_ratio: Real,
    /// Friction angle of the stone, rad.
    pub friction_angle: Real,
    /// Constrained modulus of the stone, Pa.
    pub modulus: Real,
    /// Weight of the stone, submerged under water, N/m³.
    pub unit_weight: Real,
    /// Even pressure on the ground, Pa.
    pub load: Real,
}

/// Layer of soil between the columns, from the top down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// m.
    pub thickness: Real,
    /// Constrained modulus of the soil, the inverse of `mv`, Pa.
    pub modulus: Real,
    /// Poisson's ratio of the soil; Priebe draws his charts with 1/3.
    pub poisson: Real,
    /// Submerged under water, N/m³.
    pub unit_weight: Real,
    /// Friction angle of the soil, rad; 0 in total stresses.
    pub friction_angle: Real,
    /// Cohesion of the soil, Pa.
    pub cohesion: Real,
}

/// A layer once improved, at its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Improved {
    /// `n0`.
    pub basic: Real,
    /// `n1`.
    pub compressible: Real,
    /// `n2`.
    pub factor: Real,
    /// `fd`.
    pub depth_factor: Real,
    /// Stress on the column over that on the soil, `pc/ps`.
    pub stress_ratio: Real,
    /// Part `m' = (n1 − 1)/n1` of the load on the columns, for the strength.
    pub share: Real,
    /// Of both as one soil, rad.
    pub friction_angle: Real,
    /// Of both as one soil, Pa.
    pub cohesion: Real,
    /// Settlement of the layer, m.
    pub settlement: Real,
    /// Settlement that it would have without columns, m.
    pub untreated: Real,
}

/// `f(µ, a)`, the reaction of the soil.
fn reaction(poisson: Real, a: Real) -> Real {
    (1.0 - poisson) * (1.0 - a) / (1.0 - 2.0 * poisson + a)
}

/// Basic improvement `n0` for an area ratio: `1 + a·[(½ + f)/(Kac·f) − 1]`, with `Kac` the active
/// pressure of the stone.
pub fn basic(area_ratio: Real, active: Real, poisson: Real) -> Real {
    1.0 + area_ratio * (concentration(area_ratio, active, poisson) - 1.0)
}

/// `pc/ps = (½ + f)/(Kac·f)`.
fn concentration(area_ratio: Real, active: Real, poisson: Real) -> Real {
    let f = reaction(poisson, area_ratio);
    (0.5 + f) / (active * f)
}

/// Area ratio whose `n0` is `ratio`, over 1: the root in (0, 1) of a quadratic.
fn area_of(ratio: Real, active: Real, poisson: Real) -> Real {
    let c = 2.0 * (1.0 - poisson);
    let g = c * (1.0 - active);
    let h = c * active * (ratio - 1.0);
    let b = 1.0 - 2.0 * poisson + g + h;
    2.0 * h / (b + math::sqrt(b * b + 4.0 * (1.0 - g) * h))
}

impl Columns {
    fn check(&self) -> EResult<()> {
        positive(self.area_ratio, "area ratio")?;
        if self.area_ratio >= 1.0 {
            return Err(invalid(
                "the area ratio must be under 1; check spacing and diameter.",
            ));
        }
        friction(self.friction_angle, "friction angle of the columns (rad)")?;
        positive(self.modulus, "constrained modulus of the columns (Pa)")?;
        not_negative(self.unit_weight, "unit weight of the columns (N/m³)")?;
        positive(self.load, "load (Pa)")?;
        Ok(())
    }

    /// Improves each layer, from the top down.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for values out of range, or for a
    /// stone that is no stiffer than a soil.
    pub fn improve(&self, layers: &[Layer]) -> EResult<Vec<Improved>> {
        self.check()?;
        let active = {
            let t = math::tan(std::f64::consts::FRAC_PI_4 - 0.5 * self.friction_angle);
            t * t
        };
        let at_rest = 1.0 - math::sin(self.friction_angle);
        let a = self.area_ratio;
        // Weights over the middle of the layer.
        let (mut stone, mut soil) = (0.0, 0.0);
        let mut found = Vec::with_capacity(layers.len());
        for layer in layers {
            layer.check()?;
            let ratio = self.modulus / layer.modulus;
            if ratio <= 1.0 {
                return Err(invalid(format!(
                    "the modulus of the columns, {} Pa, must be over that of the soil, {} Pa.",
                    self.modulus, layer.modulus
                )));
            }
            let poisson = layer.poisson;
            let half = 0.5 * layer.thickness;
            stone += self.unit_weight * half;
            soil += layer.unit_weight * half;

            let own = area_of(ratio, active, poisson);
            let reduced = 1.0 / (1.0 / a + (1.0 / own - 1.0));
            let compressible = basic(reduced, active, poisson);
            let stress_ratio = concentration(reduced, active, poisson);
            let on_column = self.load / (reduced + (1.0 - reduced) / stress_ratio);
            // 1/(1 + (K0c − Ws/Wc)/K0c·Wc/pc), without dividing by the weight.
            let left = 1.0 + (at_rest * stone - soil) / (at_rest * on_column);
            let most = (ratio / stress_ratio).max(1.0);
            let depth_factor = if left * most > 1.0 {
                (1.0 / left).max(1.0)
            } else {
                most
            };
            let factor = (depth_factor * compressible).min(1.0 + a * (ratio - 1.0));
            let share = 1.0 - 1.0 / compressible;
            let friction_angle = math::atan(
                share * math::tan(self.friction_angle)
                    + (1.0 - share) * math::tan(layer.friction_angle),
            );
            let untreated = self.load * layer.thickness / layer.modulus;
            found.push(Improved {
                basic: basic(a, active, poisson),
                compressible,
                factor,
                depth_factor,
                stress_ratio,
                share,
                friction_angle,
                cohesion: (1.0 - share) * layer.cohesion,
                settlement: finite(untreated / factor, "settlement of a layer (m)")?,
                untreated,
            });
            stone += self.unit_weight * half;
            soil += layer.unit_weight * half;
        }
        Ok(found)
    }
}

impl Layer {
    fn check(&self) -> EResult<()> {
        positive(self.thickness, "thickness of a layer (m)")?;
        positive(self.modulus, "constrained modulus of a layer (Pa)")?;
        not_negative(self.unit_weight, "unit weight of a layer (N/m³)")?;
        not_negative(self.cohesion, "cohesion of a layer (Pa)")?;
        if not_negative(self.friction_angle, "friction angle of a layer (rad)")?
            >= std::f64::consts::FRAC_PI_2
        {
            return Err(invalid(
                "the friction angle of a layer must be under π/2; angles are in rad.",
            ));
        }
        if not_negative(self.poisson, "Poisson's ratio of a layer")? >= 0.5 {
            return Err(invalid(
                "Poisson's ratio of a layer must be under 0.5: soil that keeps its volume is not improved by this method.",
            ));
        }
        Ok(())
    }
}

/// Undrained soil between two depths, m, for [`bulging`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clay {
    /// Top and bottom, m.
    pub depths: [Real; 2],
    /// Undrained strength, Pa.
    pub strength: Real,
}

/// Largest stresses on the top of a cell with undrained soil.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bulging {
    /// On the column, Pa.
    pub column: Real,
    /// Index of the soil where it bulges.
    pub layer: usize,
    /// On the soil, Pa.
    pub soil: Real,
    /// On the cell, Pa: `a·column + (1 − a)·soil`.
    pub load: Real,
}

/// Load that makes the columns bulge, by Barksdale and Bachus (1983).
///
/// A soil within three diameters of the top holds `bearing_factor` times its strength: 18 for
/// peats and very soft clays with a plasticity index over 30, 22 for other clays. Deeper, the
/// soil pushes back with nine times its strength. The soil itself takes five times the strength
/// of the first one, and no more than the stress of the column over `stress_ratio`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of range or no soils.
pub fn bulging(
    columns: &Columns,
    diameter: Real,
    bearing_factor: Real,
    stress_ratio: Real,
    soils: &[Clay],
) -> EResult<Bulging> {
    columns.check()?;
    positive(diameter, "diameter of the columns (m)")?;
    positive(bearing_factor, "bearing factor of the columns")?;
    if finite(stress_ratio, "stress ratio")? < 1.0 {
        return Err(invalid(
            "the stress ratio, of the columns over the soil, must be 1 or more.",
        ));
    }
    let sine = math::sin(columns.friction_angle);
    let passive = (1.0 + sine) / (1.0 - sine);
    let mut least: Option<(Real, usize)> = None;
    for (i, clay) in soils.iter().enumerate() {
        positive(clay.strength, "undrained strength (Pa)")?;
        let near = (clay.depths[0] < 3.0 * diameter).then_some(bearing_factor);
        let deep = (clay.depths[1] > 3.0 * diameter).then_some(9.0 * passive);
        for held in [near, deep].into_iter().flatten() {
            let stress = held * clay.strength;
            if least.is_none_or(|(most, _)| stress < most) {
                least = Some((stress, i));
            }
        }
    }
    let ((column, layer), Some(first)) = (
        least.ok_or_else(|| invalid("it needs a soil."))?,
        soils.first(),
    ) else {
        return Err(invalid("it needs a soil."));
    };
    let soil = (5.0 * first.strength).min(column / stress_ratio);
    let a = columns.area_ratio;
    Ok(Bulging {
        column,
        layer,
        soil,
        load: finite(a * column + (1.0 - a) * soil, "bulging load (Pa)")?,
    })
}
