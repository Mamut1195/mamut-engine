//! Corrections of the blows of the standard penetration test, per 0.3 m.
//!
//! `N60 = N·(ER/0.60)·CB·CR·CS`, with the energy ratio `ER` that reaches the rods and the factors
//! of the borehole, the rods and the sampler. An overburden correction brings `N60` to an
//! effective stress of 100 kPa.
use super::{invalid, not_negative, positive, REFERENCE};
use engine_core::math;
use engine_core::{EResult, Real};

/// Largest overburden correction of a test, by blows or by cone.
pub(crate) const LARGEST_CORRECTION: Real = 1.7;

/// Factor of the rods by their length, m: Skempton (1986) as Youd et al. (2001) list it, 0.75
/// under 3 m to 1 from 10 m to 30 m.
///
/// # Errors
/// `ENG-E-0010` for a length that is not positive or over 30 m, the end of the table.
pub fn rod_factor(length: Real) -> EResult<Real> {
    positive(length, "length of the rods (m)")?;
    match length {
        l if l < 3.0 => Ok(0.75),
        l if l < 4.0 => Ok(0.8),
        l if l < 6.0 => Ok(0.85),
        l if l < 10.0 => Ok(0.95),
        l if l <= 30.0 => Ok(1.0),
        _ => Err(invalid(
            "the table of Skempton ends at 30 m of rods; give the factor of the rods.",
        )),
    }
}

/// Factor of the borehole by its diameter, m: Skempton (1986) as Youd et al. (2001) list it, 1 up
/// to 0.115 m, 1.05 at 0.15 m and 1.15 at 0.20 m, in straight lines between them.
///
/// # Errors
/// `ENG-E-0010` for a diameter under 0.065 m or over 0.2 m, out of the table.
pub fn borehole_factor(diameter: Real) -> EResult<Real> {
    positive(diameter, "diameter of the borehole (m)")?;
    match diameter {
        d if (0.065..=0.115).contains(&d) => Ok(1.0),
        d if d > 0.115 && d <= 0.15 => Ok(1.0 + 0.05 * (d - 0.115) / 0.035),
        d if d > 0.15 && d <= 0.2 => Ok(1.05 + 0.1 * (d - 0.15) / 0.05),
        _ => Err(invalid(
            "the table of Skempton goes from 0.065 m to 0.2 m of diameter; give the factor of the borehole.",
        )),
    }
}

/// Overburden correction of Liao and Whitman (1986), `√(100 kPa/σ'v)` up to 1.7. `effective` is
/// `σ'v`, Pa, and must be positive.
pub fn liao_whitman(effective: Real) -> Real {
    math::sqrt(REFERENCE / effective).min(LARGEST_CORRECTION)
}

/// `N60` of Boulanger and Idriss (2014) at 100 kPa, and the same for the clean sand.
///
/// The exponent of the correction falls with the density, so both are found together. `fines` is
/// a fraction, and `effective` is `σ'v`, Pa.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of range.
pub fn boulanger_idriss(effective: Real, n60: Real, fines: Real) -> EResult<[Real; 2]> {
    positive(effective, "effective stress (Pa)")?;
    not_negative(n60, "blow count")?;
    let fines = 100.0 * super::fraction(fines, "fines content")?;
    Ok(boulanger_idriss_percent(effective, n60, fines))
}

/// As [`boulanger_idriss`], with checked data and the fines as a percentage.
pub(crate) fn boulanger_idriss_percent(effective: Real, n60: Real, fines: Real) -> [Real; 2] {
    let t = 1.0 / (fines + 0.01);
    let added = math::exp(1.63 + 9.7 * t - 15.7 * 15.7 * t * t);
    let clean = |n: Real| n + added;
    let normalized = n60
        * self_consistent(effective, |c| {
            0.784 - 0.0768 * math::sqrt(clean(c * n60).min(46.0))
        });
    [normalized, clean(normalized)]
}

/// Overburden correction `C = (100 kPa/σ'v)^m(C)`, up to 1.7. `m` falls with `C`, so the
/// difference between both sides changes sign once, and it is halved to rounding.
pub(crate) fn self_consistent(effective: Real, exponent: impl Fn(Real) -> Real) -> Real {
    let stress = REFERENCE / effective;
    let (mut low, mut high) = (0.0, LARGEST_CORRECTION);
    for _ in 0..60 {
        let middle = (low + high) / 2.0;
        if math::powf(stress, exponent(middle)) > middle {
            low = middle;
        } else {
            high = middle;
        }
    }
    high
}
