//! Published correlations, one function for each, named by its authors.
//!
//! None of them is a substitute for a test: `range` says where the data came from, and
//! `in_range` whether this value is there. A value out of range is still given, for the caller
//! to judge.
use super::cpt::{clean_sand_factor, Normalized, CLAY_INDEX};
use super::{finite, invalid, not_negative, positive, Estimate, Quantity, REFERENCE};
use engine_core::math;
use engine_core::{EResult, Real};

const KILO: Real = 1e3;

fn estimate(
    quantity: Quantity,
    value: Real,
    range: &'static str,
    in_range: Option<bool>,
) -> EResult<Estimate> {
    if finite(value, "the value of the correlation")? <= 0.0 {
        return Err(invalid(format!(
            "the correlation gives a value that is not positive for these data ({range}); use another one."
        )));
    }
    Ok(Estimate {
        quantity,
        value,
        range,
        in_range,
    })
}

// Blows of the standard penetration test.

/// Peak friction angle by Hatanaka and Uchida (1996), `√(15.4·(N1)60) + 20°`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a count that is not positive.
pub fn hatanaka_uchida(n1_60: Real) -> EResult<Estimate> {
    positive(n1_60, "corrected blow count")?;
    let degrees = math::sqrt(15.4 * n1_60) + 20.0;
    estimate(
        Quantity::FrictionAngle,
        degrees.to_radians(),
        "Hatanaka and Uchida (1996): sands, (N1)60 from 4 to 50",
        Some((4.0..=50.0).contains(&n1_60)),
    )
}

/// What the relative density by blows depends on besides them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deposit {
    /// Size that half of the sand is finer than, m.
    pub mean_size: Real,
    /// Age of the deposit, years.
    pub age: Real,
    /// Overconsolidation ratio.
    pub overconsolidation: Real,
}

/// Relative density by Kulhawy and Mayne (1990), `Dr² = (N1)60/(CP·CA·COCR)`, with
/// `CP = 60 + 25·log D50 (mm)`, `CA = 1.2 + 0.05·log(t/100)` and `COCR = OCR^0.18`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data that are not positive, or a sand too fine for `CP`.
pub fn kulhawy_mayne_blows(n1_60: Real, deposit: &Deposit) -> EResult<Estimate> {
    positive(n1_60, "corrected blow count")?;
    positive(deposit.mean_size, "mean size of the sand (m)")?;
    positive(deposit.age, "age of the deposit (years)")?;
    positive(deposit.overconsolidation, "overconsolidation ratio")?;
    let size = 60.0 + 25.0 * math::log10(KILO * deposit.mean_size);
    let age = 1.2 + 0.05 * math::log10(deposit.age / 100.0);
    if size <= 0.0 || age <= 0.0 {
        return Err(invalid(
            "the correlation of Kulhawy and Mayne has no value for a sand so fine or so young.",
        ));
    }
    let divisor = size * age * math::powf(deposit.overconsolidation, 0.18);
    let value = math::sqrt(n1_60 / divisor);
    estimate(
        Quantity::RelativeDensity,
        value,
        "Kulhawy and Mayne (1990): silica sands with few fines, up to a relative density of 1",
        Some(value <= 1.0),
    )
}

/// Soil of [`wair_blows`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    /// Any soil.
    Any,
    /// Clays and silts.
    Clay,
    /// Sands.
    Sand,
}

/// Shear wave velocity by Wair, DeJong and Shantz (2012), `a·N60^b·σ'v^c`, kPa, from the average
/// of many correlations. `n60` is not corrected by overburden.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data that are not positive.
pub fn wair_blows(n60: Real, effective: Real, ground: Ground) -> EResult<Estimate> {
    positive(n60, "blow count")?;
    let stress = positive(effective, "effective stress (Pa)")? / KILO;
    let (a, b, c, range) = match ground {
        Ground::Any => (
            30.0,
            0.215,
            0.275,
            "Wair, DeJong and Shantz (2012): Quaternary soils of any kind, N60 up to 100",
        ),
        Ground::Clay => (
            26.0,
            0.17,
            0.32,
            "Wair, DeJong and Shantz (2012): Quaternary clays and silts, N60 up to 100",
        ),
        Ground::Sand => (
            30.0,
            0.23,
            0.23,
            "Wair, DeJong and Shantz (2012): Quaternary sands, N60 up to 100",
        ),
    };
    estimate(
        Quantity::ShearWaveVelocity,
        a * math::powf(n60, b) * math::powf(stress, c),
        range,
        Some(n60 <= 100.0),
    )
}

