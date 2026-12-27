//! Water, voids, saturation and weights of a sample: three of them give the others.
//!
//! With `w` the water content, `e` the void ratio, `S` the saturation, `Gs` the specific gravity
//! of the grains and `γw` the weight of the water:
//!
//! ```text
//! S e = w Gs        γd = Gs γw/(1 + e)        γ = γd (1 + w) = γw (Gs + S e)/(1 + e)
//! ```
use super::{finite, invalid, not_negative, positive};
use engine_core::{EResult, Real};

/// What is known of a sample; at most three that do not repeat each other.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Known {
    /// Mass of water over mass of grains.
    pub water_content: Option<Real>,
    /// Weight of the grains over that of the same volume of water.
    pub specific_gravity: Option<Real>,
    /// Volume of voids over volume of grains.
    pub void_ratio: Option<Real>,
    /// Volume of water over volume of voids, fraction.
    pub saturation: Option<Real>,
    /// Total unit weight, N/m³.
    pub unit_weight: Option<Real>,
    /// Dry unit weight, N/m³.
    pub dry_unit_weight: Option<Real>,
}

/// All that follows from [`Known`]; `None` is what the data do not decide.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Phases {
    /// Given and found.
    pub known: Known,
    /// Volume of voids over total volume.
    pub porosity: Option<Real>,
    /// Unit weight with the voids full of water, N/m³.
    pub saturated_unit_weight: Option<Real>,
}

impl Known {
    /// Finds the rest. `water` is the unit weight of the water, N/m³.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for values out of range, data
    /// that repeat each other, or data that need more water than the voids hold.
    pub fn solve(mut self, water: Real) -> EResult<Phases> {
        positive(water, "unit weight of the water (N/m³)")?;
        for (value, name) in [
            (self.specific_gravity, "specific gravity"),
            (self.void_ratio, "void ratio"),
            (self.unit_weight, "unit weight (N/m³)"),
            (self.dry_unit_weight, "dry unit weight (N/m³)"),
        ] {
            value.map(|v| positive(v, name)).transpose()?;
        }
        if let Some(w) = self.water_content {
            not_negative(w, "water content")?;
        }
        if let Some(s) = self.saturation {
            super::fraction(s, "saturation")?;
        }
        self.repeats()?;
        // Each pass finds one datum at least, and there are six.
        for _ in 0..6 {
            self.pass(water)?;
        }
        if let Some(s) = self.saturation {
            if s > 1.0 + 1e-9 {
                return Err(invalid(format!(
                    "the data give a saturation of {s}, above 1: the voids do not hold that water. Check the water content, the specific gravity and the unit weights."
                )));
            }
        }
        for (value, name) in [
            (self.water_content, "water content"),
            (self.void_ratio, "void ratio"),
            (self.specific_gravity, "specific gravity"),
        ] {
            if value.is_some_and(|v| v < -1e-12) {
                return Err(invalid(format!(
                    "the data give a negative {name}; check the unit weights and that of the water."
                )));
            }
        }
        let full = match (self.specific_gravity, self.void_ratio) {
            (Some(g), Some(e)) => Some(finite(
                water * (g + e) / (1.0 + e),
                "saturated unit weight",
            )?),
            _ => None,
        };
        Ok(Phases {
            known: self,
            porosity: self.void_ratio.map(|e| e / (1.0 + e)),
            saturated_unit_weight: full,
        })
    }

    /// Errors when some datum follows from the others.
    fn repeats(&self) -> EResult<()> {
        let weights = [self.water_content, self.unit_weight, self.dry_unit_weight];
        let grains = [self.dry_unit_weight, self.specific_gravity, self.void_ratio];
        let all = [
            self.water_content,
            self.specific_gravity,
            self.void_ratio,
            self.saturation,
            self.unit_weight,
            self.dry_unit_weight,
        ];
        let full = |given: &[Option<Real>]| given.iter().all(Option::is_some);
        if full(&weights) || full(&grains) || all.iter().flatten().count() > 3 {
            return Err(invalid(
                "the data repeat each other. Give at most three of water content, specific gravity, void ratio, saturation, unit weight and dry unit weight, and not the water content with both weights, or the dry weight with the specific gravity and the void ratio.",
            ));
        }
        Ok(())
    }

    fn pass(&mut self, water: Real) -> EResult<()> {
        let Self {
            water_content: w,
            specific_gravity: g,
            void_ratio: e,
            saturation: s,
            unit_weight: total,
            dry_unit_weight: dry,
        } = *self;
        let set = |place: &mut Option<Real>, value: Real, name: &str| {
            if place.is_none() {
                *place = Some(finite(value, name)?);
            }
            Ok::<(), engine_core::EngineError>(())
        };
        match (w, total, dry) {
            (Some(w), Some(t), None) => {
                set(&mut self.dry_unit_weight, t / (1.0 + w), "dry unit weight")?
            }
            (Some(w), None, Some(d)) => set(&mut self.unit_weight, d * (1.0 + w), "unit weight")?,
            (None, Some(t), Some(d)) => set(&mut self.water_content, t / d - 1.0, "water content")?,
            _ => {}
        }
        match (dry, g, e) {
            (Some(d), Some(g), None) => {
                set(&mut self.void_ratio, g * water / d - 1.0, "void ratio")?
            }
            (Some(d), None, Some(e)) => set(
                &mut self.specific_gravity,
                d * (1.0 + e) / water,
                "specific gravity",
            )?,
            (None, Some(g), Some(e)) => set(
                &mut self.dry_unit_weight,
                g * water / (1.0 + e),
                "dry unit weight",
            )?,
            _ => {}
        }
        match (w, g, e, s) {
            (Some(w), Some(g), Some(e), None) => {
                set(&mut self.saturation, w * g / e, "saturation")?
            }
            (None, Some(g), Some(e), Some(s)) => {
                set(&mut self.water_content, s * e / g, "water content")?
            }
            (Some(w), None, Some(e), Some(s)) if w > 0.0 => {
                set(&mut self.specific_gravity, s * e / w, "specific gravity")?
            }
            (Some(w), Some(g), None, Some(s)) if s > 0.0 => {
                set(&mut self.void_ratio, w * g / s, "void ratio")?
            }
            _ => {}
        }
        // Pairs of relations with two unknowns.
        match (total, dry, w, g, e, s) {
            (Some(t), _, _, Some(g), None, Some(s)) if t > s * water => set(
                &mut self.void_ratio,
                (g * water - t) / (t - s * water),
                "void ratio",
            )?,
            (Some(t), _, _, None, Some(e), Some(s)) => set(
                &mut self.specific_gravity,
                t * (1.0 + e) / water - s * e,
                "specific gravity",
            )?,
            (_, Some(d), Some(w), None, None, Some(s)) if s > 0.0 && water > d * w / s => set(
                &mut self.specific_gravity,
                d / (water - d * w / s),
                "specific gravity",
            )?,
            _ => {}
        }
        Ok(())
    }
}

/// Relative density, `(emax − e)/(emax − emin)`; under 0 or over 1 the sample is outside the
/// range of the laboratory.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for void ratios out of order.
pub fn relative_density(void_ratio: Real, [least, greatest]: [Real; 2]) -> EResult<Real> {
    positive(void_ratio, "void ratio")?;
    positive(least, "least void ratio")?;
    if finite(greatest, "greatest void ratio")? <= least {
        return Err(invalid(
            "the greatest void ratio must be above the least one.",
        ));
    }
    Ok((greatest - void_ratio) / (greatest - least))
}
