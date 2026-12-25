//! Stability of the bottom of an excavation.
use super::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Braced excavation in clay, in total stresses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClayBottom {
    /// Depth of the excavation, m.
    pub excavation: Real,
    /// Its width, m.
    pub width: Real,
    /// Total unit weight of the ground above the bottom, N/m³.
    pub unit_weight: Real,
    /// Uniform load on the ground around, Pa.
    pub surcharge: Real,
    /// Undrained shear strength under the bottom, Pa.
    pub strength: Real,
}

impl ClayBottom {
    /// Vertical stress around the excavation at its bottom, Pa.
    fn stress(&self) -> EResult<Real> {
        positive(self.excavation, "depth of the excavation (m)")?;
        positive(self.width, "width of the excavation (m)")?;
        positive(self.unit_weight, "unit weight (N/m³)")?;
        not_negative(self.surcharge, "surcharge (Pa)")?;
        positive(self.strength, "undrained strength (Pa)")?;
        finite(
            self.unit_weight * self.excavation + self.surcharge,
            "vertical stress (Pa)",
        )
    }

    /// Factor of safety against heave by the mechanism of Terzaghi: a block beside the
    /// excavation, 0.7 times as wide as it, sinks as a footing with the strength of the ground
    /// around, `side_strength`, Pa, on its outer face. `None` if that strength holds the block
    /// by itself.
    ///
    /// `firm` is the depth of a firm layer under the bottom, m, which narrows the block, or
    /// `None`. `bearing_factor` is 5.7 for Terzaghi. For excavations deeper than wide use
    /// [`Self::bjerrum_eide`], because the block does not reach the surface. A wall that goes
    /// below the bottom is not counted.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite and `ENG-E-0010` for values out of range.
    pub fn terzaghi(
        &self,
        side_strength: Real,
        firm: Option<Real>,
        bearing_factor: Real,
    ) -> EResult<Option<Real>> {
        let stress = self.stress()?;
        not_negative(side_strength, "strength around the excavation (Pa)")?;
        positive(bearing_factor, "bearing factor")?;
        let mut block = 0.7 * self.width;
        if let Some(firm) = firm {
            block = block.min(positive(firm, "depth of the firm layer (m)")?);
        }
        let push = stress * block - side_strength * self.excavation;
        Ok((push > 0.0).then(|| bearing_factor * self.strength * block / push))
    }

    /// Factor of safety against heave of Bjerrum and Eide, `Nc·su/(γ·H + q)`: the bottom fails
    /// as a deep footing upside down, without the strength of the ground above it.
    ///
    /// `bearing_factor` is that of a footing as deep as the excavation; see [`skempton`].
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite and `ENG-E-0010` for values out of range.
    pub fn bjerrum_eide(&self, bearing_factor: Real) -> EResult<Real> {
        let stress = self.stress()?;
        Ok(positive(bearing_factor, "bearing factor")? * self.strength / stress)
    }
}

/// Bearing factor of Skempton for clay, `5·(1 + 0.2·D/B)·(1 + 0.2·B/L)`, with `D/B` up to 2.5.
/// `width` is the smaller side.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite and `ENG-E-0010` for sizes that are not positive
/// or a length under the width.
pub fn skempton(depth: Real, width: Real, length: Real) -> EResult<Real> {
    not_negative(depth, "depth (m)")?;
    positive(width, "width (m)")?;
    if finite(length, "length (m)")? < width {
        return Err(invalid("the length must not be under the width."));
    }
    Ok(5.0 * (1.0 + 0.2 * (depth / width).min(2.5)) * (1.0 + 0.2 * width / length))
}

/// Water that flows up into an excavation in uniform deep soil, under the toe of a wall.
///
/// The solution is exact for a wall alone in soil without end, level on both sides. A real
/// excavation has more soil behind the wall, which only slows the water down, so it is safe. It
/// is **not** safe in an excavation narrower than about twice the embedment, where the water of
/// both sides meets, nor over a more permeable layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piping {
    /// Head between the water behind and in front, m.
    pub head: Real,
    /// Depth of the wall under the bottom of the excavation, m.
    pub embedment: Real,
    /// Total unit weight of the saturated soil, N/m³.
    pub saturated_unit_weight: Real,
    /// Unit weight of the water, N/m³.
    pub water_unit_weight: Real,
}

/// Mean head at the toe over half the embedment, as a fraction of the head between both sides.
const TERZAGHI_PRISM: Real = 0.353_961_155_402;

impl Piping {
    /// Weight of the soil over that of the water it must hold per unit of gradient.
    fn check(&self) -> EResult<Real> {
        positive(self.head, "head (m)")?;
        positive(self.embedment, "embedment (m)")?;
        positive(self.water_unit_weight, "unit weight of the water (N/m³)")?;
        let soil = finite(self.saturated_unit_weight, "saturated unit weight (N/m³)")?;
        if soil <= self.water_unit_weight {
            return Err(invalid(
                "the saturated unit weight must be above that of the water.",
            ));
        }
        Ok(soil / self.water_unit_weight - 1.0)
    }

    /// Critical gradient over the gradient at the surface next to the wall, `head/(π·D)`: safety
    /// against the first grains going up.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite and `ENG-E-0010` for values out of range.
    pub fn exit_factor(&self) -> EResult<Real> {
        Ok(self.check()? * std::f64::consts::PI * self.embedment / self.head)
    }

    /// Weight of the prism of soil next to the wall, as deep as the embedment and half as wide,
    /// over the push of the water under it: the check of Terzaghi against heave.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite and `ENG-E-0010` for values out of range.
    pub fn prism_factor(&self) -> EResult<Real> {
        Ok(self.check()? * self.embedment / (TERZAGHI_PRISM * self.head))
    }
}

/// Free length of an anchor, m, for its bond to start behind the wedge that the wall pulls: the
/// plane at `45° + φ/2` that rises from the wall at the depth `wedge`.
///
/// `anchor` is the depth of its head, m, `inclination` its angle under the horizontal, rad, and
/// `friction_angle` that of the soil, rad. For `wedge` give the toe, or the point under the
/// excavation where the pressures cancel if the wall is fixed. The margin behind the plane is for
/// the caller to add. It does not check the ground beyond: use [`slope`](crate::slope) with the
/// anchor for that.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for angles out of `[0, π/2)` or
/// an anchor that is not above the wedge.
pub fn free_length(
    anchor: Real,
    wedge: Real,
    inclination: Real,
    friction_angle: Real,
) -> EResult<Real> {
    not_negative(anchor, "depth of the anchor (m)")?;
    if finite(wedge, "depth of the wedge (m)")? <= anchor {
        return Err(invalid("the anchor must be above the foot of the wedge."));
    }
    let right = std::f64::consts::FRAC_PI_2;
    for angle in [inclination, friction_angle] {
        if not_negative(angle, "angle (rad)")? >= right {
            return Err(invalid("give the angles in radians, under π/2."));
        }
    }
    let slope = math::tan(right / 2.0 - friction_angle / 2.0);
    let (sine, cosine) = math::sin_cos(inclination);
    Ok((wedge - anchor) * slope / (cosine + slope * sine))
}