// Cone. `effective` is the effective vertical stress, Pa.

/// `Qt = (qt − σv)/σ'v`.
fn stress_ratio(cone: &Normalized, effective: Real) -> EResult<Real> {
    Ok(cone.net_tip / positive(effective, "effective stress (Pa)")?)
}

fn sand(cone: &Normalized) -> Option<bool> {
    Some(cone.index <= CLAY_INDEX)
}

fn clay(cone: &Normalized) -> Option<bool> {
    Some(cone.index > CLAY_INDEX)
}

/// Peak friction angle by Robertson and Campanella (1983),
/// `tan φ = (log(q/σ'v) + 0.29)/2.68`, with the total tip.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of the correlation.
pub fn robertson_campanella(cone: &Normalized, effective: Real) -> EResult<Estimate> {
    let ratio = cone.total_tip / positive(effective, "effective stress (Pa)")?;
    estimate(
        Quantity::FrictionAngle,
        math::atan((math::log10(ratio) + 0.29) / 2.68),
        "Robertson and Campanella (1983): quartz sands, uncemented, young, of middle compressibility",
        sand(cone),
    )
}

/// Peak friction angle by Kulhawy and Mayne (1990), `17.6° + 11°·log Qtn`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of the correlation.
pub fn kulhawy_mayne_friction(cone: &Normalized) -> EResult<Estimate> {
    let degrees = 17.6 + 11.0 * math::log10(cone.tip);
    estimate(
        Quantity::FrictionAngle,
        degrees.to_radians(),
        "Kulhawy and Mayne (1990): clean, rounded, uncemented quartz sands",
        sand(cone),
    )
}

/// Peak friction angle by Robertson (2010), `φcv + 15.84°·log(Kc·Qtn) − 26.88°`, from the
/// friction angle at constant volume, rad: some 33° in quartz sands, and up to 40° in others.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of the correlation.
pub fn robertson_friction(cone: &Normalized, constant_volume: Real) -> EResult<Estimate> {
    positive(constant_volume, "friction angle at constant volume (rad)")?;
    let clean = clean_sand_factor(cone.index) * cone.tip;
    let more = 15.84 * math::log10(clean) - 26.88;
    estimate(
        Quantity::FrictionAngle,
        constant_volume + more.to_radians(),
        "Robertson (2010): uncemented sands, also silty",
        sand(cone),
    )
}

/// Friction angle of clays by Mayne (2006) after the theory of Senneset,
/// `29.5°·Bq^0.121·(0.256 + 0.336·Bq + log Qt)`, without cohesion.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` without a positive `Bq`.
pub fn mayne_friction(cone: &Normalized, effective: Real) -> EResult<Estimate> {
    let bq = positive(
        pore_ratio(cone)?,
        "pore pressure ratio Bq, which this correlation needs over 0.1",
    )?;
    let ratio = stress_ratio(cone, effective)?;
    let degrees = 29.5 * math::powf(bq, 0.121) * (0.256 + 0.336 * bq + math::log10(ratio));
    estimate(
        Quantity::FrictionAngle,
        degrees.to_radians(),
        "Mayne (2006): clays and silts, normally or lightly overconsolidated, Bq from 0.1 to 1 and an angle from 20° to 40°",
        Some((0.1..=1.0).contains(&bq) && (20.0..=40.0).contains(&degrees)),
    )
}

fn pore_ratio(cone: &Normalized) -> EResult<Real> {
    cone.pore_ratio.ok_or_else(|| {
        invalid("this correlation needs the pore pressure measured behind the cone.")
    })
}

