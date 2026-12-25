//! Quadrature, and the pressure of water on a rigid vertical wall that accelerates.
use engine_core::math;
use engine_core::Real;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

/// Nodes and weights of Gauss-Legendre with 2 points on `[0, 1]`, exact for cubics.
pub(crate) const GAUSS_2: [(Real, Real); 2] = [
    (0.211_324_865_405_187_1, 0.5),
    (0.788_675_134_594_812_9, 0.5),
];

/// Points of the tanh-sinh rule on a length, which allows a root or a logarithm at either end.
/// `visit` receives the distances to both ends, each exact near its own, and the weight.
pub(crate) fn tanh_sinh_points(length: Real, mut visit: impl FnMut(Real, Real, Real)) {
    const STEP: Real = 1.0 / 12.0;
    // At t = 3.5 the distance to the end is about 1e-23 of the length, and the weight too.
    const HALF: i32 = 42;
    for i in -HALF..=HALF {
        let t = STEP * Real::from(i);
        let u = FRAC_PI_2 * math::sinh(t);
        // (1 + tanh u)/2 and its complement, without cancellation.
        let start = length / (1.0 + math::exp(-2.0 * u));
        let end = length / (1.0 + math::exp(2.0 * u));
        let c = math::cosh(u);
        let weight = STEP * length * FRAC_PI_4 * math::cosh(t) / (c * c);
        if start > 0.0 && end > 0.0 && weight > 0.0 {
            visit(start, end, weight);
        }
    }
}

/// Integral of `f` over a length by [`tanh_sinh_points`]; zero if the length is.
pub(crate) fn tanh_sinh(length: Real, mut f: impl FnMut(Real, Real) -> Real) -> Real {
    let mut sum = 0.0;
    if length > 0.0 {
        tanh_sinh_points(length, |start, end, weight| sum += weight * f(start, end));
    }
    sum
}

/// `(8/π²)·Σ sin(nπs/2)/n²` over odd `n`, for `s` in `[0, 1]`: pressure over `ρ·a·h` at a depth
/// `s·h` on a rigid vertical wall, with an incompressible liquid of depth `h` without end.
///
/// It equals `(8/π²)·∫ ln cot x dx` from 0 to `πs/4`, here with the logarithm at 0 apart.
pub(crate) fn vertical_wall(s: Real) -> Real {
    // Gauss-Legendre with 8 points on [-1, 1]; ln(x·cot x) is analytic up to π/2.
    const RULE: [(Real, Real); 4] = [
        (0.183_434_642_495_649_8, 0.362_683_783_378_362),
        (0.525_532_409_916_329, 0.313_706_645_877_887_3),
        (0.796_666_477_413_626_7, 0.222_381_034_453_374_48),
        (0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
    ];
    if s <= 0.0 {
        return 0.0;
    }
    let end = FRAC_PI_4 * s;
    let smooth = |x: Real| math::ln(x / math::tan(x));
    let half = end / 2.0;
    let rest: Real = RULE
        .iter()
        .map(|&(x, w)| w * (smooth(half * (1.0 - x)) + smooth(half * (1.0 + x))))
        .sum();
    8.0 / (PI * PI) * (end - end * math::ln(end) + half * rest)
}
