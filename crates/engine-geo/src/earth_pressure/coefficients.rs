//! Coefficients of earth pressure, one function per method.
use super::{finite, invalid, not_negative};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::FRAC_PI_2;

/// Rounding allowed at a limit angle, rad: closer than this counts as being at the limit.
const ANGLE_TOLERANCE: Real = 1e-12;

/// Plane face of a wall and the cohesionless soil behind it, for Coulomb and Mononobe-Okabe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backfill {
    /// Friction angle φ of the soil, rad, in `[0, π/2)`.
    pub friction_angle: Real,
    /// Friction angle δ between soil and wall, rad, in `[0, φ]`.
    pub wall_friction: Real,
    /// Angle ω of the face from the vertical, rad, positive when soil lies above the face, as
    /// in a wall that is wider at its base.
    pub batter: Real,
    /// Slope β of the surface, rad, positive when it rises away from the wall.
    pub slope: Real,
}

/// Seismic coefficients, as fractions of gravity. They act in the worst horizontal direction:
/// toward the wall in the active case and away from it in the passive case.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seismic {
    /// `kh`, not negative.
    pub horizontal: Real,
    /// `kv`, below 1, positive when it makes the soil lighter. Try both signs.
    pub vertical: Real,
}

fn friction(angle: Real) -> EResult<Real> {
    if not_negative(angle, "friction angle (rad)")? >= FRAC_PI_2 {
        return Err(invalid(
            "Earth pressure: the friction angle must be in [0, π/2); give it in radians.",
        ));
    }
    Ok(angle)
}

/// At rest, level ground: `K₀ = (1 − sin φ)·OCR^sin φ`, Jaky with the overconsolidation of Mayne
/// and Kulhawy. The ratio is 1 for normally consolidated soil. It does not cover compaction
/// pressures or swelling clays.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for an angle outside
/// `[0, π/2)`, a ratio below 1, or a result above the passive coefficient, which soil without
/// cohesion cannot reach.
pub fn at_rest(friction_angle: Real, overconsolidation_ratio: Real) -> EResult<Real> {
    let sin = math::sin(friction(friction_angle)?);
    if finite(overconsolidation_ratio, "overconsolidation ratio")? < 1.0 {
        return Err(invalid(
            "Earth pressure: the overconsolidation ratio must be at least 1.",
        ));
    }
    let k = (1.0 - sin) * math::powf(overconsolidation_ratio, sin);
    let passive = (1.0 + sin) / (1.0 - sin);
    if k > passive {
        return Err(invalid(format!(
            "Earth pressure: K₀ = {k} exceeds the passive coefficient {passive}; lower the \
             overconsolidation ratio."
        )));
    }
    Ok(k)
}

/// Active Rankine coefficient on a vertical plane, cohesionless soil with slope β:
/// `K = cos β·(cos β − √(cos²β − cos²φ))/(cos β + √(cos²β − cos²φ))`.
///
/// The pressure `K·γ·z`, with `z` the vertical depth, is **parallel to the surface**: it is at β
/// from the horizontal.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for φ outside `[0, π/2)` or a
/// slope steeper than φ, which does not stand.
pub fn rankine_active(friction_angle: Real, slope: Real) -> EResult<Real> {
    let (cos, root) = rankine(friction_angle, slope)?;
    Ok(cos * (cos - root) / (cos + root))
}

/// Passive Rankine coefficient on a vertical plane, the inverse fraction of [`rankine_active`],
/// with the same direction and errors.
///
/// # Errors
/// Those of [`rankine_active`].
pub fn rankine_passive(friction_angle: Real, slope: Real) -> EResult<Real> {
    let (cos, root) = rankine(friction_angle, slope)?;
    Ok(cos * (cos + root) / (cos - root))
}