/// Undrained strength with a cone factor of the site, `(qt − σv)/Nkt`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a factor that is not positive.
pub fn cone_factor(cone: &Normalized, factor: Real) -> EResult<Estimate> {
    positive(factor, "cone factor Nkt")?;
    estimate(
        Quantity::UndrainedStrength,
        cone.net_tip / factor,
        "Cone factor of the caller: clays, usually from 10 to 18",
        Some(cone.index > CLAY_INDEX && (10.0..=18.0).contains(&factor)),
    )
}

/// Undrained strength by Robertson (2012), with `Nkt = 10.5 + 7·log Fr`, `Fr` in percent.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a friction so low that `Nkt` is not positive.
pub fn robertson_strength(cone: &Normalized) -> EResult<Estimate> {
    let factor = 10.5 + 7.0 * math::log10(100.0 * cone.friction);
    positive(factor, "cone factor Nkt that the friction ratio gives")?;
    estimate(
        Quantity::UndrainedStrength,
        cone.net_tip / factor,
        "Robertson (2012): clays; Nkt from 10 to 18",
        Some(cone.index > CLAY_INDEX && (10.0..=18.0).contains(&factor)),
    )
}

/// Undrained strength by Mayne and Peuchen (2022), with `Nkt = 10.5 − 4.6·ln(Bq + 0.1)`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` without a `Bq` over −0.1, or for one so large that `Nkt` is not
/// positive.
pub fn mayne_peuchen(cone: &Normalized) -> EResult<Estimate> {
    let shifted = positive(
        pore_ratio(cone)? + 0.1,
        "pore pressure ratio Bq plus 0.1, in this correlation,",
    )?;
    let factor = 10.5 - 4.6 * math::ln(shifted);
    positive(factor, "cone factor Nkt that the pore pressure gives")?;
    estimate(
        Quantity::UndrainedStrength,
        cone.net_tip / factor,
        "Mayne and Peuchen (2022): 70 deposits of clay",
        clay(cone),
    )
}

/// Preconsolidation stress by Kulhawy and Mayne (1990), `0.33·(qt − σv)`; the factor of a site
/// goes from 0.2 to 0.5.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of the correlation.
pub fn kulhawy_mayne_preconsolidation(cone: &Normalized, effective: Real) -> EResult<Estimate> {
    let ratio = stress_ratio(cone, effective)?;
    estimate(
        Quantity::Preconsolidation,
        0.33 * cone.net_tip,
        "Kulhawy and Mayne (1990): intact clays, with (qt − σv)/σ'v under 20",
        Some(cone.index > CLAY_INDEX && ratio < 20.0),
    )
}

/// Yield stress by Robertson (2022) after Agaiby and Mayne (2019), `0.33·Qtn^m·σ'v`, with
/// `m = 1 − 0.28/(1 + (Ic/2.6)^15)`, or 1 with an index over 2.8. For clays and sands.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of the correlation.
pub fn robertson_yield(cone: &Normalized, effective: Real) -> EResult<Estimate> {
    positive(effective, "effective stress (Pa)")?;
    let exponent = if cone.index > 2.8 {
        1.0
    } else {
        1.0 - 0.28 / (1.0 + math::powf(cone.index / CLAY_INDEX, 15.0))
    };
    estimate(
        Quantity::Preconsolidation,
        0.33 * math::powf(cone.tip, exponent) * effective,
        "Robertson (2022) after Agaiby and Mayne (2019): any soil without cementation or age",
        None,
    )
}

/// Relative density by Robertson (2022), `√(Kc·Qtn/350)`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of the correlation.
pub fn robertson_density(cone: &Normalized) -> EResult<Estimate> {
    let value = math::sqrt(clean_sand_factor(cone.index) * cone.tip / 350.0);
    estimate(
        Quantity::RelativeDensity,
        value,
        "Robertson (2022): silica sands, also silty, uncemented and some 1000 years old, up to a relative density of 1",
        Some(cone.index <= CLAY_INDEX && value <= 1.0),
    )
}

