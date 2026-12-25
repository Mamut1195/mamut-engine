//! Exact motion of a damped oscillator under a force that is linear in time.
//!
//! `q̈ + 2 ζ ω q̇ + ω² q = p` with `p = p₀ + s t` has the particular solution
//! `(p₀ + s t)/ω² − 2 ζ s/ω³`; the rest is a free vibration, known in closed form. There is
//! no numerical damping, period error, or stability limit, for any ζ ≥ 0.

use engine_core::math;
use engine_core::Real;

/// Free vibration of one oscillator across a fixed time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Propagator {
    eigenvalue: Real,
    omega: Real,
    damping: Real,
    sine: Real,
    cosine: Real,
}

impl Propagator {
    /// Oscillator with `ω² = eigenvalue > 0` and damping ratio ζ ≥ 0, across `time` seconds.
    pub fn new(eigenvalue: Real, damping: Real, time: Real) -> Self {
        let omega = math::sqrt(eigenvalue);
        // e^(−ζωt) sin(ω_d t)/√(1 − ζ²) and e^(−ζωt) cos(ω_d t), and their limits for ζ ≥ 1.
        let (sine, cosine) = if damping < 1.0 {
            let ratio = math::sqrt(1.0 - damping * damping);
            let (sine, cosine) = math::sin_cos(omega * ratio * time);
            let decay = math::exp(-damping * omega * time);
            (decay * sine / ratio, decay * cosine)
        } else {
            let ratio = math::sqrt(damping * damping - 1.0);
            // ζ − √(ζ² − 1), without cancellation.
            let slow = math::exp(-omega * time / (damping + ratio));
            if ratio == 0.0 {
                (slow * omega * time, slow)
            } else {
                let part = math::exp_m1(-2.0 * ratio * omega * time);
                (-slow * part / (2.0 * ratio), slow * (1.0 + part / 2.0))
            }
        };
        Self {
            eigenvalue,
            omega,
            damping,
            sine,
            cosine,
        }
    }

    /// Position and velocity at the end, from those at the start. The force goes from
    /// `p[0]` to `p[1]` with this `slope`, per second.
    pub fn advance(&self, state: [Real; 2], p: [Real; 2], slope: Real) -> [Real; 2] {
        let Self {
            eigenvalue,
            omega,
            damping,
            sine,
            cosine,
        } = *self;
        let lag = 2.0 * damping * slope / (omega * eigenvalue);
        let x = state[0] - (p[0] / eigenvalue - lag);
        let v = state[1] - slope / eigenvalue;
        [
            (cosine + damping * sine) * x + sine / omega * v + (p[1] / eigenvalue - lag),
            (cosine - damping * sine) * v - omega * sine * x + slope / eigenvalue,
        ]
    }
}
