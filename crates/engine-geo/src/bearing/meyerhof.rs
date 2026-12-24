//! Meyerhof (1953, 1963), as tabulated in EM 1110-1-1905, Tables 4-3 and 4-4.
use super::{
    assemble, check, horizontal, not_covered, prandtl, Capacity, Case, Combination, Factors,
    Method, PerTerm,
};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

/// Meyerhof: shape, depth and load inclination on level ground with a level base.
///
/// Prandtl's `N_c`, `N_q` and `N_γ = (N_q − 1)tan(1.4φ)`. With `N_φ = tan²(45° + φ/2)`:
/// shape `ζ_cs = 1 + 0.2N_φ·B'/L'` and `ζ_qs = ζ_γs = 1 + 0.1N_φ·B'/L'`; depth
/// `ζ_cd = 1 + 0.2√N_φ·D/B` and `ζ_qd = ζ_γd = 1 + 0.1√N_φ·D/B`. For `0 < φ ≤ 10°` the
/// `q` and `γ` factors are interpolated linearly between 1 at `φ = 0` and their value at
/// 10°. The load inclination `θ = atan(T/Q)` uses the resultant horizontal load `T` in any
/// direction: `ζ_ci = ζ_qi = (1 − θ/90°)²` and `ζ_γi = (1 − θ/φ)²`, zero for `θ > φ`
/// and 1 at `φ = 0`. All cohesion factors multiply, also at `φ = 0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Meyerhof;

/// 10° in rad, the end of the interpolation range.
const TEN_DEGREES: Real = PI / 18.0;

impl Method for Meyerhof {
    fn name(&self) -> &'static str {
        "Meyerhof"
    }

    fn capacity(&self, case: &Case) -> EResult<Capacity> {
        check(case)?;
        let f = &case.footing;
        if f.base_tilt != 0.0 || f.ground_slope != 0.0 {
            return Err(not_covered(
                "Meyerhof",
                "a tilted base or sloping ground",
                "Hansen or Vesic",
            ));
        }
        let phi = case.soil.friction_angle;
        let (nc, nq) = prandtl(phi);
        let bearing = PerTerm {
            cohesion: nc,
            overburden: nq,
            weight: (nq - 1.0) * math::tan(1.4 * phi),
        };
        let n_phi = |angle: Real| {
            let t = math::tan(FRAC_PI_4 + angle / 2.0);
            t * t
        };
        let ratio = f.width / f.length;
        let depth = f.depth / f.full_width;
        // ζ_q = ζ_γ: `scale` is N_φ times its share of the 10° value below 10°.
        let (scale, root) = if phi > TEN_DEGREES {
            (n_phi(phi), math::sqrt(n_phi(phi)))
        } else {
            let share = phi / TEN_DEGREES;
            (
                share * n_phi(TEN_DEGREES),
                share * math::sqrt(n_phi(TEN_DEGREES)),
            )
        };
        let shape_qg = 1.0 + 0.1 * scale * ratio;
        let depth_qg = 1.0 + 0.1 * root * depth;
        let theta = math::atan2(horizontal(case), case.load.vertical);
        let i_cq = (1.0 - theta / FRAC_PI_2) * (1.0 - theta / FRAC_PI_2);
        let i_g = if phi == 0.0 {
            1.0
        } else if theta <= phi {
            (1.0 - theta / phi) * (1.0 - theta / phi)
        } else {
            0.0
        };
        let factors = Factors {
            shape: PerTerm {
                cohesion: 1.0 + 0.2 * n_phi(phi) * ratio,
                overburden: shape_qg,
                weight: shape_qg,
            },
            depth: PerTerm {
                cohesion: 1.0 + 0.2 * math::sqrt(n_phi(phi)) * depth,
                overburden: depth_qg,
                weight: depth_qg,
            },
            inclination: PerTerm {
                cohesion: i_cq,
                overburden: i_cq,
                weight: i_g,
            },
            ..Factors::level(bearing)
        };
        assemble(case, factors, Combination::Product)
    }
}