/// Unit weight by Robertson and Cabal (2010),
/// `γ/γw = (0.27·log Rf + 0.36·log(qt/pa) + 1.236)·Gs/2.65`, `Rf = fs/qt` in percent.
///
/// `sleeve` is the friction of the sleeve and `water` the unit weight of the water.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data that are not positive.
pub fn robertson_cabal(
    cone: &Normalized,
    sleeve: Real,
    specific_gravity: Real,
    water: Real,
) -> EResult<Estimate> {
    positive(sleeve, "sleeve friction (Pa)")?;
    positive(specific_gravity, "specific gravity")?;
    positive(water, "unit weight of the water (N/m³)")?;
    let friction = 100.0 * sleeve / cone.total_tip;
    let ratio =
        0.27 * math::log10(friction) + 0.36 * math::log10(cone.total_tip / REFERENCE) + 1.236;
    estimate(
        Quantity::UnitWeight,
        ratio * specific_gravity / 2.65 * water,
        "Robertson and Cabal (2010): soils of silica, not organic",
        Some(cone.index <= 3.60),
    )
}

/// `10^(0.55·Ic + 1.68)`, of the velocity and the moduli.
fn stiffness_factor(cone: &Normalized) -> Real {
    math::powf(10.0, 0.55 * cone.index + 1.68)
}

/// Constrained modulus by Robertson (2009, 2022): `qt − σv` times the lower of `Qt` and 14, or
/// times `0.0188·10^(0.55·Ic + 1.68)` with an index up to 2.2.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of the correlation.
pub fn robertson_constrained(cone: &Normalized, effective: Real) -> EResult<Estimate> {
    let factor = if cone.index > 2.2 {
        stress_ratio(cone, effective)?.min(14.0)
    } else {
        0.0188 * stiffness_factor(cone)
    };
    estimate(
        Quantity::ConstrainedModulus,
        factor * cone.net_tip,
        "Robertson (2009, 2022): soils that are not organic; the modulus grows with the stress",
        Some(cone.index <= 3.60),
    )
}

/// Drained Young's modulus by Robertson (2009), `0.015·10^(0.55·Ic + 1.68)·(qt − σv)`, at a strain
/// of some 0.1 %.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of the correlation.
pub fn robertson_young(cone: &Normalized) -> EResult<Estimate> {
    estimate(
        Quantity::YoungModulus,
        0.015 * stiffness_factor(cone) * cone.net_tip,
        "Robertson (2009): young, uncemented silica sands, at a strain of some 0.1 %",
        sand(cone),
    )
}

/// Shear wave velocity by Robertson (2009), `√(10^(0.55·Ic + 1.68)·(qt − σv)/pa)`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of the correlation.
pub fn robertson_velocity(cone: &Normalized) -> EResult<Estimate> {
    estimate(
        Quantity::ShearWaveVelocity,
        math::sqrt(stiffness_factor(cone) * cone.net_tip / REFERENCE),
        "Robertson (2009): uncemented Quaternary soils, 1035 pairs of data",
        None,
    )
}

/// Shear wave velocity by Mayne (2006), `118.8·log fs + 18.5`, `fs` in kPa.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a friction that is not positive.
pub fn mayne_velocity(sleeve: Real) -> EResult<Estimate> {
    let friction = positive(sleeve, "sleeve friction (Pa)")? / KILO;
    estimate(
        Quantity::ShearWaveVelocity,
        118.8 * math::log10(friction) + 18.5,
        "Mayne (2006): Quaternary soils, 161 pairs of data",
        None,
    )
}

/// Blows that a standard penetration test would give, by Robertson (2012),
/// `N60 = (qt/pa)/10^(1.1268 − 0.2817·Ic)`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of the correlation.
pub fn robertson_blows(cone: &Normalized) -> EResult<Estimate> {
    let ratio = math::powf(10.0, 1.1268 - 0.2817 * cone.index);
    estimate(
        Quantity::Blows,
        cone.total_tip / REFERENCE / ratio,
        "Robertson (2012): soils that are not sensitive; high in sensitive clays",
        None,
    )
}

// Samples.

