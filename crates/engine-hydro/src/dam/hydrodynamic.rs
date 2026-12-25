//! Pressure that a horizontal earthquake adds to the reservoir, on a rigid dam.
use crate::numeric::{tanh_sinh, vertical_wall};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::{FRAC_PI_2, PI};

/// Steepest lean of [`Hydrodynamic::InclinedFace`], rad: 85°.
const MAX_LEAN: Real = 85.0 * PI / 180.0;

/// Added pressure of the reservoir, normal to the upstream face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReservoirWave {
    /// Horizontal acceleration of the dam and the ground over that of gravity, positive when it
    /// adds pressure on the dam.
    pub coefficient: Real,
    /// Level of the bottom of the reservoir, m.
    pub bottom: Real,
    /// How the pressure changes with the depth.
    pub method: Hydrodynamic,
}

/// Methods for the added pressure, `C·α·γw·h`, with `h` the depth of the reservoir, `α` the
/// coefficient of the acceleration and `C` that of [`Hydrodynamic::coefficient`].
///
/// All are for a rigid dam, a long reservoir and a flat bottom that does not absorb. A dam that
/// amplifies the motion toward its crest has more pressure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hydrodynamic {
    /// Series of Westergaard for a vertical face and compressible water, in a harmonic motion
    /// slower than the reservoir: near its own period, `4h/c`, the pressure grows without bound.
    Westergaard {
        /// Period of the motion, s.
        period: Real,
        /// Speed of sound in water, m/s, about 1440.
        sound_speed: Real,
    },
    /// Parabola of Westergaard, `C = 7/8·√(y/h)`. Above the exact one for slow motions: 18 % at
    /// the bottom, and more near the surface.
    WestergaardParabola,
    /// Curve that Zangar fitted to his measurements on faces of constant slope,
    /// `C = Cm/2·[u(2 − u) + √(u(2 − u))]`, with `u = y/h`.
    Zangar {
        /// Largest coefficient `Cm`, which he gives in a chart: 0.735 for a vertical face and
        /// 0.165 for one at 75° from the vertical, almost in a straight line between them.
        peak: Real,
    },
    /// Exact pressure of incompressible water on a face of constant slope: the problem that
    /// Zangar measured, solved, so it needs no chart. With an angle of 0 it is the series of
    /// Westergaard for a very slow motion. Computed to about 1e-8 of its value; it costs far more
    /// than the others, some milliseconds for the force on a face.
    InclinedFace {
        /// Angle of the face from the vertical, rad, positive when the water is above it; up to
        /// 85° either way.
        angle: Real,
    },
}

