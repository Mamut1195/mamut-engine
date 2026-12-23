//! Where strength is reached and how it is reduced. The caller gives every value.
use crate::{invalid, positive};
use engine_core::{EResult, Real};

/// Strain of the bars in pure tension when steel has no strain limit.
const UNLIMITED: Real = 1.0;

/// Strains, all positive, at which the section reaches its strength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrainLimits {
    /// Compression of the most compressed face, with part of the section in tension.
    pub crushing: Real,
    /// Compression when it is uniform, at most `crushing`; `None` keeps `crushing`. From the
    /// neutral axis at the far face to uniform compression, the plane turns about the depth
    /// that has this strain in both.
    pub uniform: Option<Real>,
    /// Tension of the bar farthest from the compressed face; `None` for no limit.
    pub steel: Option<Real>,
}

/// Strength reduction as a function of the strain, for codes that reduce the section.
///
/// Codes that reduce each material pass curves already reduced and [`Reduction::none`].
#[derive(Clone, Debug, PartialEq)]
pub struct Reduction {
    /// `(tension strain of the farthest bar, factor)`, increasing in strain; linear between
    /// points and constant outside them. Compression is negative.
    pub factors: Vec<(Real, Real)>,
    /// Largest share of the reduced pure compression that can be used, from 0 to 1.
    pub compression_cap: Real,
}

impl Reduction {
    /// Strength without reduction.
    pub fn none() -> Self {
        Self {
            factors: vec![(0.0, 1.0)],
            compression_cap: 1.0,
        }
    }

    pub(super) fn checked(self) -> EResult<Self> {
        let ordered = self.factors.windows(2).all(|w| w[0].0 < w[1].0);
        let valid = |v: Real| v > 0.0 && v <= 1.0;
        let factors = |f: &(Real, Real)| f.0.is_finite() && valid(f.1);
        if self.factors.is_empty()
            || !ordered
            || !self.factors.iter().all(factors)
            || !valid(self.compression_cap)
        {
            return Err(invalid(
                "Reduction: factors and compression_cap go from above 0 to 1, and strains must increase.",
            ));
        }
        Ok(self)
    }

    pub(super) fn factor(&self, strain: Real) -> Real {
        let points = &self.factors;
        match points.iter().position(|p| p.0 >= strain) {
            Some(0) => points[0].1,
            Some(i) => {
                let ((x0, y0), (x1, y1)) = (points[i - 1], points[i]);
                y0 + (y1 - y0) * (strain - x0) / (x1 - x0)
            }
            None => points[points.len() - 1].1,
        }
    }
}

/// Plane of strains by its value at the most compressed face and its slope with depth, 1/m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Plane {
    pub top: Real,
    pub slope: Real,
}

impl StrainLimits {
    pub(super) fn checked(self) -> EResult<Self> {
        positive(self.crushing, "crushing strain")?;
        if let Some(steel) = self.steel {
            positive(steel, "steel strain limit")?;
        }
        if let Some(uniform) = self.uniform {
            if positive(uniform, "uniform strain limit")? > self.crushing {
                return Err(invalid(
                    "The uniform strain limit cannot exceed the crushing strain.",
                ));
            }
        }
        Ok(self)
    }

    /// Limit plane at `t`: 0 is pure tension and [`Self::END`] is uniform compression.
    ///
    /// From 0 to 1 the farthest bar, at depth `bar`, keeps its limit; from 1 to 2 the
    /// compressed face does; from 2 to 3 the plane turns to uniform compression. `height` is
    /// the depth of the section.
    pub(super) fn plane(&self, t: Real, height: Real, bar: Real) -> Plane {
        let ecu = self.crushing;
        let between = |a: Plane, b: Plane, s: Real| Plane {
            top: a.top + (b.top - a.top) * s,
            slope: a.slope + (b.slope - a.slope) * s,
        };
        let flat = |top: Real| Plane { top, slope: 0.0 };
        let crushed = |slope: Real| Plane { top: -ecu, slope };
        let far = if self.uniform.is_some() {
            ecu / height
        } else {
            0.0
        };
        if t <= 0.0 {
            return flat(self.steel.unwrap_or(UNLIMITED));
        }
        if t >= Self::END {
            return flat(-self.uniform.unwrap_or(ecu));
        }
        if t > 2.0 {
            return between(crushed(far), flat(-self.uniform.unwrap_or(ecu)), t - 2.0);
        }
        match self.steel {
            Some(steel) if t <= 1.0 => between(flat(steel), crushed((steel + ecu) / bar), t),
            Some(steel) => between(crushed((steel + ecu) / bar), crushed(far), t - 1.0),
            // Without a limit the slope starts at infinity: the axis depth moves instead.
            None => {
                let s = t / 2.0;
                crushed(far + ecu * (1.0 - s) / (height * s))
            }
        }
    }

    pub(super) const END: Real = 3.0;
}
