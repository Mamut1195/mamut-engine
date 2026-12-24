//! Brinch Hansen (1970), as tabulated in EM 1110-1-1905, Tables 4-4 and 4-5.
use super::{
    area, assemble, check, check_sliding, check_slope, cohesion_from_overburden, depth_ratio,
    horizontal, invalid, not_covered, prandtl, Capacity, Case, Combination, Factors, Method,
    PerTerm,
};
use engine_core::math;
use engine_core::EResult;
use std::f64::consts::PI;

/// Hansen: shape, depth, inclination along `B'`, base tilt and ground slope.
///
/// Prandtl's `N_c`, `N_q` and `N_γ = 1.5(N_q − 1)tanφ`. For `φ > 0`, with
/// `χ = T/(Q + B'L'·c_a·cotφ)` and `k` the depth ratio (`D/B`, or `atan(D/B)` beyond 1):
///
/// | factor | cohesion | weight | overburden |
/// |---|---|---|---|
/// | shape | `1 + N_q·B'/(N_c·L')` | `1 − 0.4B'/L'` | `1 + (B'/L')tanφ` |
/// | depth | `1 + 0.4k` | 1 | `1 + 2tanφ(1 − sinφ)²k` |
/// | inclination | from `ζ_qi` | `[1 − (0.7 − δ°/450°)χ]⁵` | `[1 − 0.5χ]⁵` |
/// | base tilt | from `ζ_qδ` | `e^{−2.7δ·tanφ}` | `e^{−2δ·tanφ}` |
/// | ground slope | from `ζ_qβ` | `(1 − 0.5tanβ)⁵` | `(1 − 0.5tanβ)⁵` |
///
/// "From `ζ_q`" is `ζ_q − (1 − ζ_q)/(N_q − 1)`. For `φ = 0` the cohesion corrections add
/// ([`Combination::Sum`], Hansen 1970 eq 7): `s'_c = 0.2B'/L'`, `d'_c = 0.4k`,
/// `i'_c = 0.5 − 0.5√(1 − T/(B'L'·c_a))`, `b'_c = 2δ/(π + 2)`, `g'_c = 2β/(π + 2)`,
/// reported as `1 + s'_c`, `1 + d'_c`, `1 − i'_c`, `1 − b'_c` and `1 − g'_c`; the
/// overburden and weight factors take their `φ → 0` values.
///
/// The horizontal load must act along `B'` (failure along the long sides, Hansen 1970 §6);
/// with a tilted base it must point toward `+B`. The base must not slide. For a load along
/// `L'` see [`HansenGeneral`](super::HansenGeneral).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hansen;

impl Method for Hansen {
    fn name(&self) -> &'static str {
        "Hansen"
    }

    fn capacity(&self, case: &Case) -> EResult<Capacity> {
        check(case)?;
        let (f, s, l) = (&case.footing, &case.soil, &case.load);
        if l.along_length != 0.0 {
            return Err(not_covered(
                "Hansen",
                "a horizontal load along the length L'",
                "Meyerhof or Vesic",
            ));
        }
        if f.base_tilt > 0.0 && l.along_width < 0.0 {
            return Err(not_covered(
                "Hansen",
                "a tilted base with the horizontal load toward −B (mirror the axes)",
                "Vesic",
            ));
        }
        if math::tan(f.ground_slope) > 2.0 {
            return Err(invalid(
                "Hansen does not cover a ground slope with tanβ > 2, where (1 − 0.5tanβ)⁵ \
                 turns negative; no other method here does",
            ));
        }
        check_slope(case)?;
        check_sliding(case, "Hansen")?;
        let (phi, delta, beta) = (s.friction_angle, f.base_tilt, f.ground_slope);
        let (nc, nq) = prandtl(phi);
        let tan_phi = math::tan(phi);
        let bearing = PerTerm {
            cohesion: nc,
            overburden: nq,
            weight: 1.5 * (nq - 1.0) * tan_phi,
        };
        let ratio = f.width / f.length;
        let k = depth_ratio(case);
        let t = horizontal(case);
        let g = math::powi(1.0 - 0.5 * math::tan(beta), 5);
        if phi == 0.0 {
            let i_c = if t == 0.0 {
                0.0
            } else {
                0.5 - 0.5 * math::sqrt(1.0 - t / (area(case) * s.base_adhesion))
            };
            let factors = Factors {
                shape: PerTerm {
                    cohesion: 1.0 + 0.2 * ratio,
                    ..PerTerm::ONE
                },
                depth: PerTerm {
                    cohesion: 1.0 + 0.4 * k,
                    ..PerTerm::ONE
                },
                inclination: PerTerm {
                    cohesion: 1.0 - i_c,
                    ..PerTerm::ONE
                },
                base: PerTerm {
                    cohesion: 1.0 - 2.0 * delta / (PI + 2.0),
                    ..PerTerm::ONE
                },
                ground: PerTerm {
                    cohesion: 1.0 - 2.0 * beta / (PI + 2.0),
                    overburden: g,
                    weight: g,
                },
                bearing,
            };
            return assemble(case, factors, Combination::Sum);
        }
        let (sin_phi, _) = math::sin_cos(phi);
        let chi = t / (l.vertical + area(case) * s.base_adhesion / tan_phi);
        let i_q = math::powi(1.0 - 0.5 * chi, 5);
        let i_g = math::powi(1.0 - (0.7 - delta * 180.0 / PI / 450.0) * chi, 5);
        let b_q = math::exp(-2.0 * delta * tan_phi);
        let s_q = 1.0 + ratio * tan_phi;
        let d_q = 1.0 + 2.0 * tan_phi * (1.0 - sin_phi) * (1.0 - sin_phi) * k;
        let factors = Factors {
            bearing,
            shape: PerTerm {
                cohesion: 1.0 + nq * ratio / nc,
                overburden: s_q,
                weight: 1.0 - 0.4 * ratio,
            },
            depth: PerTerm {
                cohesion: 1.0 + 0.4 * k,
                overburden: d_q,
                weight: 1.0,
            },
            inclination: PerTerm {
                cohesion: cohesion_from_overburden(i_q, nq),
                overburden: i_q,
                weight: i_g,
            },
            base: PerTerm {
                cohesion: cohesion_from_overburden(b_q, nq),
                overburden: b_q,
                weight: math::exp(-2.7 * delta * tan_phi),
            },
            ground: PerTerm {
                cohesion: cohesion_from_overburden(g, nq),
                overburden: g,
                weight: g,
            },
        };
        assemble(case, factors, Combination::Product)
    }
}
