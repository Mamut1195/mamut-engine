//! Corrections and soil behaviour of the cone penetration test.
use super::spt::{self_consistent, LARGEST_CORRECTION};
use super::{finite, fraction, invalid, positive, REFERENCE};
use engine_core::math;
use engine_core::{EResult, Real};

/// Soil behaviour index that parts sands from clays.
pub const CLAY_INDEX: Real = 2.6;

/// `qt = qc + (1 − a)·u2`, Pa: the tip with the pressure that the water puts behind the cone, of
/// net area ratio `a`.
pub fn total_tip(cone: Real, pore: Real, area_ratio: Real) -> Real {
    cone + (1.0 - area_ratio) * pore
}

/// `qE = qt − u2 = qc − a·u2`, Pa.
pub fn effective_tip(cone: Real, pore: Real, area_ratio: Real) -> Real {
    cone - area_ratio * pore
}

/// Soil behaviour index, `√[(3.47 − log Q)² + (1.22 + log F)²]`, with the normalized tip `Q` and
/// the friction ratio `F` in percent, both positive.
pub fn behaviour_index(tip: Real, friction: Real) -> Real {
    let q = 3.47 - math::log10(tip);
    let f = 1.22 + math::log10(friction);
    math::sqrt(q * q + f * f)
}

/// Exponent of the stress and index by the steps of Robertson and Wride (1998), as Youd et al.
/// (2001) give them: 1 for clays, or else 0.5, or 0.7 if with 0.5 it looks like a clay.
///
/// `net` is `qt − σv`; all in Pa and positive.
pub(crate) fn robertson_wride(net: Real, sleeve: Real, effective: Real) -> (Real, Real) {
    let stress = REFERENCE / effective;
    let index = |exponent: Real| {
        behaviour_index(
            net / REFERENCE * math::powf(stress, exponent),
            100.0 * sleeve / net,
        )
    };
    let clay = index(1.0);
    if clay > CLAY_INDEX {
        return (1.0, clay);
    }
    let exponent = if index(0.5) > CLAY_INDEX { 0.7 } else { 0.5 };
    (exponent, index(exponent))
}

/// Correction with that exponent, `(100 kPa/σ'v)^n` up to 1.7.
pub(crate) fn overburden(effective: Real, exponent: Real) -> Real {
    math::powf(REFERENCE / effective, exponent).min(LARGEST_CORRECTION)
}

/// Tip over 100 kPa of Boulanger and Idriss (2014) at 100 kPa, and the same for the clean sand.
/// `tip` is over 100 kPa and `fines` a percentage.
pub(crate) fn boulanger_idriss(effective: Real, tip: Real, fines: Real) -> [Real; 2] {
    let t = 1.0 / (fines + 2.0);
    let shape = math::exp(1.63 - 9.7 * t - 15.7 * 15.7 * t * t);
    let clean = |q: Real| q + (11.9 + q / 14.6) * shape;
    let normalized = tip
        * self_consistent(effective, |c| {
            1.338 - 0.249 * math::powf(clean(c * tip).clamp(21.0, 254.0), 0.264)
        });
    [normalized, clean(normalized)]
}

/// One reading of the cone and the ground at its depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    /// Tip resistance measured, Pa.
    pub tip: Real,
    /// Friction of the sleeve, Pa.
    pub sleeve: Real,
    /// Pore pressure behind the cone, Pa. Without it `qt` is `qc`, close in sands and low in soft
    /// clays, which is the safe side.
    pub pore: Option<Real>,
    /// Net area ratio of the cone, from 0 to 1.
    pub area_ratio: Real,
    /// Total vertical stress, Pa.
    pub total_stress: Real,
    /// Effective vertical stress, Pa.
    pub effective_stress: Real,
}

/// Kind of soil by its behaviour, from the index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behaviour {
    /// Gravelly sand to dense sand, under 1.31.
    GravellySand,
    /// Clean to silty sand, to 2.05.
    Sand,
    /// Silty sand to sandy silt, to 2.60.
    SandMixture,
    /// Clayey silt to silty clay, to 2.95.
    SiltMixture,
    /// Silty clay to clay, to 3.60.
    Clay,
    /// Organic soil, over 3.60.
    Organic,
}

