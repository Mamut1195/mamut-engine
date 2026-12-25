//! Correlations of Boulanger and Idriss (2014).
use super::{
    fines_percentage, not_negative, positive, Assessment, Demand, Normalized, Resistance, REFERENCE,
};
use engine_core::math;
use engine_core::{EResult, Real};

/// Largest overburden correction of a test.
const LARGEST_CORRECTION: Real = 1.7;

/// Boulanger and Idriss (2014) with the standard penetration test, deterministic curve.
///
/// `blows` is `N60`: the count per 0.3 m corrected by energy, borehole, rods and sampler, and
/// not by overburden. `fines` is a fraction. The curve has no end, so the resistance of a dense
/// sand is a large number; the count enters it up to 46, a relative density of 100 %.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a demand, count or fines out
/// of range, or a depth over 20 m without its own stress reduction.
pub fn boulanger_idriss_spt(demand: &Demand, blows: Real, fines: Real) -> EResult<Assessment> {
    demand.check()?;
    not_negative(blows, "blow count")?;
    let t = 1.0 / (fines_percentage(fines)? + 0.01);
    let added = math::exp(1.63 + 9.7 * t - 15.7 * 15.7 * t * t);
    let clean = |n: Real| n + added;
    let normalized = blows
        * correction(demand, |c| {
            0.784 - 0.0768 * math::sqrt(clean(c * blows).min(46.0))
        });
    let n = clean(normalized);
    let r = math::sqrt(n.min(37.0));
    let m = n / 31.5;
    let test = Normalized {
        normalized,
        clean_sand: n,
        magnitude_factor: magnitude_factor(demand.magnitude, 1.09 + m * m),
        overburden_factor: overburden_factor(demand, 1.0 / (18.9 - 2.55 * r)),
    };
    let n = n.min(46.0);
    let curve = polynomial([n / 14.1, n / 126.0, n / 23.6, n / 25.4]);
    demand.assess(reduction(demand)?, test, Resistance::Ratio(curve))
}

/// Boulanger and Idriss (2014) with the cone, deterministic curve.
///
/// `tip` is the resistance of the tip in Pa, corrected by the pore pressure behind it and by thin
/// layers. `fines` is a fraction, measured or estimated apart. Clays are for the caller to
/// discard. The curve has no end, so the resistance of a dense sand is a large number; the
/// resistance over 100 kPa enters it up to 254.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a demand, tip or fines out
/// of range, or a depth over 20 m without its own stress reduction.
pub fn boulanger_idriss_cpt(demand: &Demand, tip: Real, fines: Real) -> EResult<Assessment> {
    demand.check()?;
    let tip = positive(tip, "tip resistance (Pa)")? / REFERENCE;
    let t = 1.0 / (fines_percentage(fines)? + 2.0);
    let shape = math::exp(1.63 - 9.7 * t - 15.7 * 15.7 * t * t);
    let clean = |q: Real| q + (11.9 + q / 14.6) * shape;
    let normalized = tip
        * correction(demand, |c| {
            1.338 - 0.249 * math::powf(clean(c * tip).clamp(21.0, 254.0), 0.264)
        });
    let q = clean(normalized);
    let m = q / 180.0;
    let r = math::powf(q.min(211.0), 0.264);
    let test = Normalized {
        normalized,
        clean_sand: q,
        magnitude_factor: magnitude_factor(demand.magnitude, 1.09 + m * m * m),
        overburden_factor: overburden_factor(demand, 1.0 / (37.3 - 8.27 * r)),
    };
    let q = q.min(254.0);
    let curve = polynomial([q / 113.0, q / 1000.0, q / 140.0, q / 137.0]);
    demand.assess(reduction(demand)?, test, Resistance::Ratio(curve))
}

/// `exp(a + b² − c³ + d⁴ − 2.8)`, the shape of both curves.
fn polynomial([a, b, c, d]: [Real; 4]) -> Real {
    math::exp(a + b * b - c * c * c + d * d * d * d - 2.8)
}

fn reduction(demand: &Demand) -> EResult<Real> {
    demand.reduction(20.0, |z| {
        let alpha = -1.012 - 1.126 * math::sin(z / 11.73 + 5.133);
        let beta = 0.106 + 0.118 * math::sin(z / 11.28 + 5.142);
        math::exp(alpha + beta * demand.magnitude).min(1.0)
    })
}

/// Overburden correction `C = (100 kPa/σ'v)^m(C)`, up to 1.7. `m` falls with `C`, so the
/// difference between both sides changes sign once, and it is halved to rounding.
fn correction(demand: &Demand, exponent: impl Fn(Real) -> Real) -> Real {
    let stress = REFERENCE / demand.effective_stress;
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

fn overburden_factor(demand: &Demand, coefficient: Real) -> Real {
    let logarithm = math::ln(demand.effective_stress / REFERENCE);
    (1.0 - coefficient.min(0.3) * logarithm).min(1.1)
}

/// `largest` is the factor for a single strong cycle, up to 2.2.
fn magnitude_factor(magnitude: Real, largest: Real) -> Real {
    let largest = largest.min(2.2);
    let cycles = 8.64 * math::exp(-magnitude / 4.0) - 1.325;
    (1.0 + (largest - 1.0) * cycles).min(largest)
}