impl Hydrodynamic {
    fn check(&self, reservoir_depth: Real) -> EResult<()> {
        let h = positive(reservoir_depth, "depth of the reservoir (m)")?;
        match *self {
            Self::Westergaard {
                period,
                sound_speed,
            } => {
                positive(period, "period of the earthquake (s)")?;
                positive(sound_speed, "speed of sound in water (m/s)")?;
                let own = 4.0 * h / sound_speed;
                if own >= period {
                    return Err(invalid(format!(
                        "Dam: Westergaard's series is for a motion slower than the reservoir, whose \
                         period is {own} s; use a longer one."
                    )));
                }
            }
            Self::WestergaardParabola => {}
            Self::Zangar { peak } => {
                positive(peak, "largest pressure coefficient of Zangar")?;
            }
            Self::InclinedFace { angle } => {
                if finite(angle, "angle of the upstream face (rad)")?.abs() > MAX_LEAN {
                    return Err(invalid(
                        "Dam: the face must be within 85° of the vertical; give the angle in \
                         radians from the vertical.",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Coefficient `C` at a depth below the surface of a reservoir, both in m.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a depth outside the
    /// reservoir, a motion not slower than it, or data of the method outside their range.
    pub fn coefficient(&self, depth: Real, reservoir_depth: Real) -> EResult<Real> {
        self.check(reservoir_depth)?;
        if crate::not_negative(depth, "depth below the surface (m)")? > reservoir_depth {
            return Err(invalid(
                "Dam: the point is below the bottom of the reservoir.",
            ));
        }
        finite(
            self.value(depth / reservoir_depth, reservoir_depth),
            "pressure coefficient",
        )
    }

    /// `C` at a fraction of the depth, already checked.
    fn value(&self, s: Real, h: Real) -> Real {
        match *self {
            Self::Westergaard {
                period,
                sound_speed,
            } => {
                // The sum for slow motions is known; what is left falls as 1/n⁴.
                let r = 4.0 * h / (sound_speed * period);
                let mut value = vertical_wall(s);
                for i in 0..200 {
                    let n = 2.0 * Real::from(i) + 1.0;
                    let q = r * r / (n * n);
                    let c = math::sqrt(1.0 - q);
                    let change = q / (c * (1.0 + c));
                    value += 8.0 / (PI * PI * n * n) * change * math::sin(n * FRAC_PI_2 * s);
                }
                value
            }
            Self::WestergaardParabola => 0.875 * math::sqrt(s),
            Self::Zangar { peak } => {
                let v = s * (2.0 - s);
                peak / 2.0 * (v + math::sqrt(v))
            }
            Self::InclinedFace { angle } => inclined(angle, s),
        }
    }
}

impl ReservoirWave {
    pub(super) fn check(&self, level: Real) -> EResult<()> {
        finite(self.coefficient, "seismic coefficient of the reservoir")?;
        finite(self.bottom, "level of the bottom of the reservoir (m)")?;
        self.method.check(level - self.bottom)
    }

    /// Pressure at a depth, Pa; none below the bottom of the reservoir.
    pub(super) fn pressure(&self, unit_weight: Real, level: Real, depth: Real) -> Real {
        let h = level - self.bottom;
        let s = depth / h;
        if s <= 0.0 || s > 1.0 + 1e-9 {
            return 0.0;
        }
        self.coefficient * unit_weight * h * self.method.value(s.min(1.0), h)
    }
}

/// Exact coefficient on a face at `angle` from the vertical.
///
/// The water, a half strip with a slanted end, is mapped to a quarter plane where the face goes
/// from 0 to 1, with `sin t` as the coordinate. With `w = ln tan t` and `m = 2θ/π`, the depth at
/// `a` is `(2·cos θ/π)·∫ e^(−mw)/(2·cosh w) dw` up to `a`, and the pressure is the sum of sources
/// of that density along the face with their images. `provenance/ENG-HYD-001.md` derives it.
fn inclined(angle: Real, s: Real) -> Real {
    if s <= 0.0 {
        return 0.0;
    }
    let m = angle / FRAC_PI_2;
    let scale = math::cos(angle) / FRAC_PI_2;
    // Place of the point, from the nearer end of the face. At the bottom, 1e-17 above it.
    let top = scale * tail(1.0 - m, 0.0);
    let a = if s < top {
        -place(1.0 - m, s / scale)
    } else {
        place(1.0 + m, (1.0 - s).max(1e-17) / scale)
    };
    let density = |w: Real| math::exp(-m * w - w.abs()) / (1.0 + math::exp(-2.0 * w.abs()));
    let part = |w: Real, gap: Real| density(w) * source(w, a, gap);
    // Three stretches, cut at the point and at w = 0, where the density bends. The outer ones
    // stop where nothing is left.
    let (low, high) = (a.min(0.0), a.max(0.0));
    let (to_low, to_high) = (a - low, high - a);
    let before = tanh_sinh(40.0 / (2.0 - m), |_, d| part(low - d, to_low + d));
    let between = tanh_sinh(high - low, |up, down| {
        part(low + up, if a < 0.0 { up } else { down })
    });
    let after = tanh_sinh(40.0 / (1.0 + m), |d, _| part(high + d, to_high + d));
    scale / PI * (before + between + after)
}

/// `∫ e^(−λv)/(1 + e^(−2v)) dv` from `v ≥ 0` on: an alternating series, added up with the
/// weights of Chebyshev polynomials (Cohen, Rodriguez Villegas and Zagier).
fn tail(rate: Real, v: Real) -> Real {
    const TERMS: i32 = 22;
    let n = Real::from(TERMS);
    let d = math::cosh(n * math::ln(3.0 + math::sqrt(8.0)));
    let (mut b, mut c, mut sum) = (-1.0, -d, 0.0);
    for k in 0..TERMS {
        let k = Real::from(k);
        c = b - c;
        sum += c * math::exp(-2.0 * k * v) / (2.0 * k + rate);
        b *= (k + n) * (k - n) / ((k + 0.5) * (k + 1.0));
    }
    math::exp(-rate * v) * sum / d
}

/// The `v` where [`tail`] is `target`, by Newton on its logarithm, almost a straight line.
fn place(rate: Real, target: Real) -> Real {
    let mut v = 0.0;
    for _ in 0..50 {
        let t = tail(rate, v);
        let slope = math::exp(-rate * v) / (1.0 + math::exp(-2.0 * v)) / t;
        let next = (v + math::ln(t / target) / slope).max(0.0);
        let done = (next - v).abs() <= 1e-15 * (1.0 + v);
        v = next;
        if done {
            break;
        }
    }
    v
}

/// `ln|(sin t + sin a)/(sin t − sin a)|` from the logarithms of the tangents and their distance.
fn source(w: Real, a: Real, gap: Real) -> Real {
    // ln(1 + e^(2w)) without overflow.
    let soft = |w: Real| (2.0 * w).max(0.0) + math::ln_1p(math::exp(-2.0 * w.abs()));
    let (low, high) = (w.min(a), w.max(a));
    let ratio = math::exp((soft(high) - soft(low)) / 2.0 - gap);
    if ratio < 0.5 {
        math::ln_1p(2.0 * ratio / (1.0 - ratio))
    } else {
        2.0 * math::ln_1p(ratio) - math::ln(-math::exp_m1(-2.0 * gap)) + soft(low)
    }
}
