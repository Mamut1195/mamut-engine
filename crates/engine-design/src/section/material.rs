//! Material curves for strength: concrete in compression and reinforcing steel.
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Concrete in compression, without tension. Stresses and strains are given as positive.
#[derive(Clone, Debug, PartialEq)]
pub struct Concrete(pub(super) Curve);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Curve {
    Block {
        stress: Real,
        depth_ratio: Real,
    },
    Parabola {
        strength: Real,
        peak: Real,
        exponent: Real,
    },
    Points(Vec<[Real; 2]>),
}

impl Concrete {
    /// Uniform `stress` over `depth_ratio` times the depth of the neutral axis.
    ///
    /// # Errors
    /// `ENG-E-0010` for a stress that is not positive or a ratio outside 0 to 1.
    pub fn block(stress: Real, depth_ratio: Real) -> EResult<Self> {
        positive(stress, "concrete stress (Pa)")?;
        if positive(depth_ratio, "depth_ratio")? > 1.0 {
            return Err(invalid("depth_ratio must be at most 1."));
        }
        Ok(Self(Curve::Block {
            stress,
            depth_ratio,
        }))
    }

    /// `strength (1 − (1 − ε/peak_strain)^exponent)` up to `peak_strain`, then constant.
    ///
    /// # Errors
    /// `ENG-E-0010` for values that are not positive or an exponent below 1.
    pub fn parabola(strength: Real, peak_strain: Real, exponent: Real) -> EResult<Self> {
        positive(strength, "concrete strength (Pa)")?;
        positive(peak_strain, "peak_strain")?;
        if finite(exponent, "exponent")? < 1.0 {
            return Err(invalid("exponent must be at least 1."));
        }
        Ok(Self(Curve::Parabola {
            strength,
            peak: peak_strain,
            exponent,
        }))
    }

    /// Straight lines through `(strain, stress)` from the origin, constant after the last one.
    ///
    /// # Errors
    /// `ENG-E-0010` without points, or when strains do not increase from zero or some stress
    /// is negative.
    pub fn points(points: &[(Real, Real)]) -> EResult<Self> {
        Ok(Self(Curve::Points(polyline(points)?)))
    }

    /// Proportional to strain with modulus `e`, for service loads.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a modulus that is not finite and positive.
    pub fn linear(e: Real) -> EResult<Self> {
        Self::points(&[(1.0, positive(e, "concrete modulus (Pa)")?)])
    }

    /// Stress at a compression strain, Pa; `top` is that of the most compressed face.
    pub(super) fn stress(&self, strain: Real, top: Real) -> Real {
        if strain <= 0.0 {
            return 0.0;
        }
        match &self.0 {
            Curve::Block {
                stress,
                depth_ratio,
            } => {
                if strain >= (1.0 - depth_ratio) * top {
                    *stress
                } else {
                    0.0
                }
            }
            Curve::Parabola {
                strength,
                peak,
                exponent,
            } => {
                let rest = 1.0 - strain / peak;
                if rest <= 0.0 {
                    *strength
                } else if *exponent == 2.0 {
                    strength * (1.0 - rest * rest)
                } else {
                    strength * (1.0 - math::powf(rest, *exponent))
                }
            }
            Curve::Points(points) => interpolate(points, strain),
        }
    }

    /// Compression strains where the curve changes its formula, in increasing order.
    pub(super) fn breaks(&self, top: Real, out: &mut Vec<Real>) {
        out.clear();
        match &self.0 {
            Curve::Block { depth_ratio, .. } => out.push((1.0 - depth_ratio) * top),
            Curve::Parabola { peak, .. } => out.extend([0.0, *peak]),
            Curve::Points(points) => out.extend(points.iter().map(|p| p[0])),
        }
    }

    /// Slope of the curve at a compression strain, Pa; at zero, that of the start.
    pub(super) fn tangent(&self, strain: Real) -> Real {
        if strain < 0.0 {
            return 0.0;
        }
        match &self.0 {
            Curve::Block { .. } => 0.0,
            Curve::Parabola {
                strength,
                peak,
                exponent,
            } => {
                let rest = 1.0 - strain / peak;
                if rest <= 0.0 {
                    0.0
                } else {
                    strength * exponent / peak * math::powf(rest, exponent - 1.0)
                }
            }
            Curve::Points(points) => slope(points, strain),
        }
    }

    /// Stress and depth ratio of a block, the only curve that is not a function of strain.
    pub(super) fn as_block(&self) -> Option<(Real, Real)> {
        match self.0 {
            Curve::Block {
                stress,
                depth_ratio,
            } => Some((stress, depth_ratio)),
            _ => None,
        }
    }

