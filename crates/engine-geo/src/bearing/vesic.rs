//! Vesic (1973, 1975), as tabulated in EM 1110-1-1905, Tables 4-4 and 4-6.
use super::{
    area, assemble, check, check_sliding, check_slope, cohesion_from_overburden, depth_ratio,
    horizontal, invalid, not_covered, prandtl, Capacity, Case, Combination, Factors, Method,
    PerTerm,
};
use engine_core::math;
use engine_core::EResult;
use std::f64::consts::PI;

/// Vesic: shape, depth, inclination in any horizontal direction, base tilt and ground slope.
///
/// Prandtl's `N_c`, `N_q` and `N_γ = 2(N_q + 1)tanφ`; at `φ = 0`, `N_γ = −2sinβ`.
/// Shape and depth factors are Hansen's. For `φ > 0`, with `χ = T/(Q + B'L'·c_a·cotφ)`:
/// `ζ_qi = (1 − χ)^m`, `ζ_γi = (1 − χ)^{m+1}`; base tilt `ζ_qδ = ζ_γδ = (1 − δ·tanφ)²`;
/// ground slope `ζ_qβ = ζ_γβ = (1 − tanβ)²`. Each cohesion factor is
/// `ζ_q − (1 − ζ_q)/(N_q − 1)`, except shape and depth.
///
/// `m = m_B·cos²θ + m_L·sin²θ`, with `θ` the direction of the horizontal load from the
/// `B'` axis, `m_B = (2 + B'/L')/(1 + B'/L')` and `m_L = (2 + L'/B')/(1 + L'/B')`.
///
/// For `φ = 0` the cohesion corrections add ([`Combination::Sum`]): `s'_c = 0.2B'/L'`,
/// `d'_c = 0.4k`, `i'_c = m·T/(B'L'·c_a·N_c)`, `b'_c = 2δ/(π + 2)`, `g'_c = 2β/(π + 2)`,
/// reported as `1 + s'_c`, `1 + d'_c`, `1 − i'_c`, `1 − b'_c` and `1 − g'_c`. The base
/// must not slide; `tanβ ≤ 1`, `δ·tanφ ≤ 1` and `χ ≤ 1` keep the squared and powered
/// brackets nonnegative.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vesic;

impl Method for Vesic {
    fn name(&self) -> &'static str {
        "Vesic"
    }

    fn capacity(&self, case: &Case) -> EResult<Capacity> {
        check(case)?;
        let (f, s, l) = (&case.footing, &case.soil, &case.load);
        let (phi, delta, beta) = (s.friction_angle, f.base_tilt, f.ground_slope);
        let tan_phi = math::tan(phi);
        let tan_beta = math::tan(beta);
        if tan_beta > 1.0 {
            return Err(not_covered(
                "Vesic",
                "a ground slope steeper than 45°, where (1 − tanβ)² grows again",
                "Hansen",
            ));
        }
        if delta * tan_phi > 1.0 {
            return Err(not_covered(
                "Vesic",
                "a base tilt with δ·tanφ > 1, where (1 − δ·tanφ)² grows again",
                "Hansen",
            ));
        }
        check_slope(case)?;
        check_sliding(case, "Vesic")?;
        let (nc, nq) = prandtl(phi);
        let ratio = f.width / f.length;
        let k = depth_ratio(case);
        let t = horizontal(case);
        let m = if t == 0.0 {
            1.0
        } else {
            let m_b = (2.0 + ratio) / (1.0 + ratio);
            let m_l = (2.0 + 1.0 / ratio) / (1.0 + 1.0 / ratio);
            (m_b * l.along_width * l.along_width + m_l * l.along_length * l.along_length) / (t * t)
        };
        let g = (1.0 - tan_beta) * (1.0 - tan_beta);
        if phi == 0.0 {
            let i_c = if t == 0.0 {
                0.0
            } else {
                m * t / (area(case) * s.base_adhesion * nc)
            };
            let (sin_beta, _) = math::sin_cos(beta);
            let factors = Factors {
                bearing: PerTerm {
                    cohesion: nc,
                    overburden: nq,
                    weight: -2.0 * sin_beta,
                },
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
            };
            return assemble(case, factors, Combination::Sum);
        }
        let chi = t / (l.vertical + area(case) * s.base_adhesion / tan_phi);
        if chi > 1.0 {
            return Err(invalid(
                "with Vesic the load is too inclined: T/(Q + B'L'·c_a·cotφ) exceeds 1",
            ));
        }
        let i_q = math::powf(1.0 - chi, m);
        let b = (1.0 - delta * tan_phi) * (1.0 - delta * tan_phi);
        let (sin_phi, _) = math::sin_cos(phi);
        let s_q = 1.0 + ratio * tan_phi;
        let d_q = 1.0 + 2.0 * tan_phi * (1.0 - sin_phi) * (1.0 - sin_phi) * k;
        let factors = Factors {
            bearing: PerTerm {
                cohesion: nc,
                overburden: nq,
                weight: 2.0 * (nq + 1.0) * tan_phi,
            },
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
                weight: math::powf(1.0 - chi, m + 1.0),
            },
            base: PerTerm {
                cohesion: cohesion_from_overburden(b, nq),
                overburden: b,
                weight: b,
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
