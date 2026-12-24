//! Seismic reduction factors: Paolucci and Pecker (1997), and Richards, Elms and Budhu (1993).
use super::{check_friction, finite, invalid, PerTerm, Reduction, Soil};
use engine_core::math;
use engine_core::{EResult, Real};

/// Seismic coefficients of the ground and the footing: inertia forces over weights.
///
/// An earthquake lowers the capacity twice: the structure pushes the footing sideways (load
/// inertia), and the ground below pushes itself (soil inertia). There are two ways to count
/// both, and they must not be mixed:
///
/// 1. [`soil_inertia`](Self::soil_inertia) has the second effect only. Compute the capacity
///    with the seismic horizontal load in [`Load`](super::Load): the inclination factors of
///    the method count the first effect.
/// 2. [`soil_and_load_inertia`](Self::soil_and_load_inertia) has both, for a footing load
///    with the same coefficients as the ground. Compute the capacity with no horizontal
///    load. [`Capacity::reduced`](super::Capacity::reduced) rejects one that has it.
///
/// Both compare with the vertical load during the earthquake: a structure that weighs `W`
/// loads the footing with `(1 − k_v)·W` if it shares the vertical coefficient.
///
/// ```
/// use engine_geo::bearing::*;
/// let sand = Soil {
///     cohesion: 0.0, friction_angle: 0.6, unit_weight: 18e3,
///     overburden: 18e3, base_adhesion: 0.0,
/// };
/// let quake = SeismicCoefficients { horizontal: 0.2, vertical: 0.0 };
/// let ground = quake.soil_inertia(&sand)?.terms.weight;
/// let both = quake.soil_and_load_inertia(&sand)?.terms.weight;
/// assert!(both < ground && ground < 1.0);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeismicCoefficients {
    /// Horizontal coefficient `k_h`, nonnegative; its direction does not matter.
    pub horizontal: Real,
    /// Vertical coefficient `k_v`, below 1: positive when the inertia force points up and
    /// lightens the ground. Check both signs.
    pub vertical: Real,
}

impl SeismicCoefficients {
    /// Soil inertia alone, for a soil without cohesion (Paolucci and Pecker 1997, eq 10):
    /// `ζ_q = ζ_γ = (1 − k_v)·(1 − k_h/((1 − k_v)·tanφ))^0.35`.
    ///
    /// The source has no vertical coefficient: with `k_v` the weight and the overburden
    /// scale by `1 − k_v` and the ratio of horizontal to vertical force is
    /// `k_h/(1 − k_v)`. The source gives the effect on cohesion only as a chart, so soils with
    /// cohesion are rejected.
    ///
    /// Errors: `ENG-E-0008` for non-finite data; `ENG-E-0010` for `k_h < 0`, `k_v ≥ 1`,
    /// `φ` outside `(0, MAX_FRICTION_ANGLE]`, `k_h/(1 − k_v) ≥ tanφ`, or cohesion.
    pub fn soil_inertia(&self, soil: &Soil) -> EResult<Reduction> {
        let (ratio, vertical) = self.check(soil)?;
        if soil.cohesion > 0.0 {
            return Err(invalid(
                "soil_inertia has no factor for the cohesion term; use soil_and_load_inertia",
            ));
        }
        let factor = math::powf(1.0 - ratio / math::tan(soil.friction_angle), 0.35);
        Ok(Reduction {
            terms: PerTerm {
                cohesion: 1.0,
                overburden: vertical * factor,
                weight: vertical * factor,
            },
            includes_load_inclination: false,
        })
    }

    /// Soil and load inertia together, by the two Coulomb wedges of Richards, Elms and
    /// Budhu (1993), with a wall friction `δ = φ/2` between them.
    ///
    /// With `tanθ = k_h/(1 − k_v)`, `N_qE = K_PE/K_AE` from the active and passive
    /// coefficients of Mononobe and Okabe, and `N_γE = tanα·(K_PE/K_AE − 1)` with `α` the
    /// slope of the active wedge. The factors are the ratios of these to their static
    /// values: `(1 − k_v)·N_qE/N_q`, `(1 − k_v)·N_γE/N_γ`, and `(N_qE − 1)/(N_q − 1)` for
    /// the cohesion, which the authors propose as an approximation. The ratios multiply a
    /// method with its own static factors. They are for a strip footing.
    ///
    /// Errors: as [`soil_inertia`](Self::soil_inertia), but cohesion is accepted.
    pub fn soil_and_load_inertia(&self, soil: &Soil) -> EResult<Reduction> {
        let (ratio, vertical) = self.check(soil)?;
        let phi = soil.friction_angle;
        let still = wedges(phi, 0.0);
        let shaken = wedges(phi, math::atan(ratio));
        let strength = shaken.nq_minus_one / still.nq_minus_one;
        Ok(Reduction {
            terms: PerTerm {
                cohesion: strength,
                overburden: vertical * (shaken.nq_minus_one + 1.0) / (still.nq_minus_one + 1.0),
                weight: vertical * strength * shaken.tan_slope / still.tan_slope,
            },
            includes_load_inclination: true,
        })
    }

    /// `(k_h/(1 − k_v), 1 − k_v)` after checking the data.
    fn check(&self, soil: &Soil) -> EResult<(Real, Real)> {
        for v in [
            self.horizontal,
            self.vertical,
            soil.friction_angle,
            soil.cohesion,
        ] {
            finite(v)?;
        }
        if self.horizontal < 0.0 {
            return Err(invalid(
                "the horizontal seismic coefficient must be nonnegative",
            ));
        }
        if self.vertical >= 1.0 {
            return Err(invalid(
                "the vertical seismic coefficient must be below 1, or the ground has no weight",
            ));
        }
        if soil.cohesion < 0.0 {
            return Err(invalid("the cohesion must be nonnegative (Pa)"));
        }
        check_friction(soil.friction_angle)?;
        if soil.friction_angle == 0.0 {
            return Err(invalid(
                "the seismic factors need a friction angle above zero",
            ));
        }
        let vertical = 1.0 - self.vertical;
        let ratio = self.horizontal / vertical;
        if ratio >= math::tan(soil.friction_angle) {
            return Err(invalid(
                "k_h/(1 − k_v) must be below tanφ, or the ground flows under its own inertia",
            ));
        }
        Ok((ratio, vertical))
    }
}

/// Wedge factors of Richards, Elms and Budhu.
struct Wedges {
    /// `K_PE/K_AE − 1`.
    nq_minus_one: Real,
    /// `tanα` of the active slip plane, from the horizontal.
    tan_slope: Real,
}

/// Wedges with every weight and load tilted by `theta` from the vertical, `theta < phi`.
fn wedges(phi: Real, theta: Real) -> Wedges {
    let delta = phi / 2.0;
    let r = math::sqrt(math::sin(phi + delta) * math::sin(phi - theta) / math::cos(delta + theta));
    // K_AE and K_PE differ only in (1 + r)² against (1 − r)².
    let nq_minus_one = 4.0 * r / ((1.0 - r) * (1.0 - r));
    let tan_a = math::tan(phi - theta);
    let tan_w = math::tan(delta + theta);
    let root = math::sqrt((1.0 + tan_a * tan_a) * (1.0 + tan_w / tan_a));
    let turn = math::atan((root - tan_a) / (1.0 + tan_w * (tan_a + 1.0 / tan_a)));
    Wedges {
        nq_minus_one,
        tan_slope: math::tan(phi - theta + turn),
    }
}