    /// Largest stress between zero and a compression strain, Pa.
    pub(super) fn peak_stress(&self, strain: Real) -> Real {
        let passed = |p: &&[Real; 2]| p[0] <= strain;
        let points = match &self.0 {
            Curve::Points(points) => points.as_slice(),
            _ => &[],
        };
        let largest = points.iter().filter(passed).map(|p| p[1]);
        largest.fold(self.stress(strain, strain), Real::max)
    }

    /// Peak strain of a rise that is not a polynomial.
    pub(super) fn power(&self) -> Option<Real> {
        match self.0 {
            Curve::Parabola { peak, exponent, .. } if exponent != 2.0 => Some(peak),
            _ => None,
        }
    }
}

/// Reinforcing steel, equal in tension and compression.
#[derive(Clone, Debug, PartialEq)]
pub struct Steel(pub(super) Vec<[Real; 2]>);

impl Steel {
    /// Elastic with modulus `e` up to `fy`, then constant.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values that are not finite and positive.
    pub fn elastic_plastic(e: Real, fy: Real) -> EResult<Self> {
        let e = positive(e, "steel modulus (Pa)")?;
        Self::points(&[(positive(fy, "fy (Pa)")? / e, fy)])
    }

    /// Straight lines through `(strain, stress)` from the origin, constant after the last one.
    ///
    /// # Errors
    /// As [`Concrete::points`].
    pub fn points(points: &[(Real, Real)]) -> EResult<Self> {
        Ok(Self(polyline(points)?))
    }

    /// Proportional to strain with modulus `e`, for service loads.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a modulus that is not finite and positive.
    pub fn linear(e: Real) -> EResult<Self> {
        Self::points(&[(1.0, positive(e, "steel modulus (Pa)")?)])
    }

    /// Least strain that gives a stress, such as that of a tendon before it works with the
    /// section.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a stress that the curve does not reach.
    pub fn strain_at(&self, stress: Real) -> EResult<Real> {
        let size = finite(stress, "steel stress (Pa)")?.abs();
        let found = self.0.windows(2).find(|w| w[1][1] >= size);
        let [[x0, y0], [x1, y1]] =
            found
                .and_then(|w| <[_; 2]>::try_from(w).ok())
                .ok_or_else(|| {
                    invalid(format!(
                        "The curve of the steel does not reach a stress of {stress} Pa."
                    ))
                })?;
        let strain = if y1 > y0 {
            x0 + (x1 - x0) * (size - y0) / (y1 - y0)
        } else {
            x0
        };
        Ok(if stress < 0.0 { -strain } else { strain })
    }

    /// Strain where the first straight line ends.
    pub(super) fn straight(&self) -> Real {
        self.0[1][0]
    }

    pub(super) fn tangent(&self, strain: Real) -> Real {
        slope(&self.0, strain.abs())
    }

    pub(super) fn stress(&self, strain: Real) -> Real {
        let stress = interpolate(&self.0, strain.abs());
        if strain < 0.0 {
            -stress
        } else {
            stress
        }
    }
}

/// Points with the origin in front.
fn polyline(points: &[(Real, Real)]) -> EResult<Vec<[Real; 2]>> {
    let mut line = vec![[0.0, 0.0]];
    for (strain, stress) in points {
        finite(*strain, "strain")?;
        finite(*stress, "stress (Pa)")?;
        if *strain <= line[line.len() - 1][0] || *stress < 0.0 {
            return Err(invalid(
                "Material curve: strains must increase from zero and stresses cannot be negative.",
            ));
        }
        line.push([*strain, *stress]);
    }
    if line.iter().all(|p| p[1] == 0.0) {
        return Err(invalid("Material curve: it needs some stress."));
    }
    Ok(line)
}

fn slope(line: &[[Real; 2]], strain: Real) -> Real {
    let after = line.iter().position(|p| p[0] > strain);
    after.map_or(0.0, |i| {
        let ([x0, y0], [x1, y1]) = (line[i.max(1) - 1], line[i.max(1)]);
        (y1 - y0) / (x1 - x0)
    })
}

fn interpolate(line: &[[Real; 2]], strain: Real) -> Real {
    match line.iter().position(|p| p[0] >= strain) {
        Some(0) => line[0][1],
        Some(i) => {
            let ([x0, y0], [x1, y1]) = (line[i - 1], line[i]);
            y0 + (y1 - y0) * (strain - x0) / (x1 - x0)
        }
        None => line[line.len() - 1][1],
    }
}
