//! β method: sand, and clay in the long term, in effective stresses.
//!
//! Shaft `τ = β·σ'v` with `β = K·tan δ`; toe `q = Nq·σ'v` (USACE EM 1110-2-2906, 4-3a(1);
//! FHWA NHI-16-009, 7.2.1.3.4, where Nq is called Nt). K differs in compression and tension.
//! Without a limit both grow with depth for ever, which load tests on long piles in sand do not
//! show: the caller sets the limits of its source, either on the resistance or, with
//! [`Overburden::constant_below`], on the stress.
use super::super::check::{finite, invalid, non_negative, positive};
use super::Friction;
use crate::py::effective_stress_pa;
use crate::StressProfile;
use engine_core::math;
use engine_core::{EResult, Real};

/// Effective vertical stress along the depth, Pa, as straight lines between points.
#[derive(Clone, Debug, PartialEq)]
pub struct Overburden {
    points: Vec<[Real; 2]>,
}

impl Overburden {
    /// Points `[depth, σ'v]`, m and Pa, from the top. Two points at the same depth make a jump.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for fewer than two points,
    /// depths out of order, or negative values.
    pub fn new(points: Vec<[Real; 2]>) -> EResult<Self> {
        if points.len() < 2 {
            return Err(invalid("the overburden needs at least two depths."));
        }
        for &[depth, stress] in &points {
            non_negative(depth, "depth of the overburden (m)")?;
            non_negative(stress, "effective vertical stress (Pa)")?;
        }
        if points.windows(2).any(|p| p[1][0] < p[0][0]) {
            return Err(invalid("the depths of the overburden must not decrease."));
        }
        Ok(Self { points })
    }

    /// Reads a [`StressProfile`] at the depths given, m, and converts its kPa. It is exact when
    /// they include every change of layer and the water table.
    ///
    /// # Errors
    /// Those of the profile and of [`Self::new`].
    pub fn from_profile(profile: &dyn StressProfile, depths: &[Real]) -> EResult<Self> {
        let points = depths
            .iter()
            .map(|&depth| Ok([depth, effective_stress_pa(profile, depth)?]))
            .collect::<EResult<Vec<_>>>()?;
        Self::new(points)
    }

    /// The same stress down to a critical depth, m, and constant from there on.
    ///
    /// # Errors
    /// Those of [`Self::at`].
    pub fn constant_below(&self, depth: Real) -> EResult<Self> {
        let stress = self.at(depth)?;
        let mut points: Vec<_> = self
            .points
            .iter()
            .copied()
            .filter(|p| p[0] < depth)
            .collect();
        points.push([depth, stress]);
        points.push([self.points[self.points.len() - 1][0].max(depth), stress]);
        Self::new(points)
    }

    /// Stress at a depth, Pa. At a jump, that of the point above.
    ///
    /// # Errors
    /// `ENG-E-0010` for a depth outside the points: there is no extrapolation.
    pub fn at(&self, depth: Real) -> EResult<Real> {
        finite(depth, "depth (m)")?;
        for pair in self.points.windows(2) {
            let ([z0, s0], [z1, s1]) = (pair[0], pair[1]);
            if depth >= z0 && depth <= z1 {
                return Ok(if z1 == z0 {
                    s0
                } else {
                    s0 + (s1 - s0) * ((depth - z0) / (z1 - z0))
                });
            }
        }
        Err(invalid(format!(
            "depth {depth} m is outside the overburden, from {} m to {} m; add points.",
            self.points[0][0],
            self.points[self.points.len() - 1][0]
        )))
    }

    /// Lines `([z0, z1], [s0, s1])` between two depths.
    fn lines(&self, [top, bottom]: [Real; 2]) -> EResult<Vec<Friction>> {
        self.at(top)?;
        self.at(bottom)?;
        let mut lines = Vec::new();
        for pair in self.points.windows(2) {
            let ([z0, s0], [z1, s1]) = (pair[0], pair[1]);
            let (from, to) = (z0.max(top), z1.min(bottom));
            if to > from {
                let stress = |z: Real| s0 + (s1 - s0) * ((z - z0) / (z1 - z0));
                lines.push(Friction {
                    depths: [from, to],
                    resistance: [stress(from), stress(to)],
                });
            }
        }
        Ok(lines)
    }
}

/// `β = K·tan δ`, with δ the friction angle between pile and ground, rad.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a negative K or δ outside
/// `[0, π/2)`.
pub fn beta(earth_pressure: Real, interface_angle: Real) -> EResult<Real> {
    non_negative(earth_pressure, "coefficient of earth pressure")?;
    non_negative(interface_angle, "interface friction angle (rad)")?;
    if interface_angle >= std::f64::consts::FRAC_PI_2 {
        return Err(invalid(
            "the interface friction angle must be below π/2; give it in radians.",
        ));
    }
    Ok(earth_pressure * math::tan(interface_angle))
}

/// Shaft between two depths, m, exact for the lines of the overburden, with an optional largest
/// unit resistance, Pa.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for negative ones or depths outside
/// the overburden.
pub fn shaft(
    overburden: &Overburden,
    depths: [Real; 2],
    beta: Real,
    limit: Option<Real>,
) -> EResult<Vec<Friction>> {
    non_negative(beta, "β")?;
    let mut pieces = overburden.lines(depths)?;
    for piece in &mut pieces {
        piece.resistance = piece.resistance.map(|stress| beta * stress);
    }
    let Some(limit) = limit else {
        return Ok(pieces);
    };
    non_negative(limit, "largest unit shaft resistance (Pa)")?;
    let mut limited = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let ([top, bottom], [first, last]) = (piece.depths, piece.resistance);
        let crossing = top + (limit - first) / (last - first) * (bottom - top);
        if (first - limit) * (last - limit) < 0.0 && crossing > top && crossing < bottom {
            limited.push(Friction {
                depths: [top, crossing],
                resistance: [first.min(limit), limit],
            });
            limited.push(Friction {
                depths: [crossing, bottom],
                resistance: [limit, last.min(limit)],
            });
        } else {
            limited.push(Friction {
                depths: piece.depths,
                resistance: piece.resistance.map(|value| value.min(limit)),
            });
        }
    }
    Ok(limited)
}

/// Unit resistance of the toe, Pa: `Nq·σ'v`, with an optional largest value.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for negative ones.
pub fn toe(stress: Real, nq: Real, limit: Option<Real>) -> EResult<Real> {
    non_negative(stress, "effective vertical stress at the toe (Pa)")?;
    let resistance = finite(stress * positive(nq, "Nq")?, "unit toe resistance (Pa)")?;
    match limit {
        None => Ok(resistance),
        Some(limit) => Ok(resistance.min(non_negative(limit, "largest unit toe resistance (Pa)")?)),
    }
}
