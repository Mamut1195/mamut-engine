//! Correlations of the 1996 and 1998 NCEER workshops, Youd et al. (2001).
use super::{
    fines_percentage, finite, invalid, not_negative, positive, Assessment, Demand, Normalized,
    Resistance, REFERENCE,
};
use engine_core::math;
use engine_core::{EResult, Real};

/// Largest overburden correction of a test.
const LARGEST_CORRECTION: Real = 1.7;
/// Soil behaviour index that parts sands from clays.
const CLAY_INDEX: Real = 2.6;

/// End, for magnitudes under 7.5, of the range of magnitude factors that the workshops recommend.
/// From 7.5 up both are the one of Idriss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MagnitudeScaling {
    /// `10^2.24/M^2.56`, of Idriss: the lower, safer end.
    Idriss,
    /// `(M/7.5)^−3.3`, of Andrus and Stokoe: the upper end.
    AndrusStokoe,
}

impl MagnitudeScaling {
    pub(super) fn factor(self, magnitude: Real) -> Real {
        match self {
            Self::AndrusStokoe if magnitude < 7.5 => math::powf(magnitude / 7.5, -3.3),
            _ => math::powf(10.0, 2.24) / math::powf(magnitude, 2.56),
        }
    }
}

/// What the workshops leave to the engineer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct YoudFactors {
    /// Magnitude factor.
    pub magnitude: MagnitudeScaling,
    /// Exponent `f` of the overburden factor `(σ'v/100 kPa)^(f−1)`, in (0, 1]: 0.7 to 0.8 for a
    /// relative density of 40 to 60 %, and 0.6 to 0.7 for 60 to 80 %. The factor is never above 1.
    pub overburden_exponent: Real,
}

impl YoudFactors {
    fn check(&self) -> EResult<()> {
        let f = positive(
            self.overburden_exponent,
            "exponent of the overburden factor",
        )?;
        if f > 1.0 {
            return Err(invalid(
                "the exponent of the overburden factor must not be above 1.",
            ));
        }
        Ok(())
    }

    fn normalized(&self, demand: &Demand, normalized: Real, clean_sand: Real) -> Normalized {
        let stress = demand.effective_stress / REFERENCE;
        Normalized {
            normalized,
            clean_sand,
            magnitude_factor: self.magnitude.factor(demand.magnitude),
            overburden_factor: math::powf(stress, self.overburden_exponent - 1.0).min(1.0),
        }
    }
}

/// Stress reduction of Liao and Whitman, down to 23 m.
pub(super) fn reduction(demand: &Demand) -> EResult<Real> {
    demand.reduction(23.0, |z| {
        if z <= 9.15 {
            1.0 - 0.00765 * z
        } else {
            1.174 - 0.0267 * z
        }
    })
}

/// Youd et al. (2001) with the standard penetration test.
///
/// `blows` is `N60`: the count per 0.3 m corrected by energy, borehole, rods and sampler, and
/// not by overburden, which is corrected here. `fines` is a fraction. Clean-sand counts of 30 or
/// more are [`Resistance::Dense`].
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a demand, count, fines or
/// factors out of range, or a depth over 23 m without its own stress reduction.
pub fn youd_spt(
    demand: &Demand,
    blows: Real,
    fines: Real,
    factors: &YoudFactors,
) -> EResult<Assessment> {
    demand.check()?;
    factors.check()?;
    not_negative(blows, "blow count")?;
    let fines = fines_percentage(fines)?;
    let correction = math::sqrt(REFERENCE / demand.effective_stress).min(LARGEST_CORRECTION);
    let normalized = blows * correction;
    let (add, times) = if fines <= 5.0 {
        (0.0, 1.0)
    } else if fines < 35.0 {
        (
            math::exp(1.76 - 190.0 / (fines * fines)),
            0.99 + math::powf(fines, 1.5) / 1000.0,
        )
    } else {
        (5.0, 1.2)
    };
    let n = finite(add + times * normalized, "corrected blow count")?;
    let resistance = if n < 30.0 {
        let term = 10.0 * n + 45.0;
        Resistance::Ratio(1.0 / (34.0 - n) + n / 135.0 + 50.0 / (term * term) - 1.0 / 200.0)
    } else {
        Resistance::Dense
    };
    let test = factors.normalized(demand, normalized, n);
    demand.assess(reduction(demand)?, test, resistance)
}

/// Youd et al. (2001) with the cone, by the procedure of Robertson and Wride.
///
/// `tip` is the resistance of the tip and `sleeve` the friction of the sleeve, both in Pa. The
/// fines are not given: the soil behaviour index stands for them. An index above 2.6 is
/// [`Resistance::Clay`], and clean-sand resistances of 160 or more are [`Resistance::Dense`].
/// Take samples where the index is above 2.4. Thin layers between softer ones need their tip
/// resistance corrected before.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a demand or factors out of
/// range, a tip resistance not above the total stress, a friction that is not positive, or a
/// depth over 23 m without its own stress reduction.
pub fn youd_cpt(
    demand: &Demand,
    tip: Real,
    sleeve: Real,
    factors: &YoudFactors,
) -> EResult<Assessment> {
    demand.check()?;
    factors.check()?;
    positive(sleeve, "sleeve friction (Pa)")?;
    let net = finite(tip, "tip resistance (Pa)")? - demand.total_stress;
    if net <= 0.0 {
        return Err(invalid(
            "the tip resistance must be above the total stress; give it in Pa.",
        ));
    }
    let stress = REFERENCE / demand.effective_stress;
    let index = |exponent: Real| {
        let q = 3.47 - math::log10(net / REFERENCE * math::powf(stress, exponent));
        let f = 1.22 + math::log10(100.0 * sleeve / net);
        math::sqrt(q * q + f * f)
    };
    let clay = index(1.0) > CLAY_INDEX;
    let exponent = if clay {
        1.0
    } else if index(0.5) > CLAY_INDEX {
        0.7
    } else {
        0.5
    };
    let correction = math::powf(stress, exponent).min(LARGEST_CORRECTION);
    let normalized = tip / REFERENCE * correction;
    if clay {
        let test = factors.normalized(demand, normalized, normalized);
        return demand.assess(reduction(demand)?, test, Resistance::Clay);
    }
    let i = index(exponent);
    let grains = if i <= 1.64 {
        1.0
    } else {
        (((-0.403 * i + 5.581) * i - 21.63) * i + 33.75) * i - 17.88
    };
    let q = finite(grains * normalized, "corrected tip resistance")?;
    let t = q / 1000.0;
    let resistance = if q < 50.0 {
        Resistance::Ratio(0.833 * t + 0.05)
    } else if q < 160.0 {
        Resistance::Ratio(93.0 * t * t * t + 0.08)
    } else {
        Resistance::Dense
    };
    let test = factors.normalized(demand, normalized, q);
    demand.assess(reduction(demand)?, test, resistance)
}
