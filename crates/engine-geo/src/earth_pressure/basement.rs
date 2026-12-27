//! What an earthquake adds to the pressure on a wall that its building holds, by the author of each
//! method. They do not agree, and none of them covers every basement: compare several.
//!
//! | Method | What it is | Use it |
//! | --- | --- | --- |
//! | [`wood`] | Elastic soil between rigid walls on a rigid base, slow shaking | as an upper bound, for a stiff wall founded on rock or very firm ground; elsewhere it can give several times what is measured |
//! | [`ostadan`] | Rigid wall on firm ground, fitted to analyses of soil and structure | for a stiff box on firm ground, with the response of the soil column at the depth of the base |
//! | [`seed_whitman`] | Straight line close to Mononobe-Okabe | for a wall that yields; under a stiff wall on firm ground it is **unsafe** |
//! | [`candia_sitar`] | Upper bound of centrifuge tests | for a basement on soil that moves with it, like those tested; **not** on rock |
//!
//! Mononobe-Okabe itself, in [`mononobe_okabe_active`](super::mononobe_okabe_active), also needs a
//! wall that yields. None of them has the push of the building against the ground when the inertia
//! of its floors above moves it, nor liquefaction, nor water.
//!
//! `horizontal` is the coefficient of the acceleration at the surface over that of gravity,
//! `unit_weight` the total one, the mean of the height, N/m³. Every pressure goes from the surface
//! to the foot, `height` below, m.
use super::{invalid, not_negative, positive, Distribution, Segment};
use engine_core::math;
use engine_core::{EResult, Real};

/// Coefficients of the polynomial of Ostadan, from the foot up.
const OSTADAN: [Real; 6] = [-0.0015, 5.05, -15.84, 28.25, -24.59, 8.14];
/// Straight pieces that stand for it.
const PIECES: usize = 40;

/// Checks the common data and gives `k·γ·h²`.
fn whole(height: Real, unit_weight: Real, horizontal: Real) -> EResult<Real> {
    positive(height, "height of the wall (m)")?;
    positive(unit_weight, "unit weight of the soil (N/m³)")?;
    not_negative(horizontal, "seismic coefficient")?;
    Ok(horizontal * unit_weight * height * height)
}

/// Wood (1973), long soil layer and slow shaking: `k·γ·h²` at 0.6 of the height.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a height or a unit weight
/// that is not positive, or a negative coefficient.
pub fn wood(height: Real, unit_weight: Real, horizontal: Real) -> EResult<Distribution> {
    let force = whole(height, unit_weight, horizontal)?;
    Distribution::with_resultant(height, force, 0.6 * height)
}

/// Seed and Whitman (1970): `½·(¾·k)·γ·h²`. They put it between half and two thirds of the
/// height, which the caller chooses as `height_ratio`.
///
/// # Errors
/// Those of [`wood`], and `ENG-E-0010` for a ratio outside from one to two thirds.
pub fn seed_whitman(
    height: Real,
    unit_weight: Real,
    horizontal: Real,
    height_ratio: Real,
) -> EResult<Distribution> {
    let force = 0.375 * whole(height, unit_weight, horizontal)?;
    Distribution::with_resultant(height, force, height_ratio * height)
}

/// Candia and Sitar (2013), upper bound for basements: `½·(0.68·k)·γ·h²` at a third of the height.
///
/// # Errors
/// Those of [`wood`].
pub fn candia_sitar(height: Real, unit_weight: Real, horizontal: Real) -> EResult<Distribution> {
    let force = 0.34 * whole(height, unit_weight, horizontal)?;
    Distribution::with_resultant(height, force, height / 3.0)
}

/// Ostadan (2005): the mass `½·ρ·h²·Ψ` with `Ψ = 2/√((1 − ν)(2 − ν))` takes `spectral`, the
/// spectral acceleration over that of gravity with 30 % of damping, at the frequency of the soil
/// column and at the depth of the foot. Its polynomial gives the pressure, largest at the surface;
/// here it goes in straight pieces with the same force.
///
/// # Errors
/// Those of [`wood`], and `ENG-E-0010` for a Poisson's ratio outside `[0, ½]`.
pub fn ostadan(
    height: Real,
    unit_weight: Real,
    spectral: Real,
    poisson: Real,
) -> EResult<Distribution> {
    if not_negative(poisson, "Poisson's ratio")? > 0.5 {
        return Err(invalid(
            "Earth pressure: Poisson's ratio of the soil must not be over ½.",
        ));
    }
    let shape = 2.0 / math::sqrt((1.0 - poisson) * (2.0 - poisson));
    let force = 0.5 * shape * whole(height, unit_weight, spectral)?;
    let at = |k: usize| {
        let up = 1.0 - k as Real / PIECES as Real;
        OSTADAN.iter().rev().fold(0.0, |sum, c| sum * up + c)
    };
    let step = height / PIECES as Real;
    let area: Real = (0..PIECES).map(|k| (at(k) + at(k + 1)) / 2.0 * step).sum();
    let segment = |k: usize| Segment {
        top: height * (k as Real / PIECES as Real),
        bottom: height * ((k + 1) as Real / PIECES as Real),
        at_top: at(k) * force / area,
        at_bottom: at(k + 1) * force / area,
    };
    Distribution::new((0..PIECES).map(segment).collect())
}
