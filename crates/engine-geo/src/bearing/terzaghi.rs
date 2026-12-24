//! Terzaghi (1943), as tabulated in EM 1110-1-1905, Tables 4-1 and 4-2 and Eq 4-3.
use super::{assemble, check, not_covered, Capacity, Case, Combination, Factors, Method, PerTerm};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Terzaghi: level strip or square footing on level ground, vertical load, `D ≤ B`.
///
/// `N_q = a²/(2cos²(45° + φ/2))` with `a = e^{(3π/4 − φ/2)tanφ}` and
/// `N_c = (N_q − 1)cotφ`, which tends to `1.5π + 1` at `φ = 0`. `N_γ` is interpolated
/// linearly in Table 4-1 (back-figured by Bowles from Terzaghi's values; it has no closed
/// form). Shape factors of Table 4-2: strip `ζ_c = ζ_γ = 1`, square `ζ_c = 1.3`,
/// `ζ_γ = 0.8`; `ζ_q = 1`. A footing is a strip when `L' ≥ 10·B'` (EM 1110-1-1905
/// §1-2c), and a square when `L' = B'` to a relative 1e-9. No depth factor: the ground
/// above the base acts only as the overburden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Terzaghi;

/// Friction angles (degrees) and `N_γ` of EM 1110-1-1905 Table 4-1.
const N_GAMMA: [(Real, Real); 28] = [
    (0.0, 0.0),
    (2.0, 0.2),
    (4.0, 0.4),
    (6.0, 0.6),
    (8.0, 0.9),
    (10.0, 1.2),
    (12.0, 1.7),
    (14.0, 2.3),
    (16.0, 3.0),
    (18.0, 3.9),
    (20.0, 4.9),
    (22.0, 5.8),
    (24.0, 7.8),
    (26.0, 11.7),
    (28.0, 15.7),
    (30.0, 19.7),
    (32.0, 27.9),
    (34.0, 36.0),
    (35.0, 42.4),
    (36.0, 52.0),
    (38.0, 80.0),
    (40.0, 100.4),
    (42.0, 180.0),
    (44.0, 257.0),
    (45.0, 297.5),
    (46.0, 420.0),
    (48.0, 780.1),
    (50.0, 1153.2),
];

fn n_gamma(phi: Real) -> Real {
    let degrees = phi * 180.0 / PI;
    let i = N_GAMMA
        .windows(2)
        .position(|w| degrees <= w[1].0)
        .unwrap_or(26);
    let ((a0, n0), (a1, n1)) = (N_GAMMA[i], N_GAMMA[i + 1]);
    // `.min` only absorbs the rounding of 50° in rad back to degrees.
    let t = ((degrees - a0) / (a1 - a0)).min(1.0);
    n0 + t * (n1 - n0)
}

/// Terzaghi's `(N_c, N_q)`, without cancellation near `φ = 0`.
fn n_c_q(phi: Real) -> (Real, Real) {
    if phi == 0.0 {
        return (1.5 * PI + 1.0, 1.0);
    }
    let (s, _) = math::sin_cos(phi);
    let t = math::tan(phi);
    // 2cos²(45° + φ/2) = 1 − sinφ.
    let nq1 = (math::exp_m1((1.5 * PI - phi) * t) + s) / (1.0 - s);
    (nq1 / t, nq1 + 1.0)
}

impl Method for Terzaghi {
    fn name(&self) -> &'static str {
        "Terzaghi"
    }

    fn capacity(&self, case: &Case) -> EResult<Capacity> {
        check(case)?;
        let (f, l) = (&case.footing, &case.load);
        let all = "Meyerhof, Hansen or Vesic";
        if l.along_width != 0.0 || l.along_length != 0.0 {
            return Err(not_covered("Terzaghi", "an inclined load", all));
        }
        if f.base_tilt != 0.0 || f.ground_slope != 0.0 {
            return Err(not_covered(
                "Terzaghi",
                "a tilted base or sloping ground",
                "Hansen or Vesic",
            ));
        }
        if f.depth > f.full_width {
            return Err(not_covered("Terzaghi", "a depth D greater than B", all));
        }
        let shape = if f.length >= 10.0 * f.width {
            PerTerm::ONE
        } else if f.length - f.width <= 1e-9 * f.width {
            PerTerm {
                cohesion: 1.3,
                overburden: 1.0,
                weight: 0.8,
            }
        } else {
            return Err(not_covered(
                "Terzaghi",
                "a rectangle with 1 < L'/B' < 10 (only strip or square)",
                all,
            ));
        };
        let phi = case.soil.friction_angle;
        let (nc, nq) = n_c_q(phi);
        let bearing = PerTerm {
            cohesion: nc,
            overburden: nq,
            weight: n_gamma(phi),
        };
        let factors = Factors {
            shape,
            ..Factors::level(bearing)
        };
        assemble(case, factors, Combination::Product)
    }
}
