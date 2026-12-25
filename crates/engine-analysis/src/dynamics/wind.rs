//! Spectral density of the wind on several points, for [`super::random`].
//!
//! With small turbulence, a gust `u` on a mean speed `U` changes the mean force `F` by
//! `2 F u/U`. Each source is the load case of the **mean** wind on a part of the structure,
//! such as a story, and its random factor is `2u/U`: the co-spectrum of two of them is
//! `4 √(S_k S_l)/(U_k U_l) · γ_kl(f)`.
//!
//! The spectrum of the turbulence, the mean speeds, and the coherence γ are given by the
//! caller. It is the quasi-steady along-wind response: it has no vortex shedding, and no
//! aerodynamic damping, which the caller adds to the damping of the modes.

use super::invalid;
use super::random::{merged, FrequencyTable, SpectralDensity};
use crate::finite;
use engine_core::math;
use engine_core::{EResult, Real};

/// Root of the coherence of two points at a frequency, Hz: their normalized co-spectrum.
pub type Coherence<'a> = dyn Fn(Real, usize, usize) -> Real + 'a;

/// Part of the structure with one mean wind.
#[derive(Clone, Debug, PartialEq)]
pub struct GustPoint {
    /// Center of its area, m.
    pub position: [Real; 3],
    /// Mean speed of the wind, m/s.
    pub mean_speed: Real,
    /// One-sided spectrum of the speed along the wind, (m/s)²/Hz. The reduction of a large
    /// area, if any, is already in it.
    pub turbulence: FrequencyTable,
}

/// Gusts on several points.
pub struct GustSpectrum<'a> {
    points: &'a [GustPoint],
    coherence: &'a Coherence<'a>,
    frequencies: Vec<Real>,
}

impl<'a> GustSpectrum<'a> {
    /// Points in the order of the load cases of their mean wind.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 without points or with a mean speed that is not positive; ENG-E-0008 for
    /// nonfinite values.
    pub fn new(points: &'a [GustPoint], coherence: &'a Coherence<'a>) -> EResult<Self> {
        validate(points)?;
        Ok(Self {
            points,
            coherence,
            frequencies: merged(points.iter().map(|p| &p.turbulence)),
        })
    }
}

fn validate(points: &[GustPoint]) -> EResult<()> {
    for point in points {
        finite(&point.position)?;
        finite(&[point.mean_speed])?;
    }
    if points.is_empty() || points.iter().any(|p| p.mean_speed <= 0.0) {
        return Err(invalid("the gusts need points with a positive mean speed."));
    }
    Ok(())
}

/// Davenport's exponential root coherence, `exp(−f √Σ(Cᵢ Δᵢ)² / Ū)`, with Δ the distance
/// between the points along each global axis and Ū the mean of their speeds.
///
/// `decay` has the coefficient C of each axis. The expression is for distances across the
/// wind that are small against the size of the gusts: at low frequencies it takes far points
/// as if they had the same gust, which is on the safe side for the total force and not for a
/// difference between them.
///
/// # Errors
///
/// ENG-E-0010 for a negative coefficient or invalid points; ENG-E-0008 for nonfinite values.
pub fn exponential_coherence(
    points: &[GustPoint],
    decay: [Real; 3],
) -> EResult<impl Fn(Real, usize, usize) -> Real + '_> {
    finite(&decay)?;
    validate(points)?;
    if decay.iter().any(|c| *c < 0.0) {
        return Err(invalid("a coefficient of coherence must not be negative."));
    }
    Ok(move |f: Real, k: usize, l: usize| {
        let (a, b) = (&points[k], &points[l]);
        let part = |i: usize| decay[i] * (a.position[i] - b.position[i]);
        let distance = math::hypot(math::hypot(part(0), part(1)), part(2));
        math::exp(-2.0 * f * distance / (a.mean_speed + b.mean_speed))
    })
}

impl SpectralDensity for GustSpectrum<'_> {
    fn size(&self) -> usize {
        self.points.len()
    }

    fn frequencies(&self) -> &[Real] {
        &self.frequencies
    }

    fn fill(&self, f: Real, density: &mut [Real]) -> EResult<()> {
        let count = self.points.len();
        let root = |p: &GustPoint| 2.0 * math::sqrt(p.turbulence.at(f)) / p.mean_speed;
        let roots: Vec<_> = self.points.iter().map(root).collect();
        for k in 0..count {
            for l in 0..=k {
                let coherence = if k == l {
                    1.0
                } else {
                    (self.coherence)(f, k, l)
                };
                finite(&[coherence])?;
                if coherence.abs() > 1.0 {
                    return Err(invalid("a coherence goes from −1 to 1."));
                }
                let value = roots[k] * roots[l] * coherence;
                density[k * count + l] = value;
                density[l * count + k] = value;
            }
        }
        Ok(())
    }
}
