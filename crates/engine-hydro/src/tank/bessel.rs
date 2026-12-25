//! Bessel functions of order 0 and 1 that the liquid of a circular tank needs.
use engine_core::math;
use engine_core::Real;
use std::f64::consts::{FRAC_PI_4, PI};

/// `J₀(x)` and `J₁(x)` for `x ≥ 0`.
pub(super) fn j01(x: Real) -> [Real; 2] {
    if x > 30.0 {
        return [hankel(0.0, x), hankel(1.0, x)];
    }
    // Bessel's integral by the trapezoidal rule, which converges faster than any power once it
    // has more points than x.
    let n = 60;
    let mut sum = [1.0, 0.0];
    for i in 1..n {
        let t = PI * Real::from(i) / Real::from(n);
        let phase = x * math::sin(t);
        sum[0] += math::cos(phase);
        sum[1] += math::cos(t - phase);
    }
    // Ends: cos 0 = cos 0 = 1 for order 0; cos 0 = 1 and cos π = −1 for order 1.
    [sum[0] / Real::from(n), sum[1] / Real::from(n)]
}

/// Asymptotic series of Hankel.
fn hankel(order: Real, x: Real) -> Real {
    let mu = 4.0 * order * order;
    let (mut p, mut q) = (1.0, 0.0);
    let mut term = 1.0;
    for k in 1..=20 {
        let odd = 2.0 * Real::from(k) - 1.0;
        term *= (mu - odd * odd) / (Real::from(k) * 8.0 * x);
        match k % 4 {
            1 => q += term,
            2 => p -= term,
            3 => q -= term,
            _ => p += term,
        }
        if term.abs() < 1e-17 {
            break;
        }
    }
    let phase = x - (2.0 * order + 1.0) * FRAC_PI_4;
    math::sqrt(2.0 / (PI * x)) * (p * math::cos(phase) - q * math::sin(phase))
}

/// The `n`-th positive root of `J₁'`, from 1.
pub(super) fn j1_prime_root(n: usize) -> Real {
    let b = (n as Real - 0.25) * PI;
    let mut x = b - 7.0 / (8.0 * b);
    for _ in 0..20 {
        let [j0, j1] = j01(x);
        let slope = j0 - j1 / x;
        // From Bessel's equation, J₁'' = −J₁'/x − (1 − 1/x²)·J₁.
        let step = slope / (-slope / x - (1.0 - 1.0 / (x * x)) * j1);
        x -= step;
        if step.abs() < 1e-14 * x {
            break;
        }
    }
    x
}

/// `I₁(x)/I₁'(x)` for `x > 0`.
pub(super) fn i1_over_slope(x: Real) -> Real {
    if x > 25.0 {
        // Asymptotic series of I₀ and I₁; their common factor cancels.
        let series = |mu: Real| {
            let (mut sum, mut term) = (1.0, 1.0);
            for k in 1..=20 {
                let odd = 2.0 * Real::from(k) - 1.0;
                term *= (odd * odd - mu) / (Real::from(k) * 8.0 * x);
                sum += term;
                if term.abs() < 1e-17 {
                    break;
                }
            }
            sum
        };
        return 1.0 / (series(0.0) / series(4.0) - 1.0 / x);
    }
    // Integrals of I₀ and I₁ by the trapezoidal rule, both times e^-x.
    let n = 40 + (6.0 * math::sqrt(x)) as i32;
    let mut sum = [
        (1.0 + math::exp(-2.0 * x)) / 2.0,
        (1.0 - math::exp(-2.0 * x)) / 2.0,
    ];
    for i in 1..n {
        let c = math::cos(PI * Real::from(i) / Real::from(n));
        let e = math::exp(x * (c - 1.0));
        sum[0] += e;
        sum[1] += e * c;
    }
    1.0 / (sum[0] / sum[1] - 1.0 / x)
}