/// Reading of the cone without the effect of the depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Normalized {
    /// `qt`, Pa.
    pub total_tip: Real,
    /// `qt − σv`, Pa.
    pub net_tip: Real,
    /// `Qtn = (qt − σv)/pa·(pa/σ'v)^n`.
    pub tip: Real,
    /// `Fr`, fraction of the net tip.
    pub friction: Real,
    /// `Bq = (u2 − u0)/(qt − σv)`, with the pore pressure measured; `u0` is `σv − σ'v`.
    pub pore_ratio: Option<Real>,
    /// Exponent `n` of the stress, up to 1.
    pub exponent: Real,
    /// Soil behaviour index.
    pub index: Real,
}

impl Cone {
    /// Robertson (2009): `n = 0.381·Ic + 0.05·σ'v/pa − 0.15`, up to 1, together with its index.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for stresses or a friction that
    /// are not positive, an effective stress above the total one, an area ratio out of 0 to 1, or
    /// a tip not above the total stress.
    pub fn normalized(&self) -> EResult<Normalized> {
        positive(self.sleeve, "sleeve friction (Pa)")?;
        positive(self.total_stress, "total stress (Pa)")?;
        positive(self.effective_stress, "effective stress (Pa)")?;
        fraction(self.area_ratio, "area ratio of the cone")?;
        finite(self.tip, "tip resistance (Pa)")?;
        if let Some(pore) = self.pore {
            finite(pore, "pore pressure (Pa)")?;
        }
        let water = self.total_stress - self.effective_stress;
        if water < 0.0 {
            return Err(invalid(
                "the effective stress is above the total one; give the total stress with the water in the soil.",
            ));
        }
        let total_tip = self
            .pore
            .map_or(self.tip, |u| total_tip(self.tip, u, self.area_ratio));
        let net = total_tip - self.total_stress;
        if net <= 0.0 {
            return Err(invalid(
                "the tip resistance must be above the total stress; give it in Pa.",
            ));
        }
        let friction = 100.0 * self.sleeve / net;
        let stress = self.effective_stress / REFERENCE;
        let tip = |n: Real| net / REFERENCE * math::powf(1.0 / stress, n);
        let next = |n: Real| {
            (0.381 * behaviour_index(tip(n), friction) + 0.05 * stress - 0.15).clamp(0.0, 1.0)
        };
        // `next` is steepest where the index has no friction in it, 0.381·|log σ'v|, so it closes
        // in on one value for any stress of the ground.
        let mut exponent = 1.0;
        for _ in 0..200 {
            let found = next(exponent);
            let change = (found - exponent).abs();
            exponent = found;
            if change <= 1e-14 {
                break;
            }
        }
        Ok(Normalized {
            total_tip,
            net_tip: net,
            tip: finite(tip(exponent), "normalized tip")?,
            friction: friction / 100.0,
            pore_ratio: self.pore.map(|u| (u - water) / net),
            exponent,
            index: behaviour_index(tip(exponent), friction),
        })
    }
}

impl Normalized {
    /// Kind of soil by its behaviour: it guides, but it does not replace a sample.
    pub fn behaviour(&self) -> Behaviour {
        match self.index {
            i if i < 1.31 => Behaviour::GravellySand,
            i if i <= 2.05 => Behaviour::Sand,
            i if i <= CLAY_INDEX => Behaviour::SandMixture,
            i if i <= 2.95 => Behaviour::SiltMixture,
            i if i <= 3.60 => Behaviour::Clay,
            _ => Behaviour::Organic,
        }
    }
}

/// Factor that brings the normalized tip of a sand with fines to that of a clean one, by the
/// index: Robertson and Wride (1998), as Youd et al. (2001) give it. For an index up to 2.6.
pub(crate) fn clean_sand_factor(index: Real) -> Real {
    if index <= 1.64 {
        1.0
    } else {
        (((-0.403 * index + 5.581) * index - 21.63) * index + 33.75) * index - 17.88
    }
}