/// `cos β` and `√(cos²β − cos²φ)`, the latter as `√(sin(φ − β)·sin(φ + β))`.
fn rankine(friction_angle: Real, slope: Real) -> EResult<(Real, Real)> {
    let phi = friction(friction_angle)?;
    let slope = finite(slope, "slope (rad)")?;
    let margin = limit(
        phi - slope.abs(),
        "the slope is steeper than the friction angle and does not stand",
    )?;
    let root = math::sqrt(math::sin(margin) * math::sin(phi + slope.abs()));
    Ok((math::cos(slope), root))
}

/// Zero for an angle at its limit, an error beyond it.
fn limit(margin: Real, problem: &str) -> EResult<Real> {
    if margin < -ANGLE_TOLERANCE {
        return Err(invalid(format!("Earth pressure: no solution: {problem}.")));
    }
    Ok(margin.max(0.0))
}

/// Active Coulomb coefficient. The force on a face of vertical height `h` is `½·K·γ·h²`, at
/// `δ + ω` from the horizontal, pushing the wall away and down.
///
/// The slip surface is a plane, which costs little in the active case. With a face so flat that
/// a second slip plane forms in the soil (ω above about `45° − φ/2` with level ground), use a
/// vertical plane through the heel instead.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for angles outside the ranges
/// of [`Backfill`] and without solution: a slope steeper than φ, a face as flat as the slope, a
/// face that leans so far over the soil that nothing pushes (`φ − ω ≥ π/2`), or a force pointing
/// straight down (`δ + ω ≥ π/2`).
pub fn coulomb_active(backfill: &Backfill) -> EResult<Real> {
    active(backfill, 0.0)
}

/// Passive Coulomb coefficient. The force on a face of vertical height `h` is `½·K·γ·h²`; the
/// soil pushes the face back and up, at `δ − ω` from the horizontal.
///
/// # Unsafe with large wall friction
///
/// The real slip surface is curved. The plane one gives too much resistance: the error is small
/// for δ below about φ/3 and grows without limit above it. Use a small δ, or take the
/// coefficient from a curved-surface solution (log spiral), which this crate does not have.
///
/// # Errors
/// As [`coulomb_active`] with the signs of the passive case: `φ + β < 0`, `φ + ω ≥ π/2`,
/// `δ − ω ≥ π/2`, and also `φ + δ + β − ω ≥ π/2`, where no plane slides under any force.
pub fn coulomb_passive(backfill: &Backfill) -> EResult<Real> {
    passive(backfill, 0.0)
}

/// Active Mononobe-Okabe coefficient, soil weight and earthquake together. The force is
/// `½·K·γ·(1 − kv)·h²`, with the direction of [`coulomb_active`]; the coefficient does **not**
/// include `1 − kv`. The increment is that force less the static one. The method does not say
/// where it acts.
///
/// It is for soil without free water. Under water the seismic angle is larger, because the soil
/// weighs less and shakes the same: choose a `kh` that gives the angle you want.
///
/// # Errors
/// Those of [`coulomb_active`] with φ replaced by `φ − ψ`, `ψ = atan(kh/(1 − kv))`: there is no
/// solution when `φ − ψ < β`, as the ground itself slides. Also `ENG-E-0010` for `kh < 0` or
/// `kv ≥ 1`.
pub fn mononobe_okabe_active(backfill: &Backfill, seismic: &Seismic) -> EResult<Real> {
    active(backfill, inertia_angle(seismic)?)
}

/// Passive Mononobe-Okabe coefficient, with the force `½·K·γ·(1 − kv)·h²` and the direction of
/// [`coulomb_passive`]. The earthquake lowers it. The warning of [`coulomb_passive`] about wall
/// friction applies.
///
/// # Errors
/// Those of [`coulomb_passive`] with φ replaced by `φ − ψ`, and those of the coefficients.
pub fn mononobe_okabe_passive(backfill: &Backfill, seismic: &Seismic) -> EResult<Real> {
    passive(backfill, inertia_angle(seismic)?)
}