/// Compression index by Tiwari and Ajmera (2012), `0.014·PI`, percent.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a plasticity index that is not positive.
pub fn tiwari_ajmera(plasticity: Real) -> EResult<Estimate> {
    positive(plasticity, "plasticity index")?;
    estimate(
        Quantity::CompressionIndex,
        1.4 * plasticity,
        "Tiwari and Ajmera (2012): clays, for a first estimate",
        None,
    )
}

/// Line of [`sorensen_okkels`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    /// `43° − 10°·log PI`.
    Mean,
    /// `39° − 11°·log PI`, with some 5 % of the data below.
    Low,
}

/// Drained friction angle of normally consolidated clays by Sorensen and Okkels (2013), with the
/// plasticity index in percent.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a plasticity index that is not positive.
pub fn sorensen_okkels(plasticity: Real, bound: Bound) -> EResult<Estimate> {
    let logarithm = math::log10(100.0 * positive(plasticity, "plasticity index")?);
    let degrees = match bound {
        Bound::Mean => 43.0 - 10.0 * logarithm,
        Bound::Low => 39.0 - 11.0 * logarithm,
    };
    estimate(
        Quantity::FrictionAngle,
        degrees.to_radians(),
        "Sorensen and Okkels (2013): normally consolidated clays with less than 90 % of clay size",
        None,
    )
}

/// Undrained strength by Jamiolkowski et al. (1985), `0.23·OCR^0.8·σ'v`, an average of the ways
/// of shearing.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a stress that is not positive or a ratio under 1.
pub fn jamiolkowski(effective: Real, overconsolidation: Real) -> EResult<Estimate> {
    positive(effective, "effective stress (Pa)")?;
    let ratio = overconsolidated(overconsolidation)?;
    estimate(
        Quantity::UndrainedStrength,
        0.23 * math::powf(ratio, 0.8) * effective,
        "Jamiolkowski et al. (1985): clays, sheared as under an embankment on average",
        None,
    )
}

fn overconsolidated(ratio: Real) -> EResult<Real> {
    if finite(ratio, "overconsolidation ratio")? >= 1.0 {
        Ok(ratio)
    } else {
        Err(invalid(format!(
            "the overconsolidation ratio must be 1 or more, not {ratio}."
        )))
    }
}

/// Shear modulus at small strain by Hardin (1978),
/// `625/(0.3 + 0.7·e²)·OCR^k·√(pa·σ'm)`, with `k` from 0 to 0.5 by the plasticity index.
///
/// `mean` is the mean effective stress, `(σ'v + 2·σ'h)/3`, Pa.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for data out of range.
pub fn hardin(
    mean: Real,
    void_ratio: Real,
    overconsolidation: Real,
    plasticity: Real,
) -> EResult<Estimate> {
    positive(mean, "mean effective stress (Pa)")?;
    positive(void_ratio, "void ratio")?;
    let ratio = overconsolidated(overconsolidation)?;
    not_negative(plasticity, "plasticity index")?;
    const EXPONENTS: [Real; 6] = [0.0, 0.18, 0.30, 0.41, 0.48, 0.50];
    let place = (plasticity / 0.2).min(5.0);
    let row = (place.floor() as usize).min(4);
    let exponent = EXPONENTS[row] + (place - row as Real) * (EXPONENTS[row + 1] - EXPONENTS[row]);
    let shape = 625.0 / (0.3 + 0.7 * void_ratio * void_ratio);
    estimate(
        Quantity::ShearModulus,
        shape * math::powf(ratio, exponent) * math::sqrt(REFERENCE * mean),
        "Hardin (1978): clays and silts",
        None,
    )
}

// Shear wave.

/// Undrained strength by Dickenson (1994), from `Vs = 23·su^0.475`, m/s and kPa.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a velocity that is not positive.
pub fn dickenson(velocity: Real) -> EResult<Estimate> {
    positive(velocity, "shear wave velocity (m/s)")?;
    estimate(
        Quantity::UndrainedStrength,
        KILO * math::powf(velocity / 23.0, 1.0 / 0.475),
        "Dickenson (1994): four clays of the San Francisco Bay",
        None,
    )
}