/// `ψ = atan(kh/(1 − kv))`.
fn inertia_angle(seismic: &Seismic) -> EResult<Real> {
    let kh = not_negative(seismic.horizontal, "horizontal seismic coefficient")?;
    let kv = finite(seismic.vertical, "vertical seismic coefficient")?;
    if kv >= 1.0 {
        return Err(invalid(
            "Earth pressure: the vertical seismic coefficient must be below 1; at 1 the soil \
             has no weight.",
        ));
    }
    Ok(math::atan2(kh, 1.0 - kv))
}

fn check(b: &Backfill) -> EResult<()> {
    let phi = friction(b.friction_angle)?;
    let delta = not_negative(b.wall_friction, "wall friction angle (rad)")?;
    if delta > phi {
        return Err(invalid(
            "Earth pressure: the wall friction angle must not exceed the friction angle of the \
             soil.",
        ));
    }
    finite(b.batter, "batter (rad)")?;
    finite(b.slope, "slope (rad)")?;
    if b.batter.abs() >= FRAC_PI_2 || b.slope.abs() >= FRAC_PI_2 {
        return Err(invalid(
            "Earth pressure: the batter and the slope must be in (−π/2, π/2); give them in \
             radians.",
        ));
    }
    if b.slope - b.batter >= FRAC_PI_2 || b.batter - b.slope >= FRAC_PI_2 {
        return Err(invalid(
            "Earth pressure: no solution: the face of the wall is as flat as the ground surface.",
        ));
    }
    Ok(())
}

fn active(b: &Backfill, psi: Real) -> EResult<Real> {
    check(b)?;
    let (phi, delta, batter, slope) = (b.friction_angle, b.wall_friction, b.batter, b.slope);
    let margin = limit(
        phi - psi - slope,
        "the slope, with the seismic angle, is steeper than the friction angle and slides",
    )?;
    if phi - psi - batter >= FRAC_PI_2 {
        return Err(invalid(
            "Earth pressure: no solution: the wall leans over soil that stands without it.",
        ));
    }
    let direction = psi + batter + delta;
    if direction >= FRAC_PI_2 {
        return Err(invalid(
            "Earth pressure: no solution: batter, wall friction and seismic angle add up to π/2 \
             or more; use a vertical plane through the heel.",
        ));
    }
    let across = math::cos(direction);
    let ratio = math::sin(phi + delta) * math::sin(margin) / (across * math::cos(slope - batter));
    let top = math::cos(phi - psi - batter);
    let cos_batter = math::cos(batter);
    let root = 1.0 + math::sqrt(ratio);
    let k = top * top / (math::cos(psi) * cos_batter * cos_batter * across * root * root);
    finite(k, "active coefficient")
}

fn passive(b: &Backfill, psi: Real) -> EResult<Real> {
    check(b)?;
    let (phi, delta, batter, slope) = (b.friction_angle, b.wall_friction, b.batter, b.slope);
    let margin = limit(
        phi - psi + slope,
        "the ground in front, with the seismic angle, falls more steeply than the friction \
         angle and slides",
    )?;
    if phi - psi + batter >= FRAC_PI_2 || (psi - batter + delta).abs() >= FRAC_PI_2 {
        return Err(invalid(
            "Earth pressure: no solution: the batter is too large for the friction angles of a \
             passive wedge.",
        ));
    }
    let across = math::cos(psi - batter + delta);
    let ratio = math::sin(phi + delta) * math::sin(margin) / (across * math::cos(slope - batter));
    if ratio >= 1.0 {
        return Err(invalid(
            "Earth pressure: no solution: with this friction, wall friction and slope a plane \
             wedge resists any force; lower the wall friction.",
        ));
    }
    let top = math::cos(phi - psi + batter);
    let cos_batter = math::cos(batter);
    let root = 1.0 - math::sqrt(ratio);
    let k = top * top / (math::cos(psi) * cos_batter * cos_batter * across * root * root);
    finite(k, "passive coefficient")
}
