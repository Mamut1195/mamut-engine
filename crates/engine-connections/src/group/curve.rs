//! Load-deformation curves of connectors.
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::FRAC_PI_2;

/// Load against deformation of a connector.
///
/// Implement it for a curve that this module does not have. The load has to be zero without
/// deformation and must not jump.
pub trait Response {
    /// Load at a deformation, m: N for a bolt, and Pa on the throat for a weld.
    ///
    /// `angle` goes from the axis of a weld to the load, from 0 to π/2 rad; it is 0 for bolts.
    fn load(&self, deformation: Real, angle: Real) -> Real;

    /// Largest deformation, m.
    fn limit(&self, angle: Real) -> Real;
}

/// `ultimate (1 − e^(−rate Δ))^exponent` up to a deformation `limit`: the form that Fisher
/// proposed for fasteners. The four values come from tests or from a code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exponential {
    ultimate: Real,
    rate: Real,
    exponent: Real,
    limit: Real,
}

impl Exponential {
    /// Curve from its ultimate load, its rate, 1/m, its exponent, and its limit, m.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values that are not finite and positive.
    pub fn new(ultimate: Real, rate: Real, exponent: Real, limit: Real) -> EResult<Self> {
        Ok(Self {
            ultimate: positive(ultimate, "ultimate load")?,
            rate: positive(rate, "rate of the curve (1/m)")?,
            exponent: positive(exponent, "exponent of the curve")?,
            limit: positive(limit, "deformation limit (m)")?,
        })
    }
}

impl Response for Exponential {
    fn load(&self, deformation: Real, _angle: Real) -> Real {
        let grown = -math::exp_m1(-self.rate * deformation);
        self.ultimate * math::powf(grown.max(0.0), self.exponent)
    }

    fn limit(&self, _angle: Real) -> Real {
        self.limit
    }
}

/// Straight lines through `[deformation, load]`, from the origin to the limit.
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline(Vec<[Real; 2]>);

impl Polyline {
    /// Curve through some points; the origin goes without saying and the last one is the limit.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` without points, when deformations do not increase from
    /// zero, or when a load is not positive.
    pub fn new(points: &[[Real; 2]]) -> EResult<Self> {
        let mut line = vec![[0.0, 0.0]];
        for [deformation, load] in points {
            finite(*deformation, "deformation (m)")?;
            positive(*load, "load of the curve")?;
            if *deformation <= line[line.len() - 1][0] {
                return Err(invalid("Deformations must increase from zero."));
            }
            line.push([*deformation, *load]);
        }
        if line.len() < 2 {
            return Err(invalid("A curve needs at least one point past the origin."));
        }
        Ok(Self(line))
    }

    fn end(&self) -> Real {
        self.0[self.0.len() - 1][0]
    }
}

impl Response for Polyline {
    fn load(&self, deformation: Real, _angle: Real) -> Real {
        match self.0.iter().position(|p| p[0] >= deformation) {
            Some(0) => 0.0,
            Some(i) => {
                let ([x0, y0], [x1, y1]) = (self.0[i - 1], self.0[i]);
                y0 + (y1 - y0) * (deformation - x0) / (x1 - x0)
            }
            None => self.0[self.0.len() - 1][1],
        }
    }

    fn limit(&self, _angle: Real) -> Real {
        self.end()
    }
}

/// Curves of a weld at several angles between its axis and the load.
///
/// Between two angles, the limit and the load at an equal share of the limit are interpolated.
#[derive(Clone, Debug, PartialEq)]
pub struct ByAngle(Vec<(Real, Polyline)>);

impl ByAngle {
    /// Curves with their angle, rad, from 0 to π/2 and in increasing order.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` when the angles do not increase, or do not start at 0 and
    /// end at π/2.
    pub fn new(curves: Vec<(Real, Polyline)>) -> EResult<Self> {
        for (angle, _) in &curves {
            finite(*angle, "angle of the curve (rad)")?;
        }
        let ends = matches!((curves.first(), curves.last()), (Some(a), Some(b))
            if a.0 == 0.0 && (b.0 - FRAC_PI_2).abs() < 1e-6);
        if !ends || curves.windows(2).any(|w| w[1].0 <= w[0].0) {
            return Err(invalid("The angles must increase from 0 to π/2 rad."));
        }
        Ok(Self(curves))
    }

    /// Curves on both sides of an angle and the share of the second one.
    fn around(&self, angle: Real) -> (&Polyline, &Polyline, Real) {
        let after = self.0.iter().position(|c| c.0 >= angle);
        let after = after.unwrap_or(self.0.len() - 1).max(1);
        let ((a, low), (b, high)) = (&self.0[after - 1], &self.0[after]);
        (low, high, ((angle - a) / (b - a)).clamp(0.0, 1.0))
    }
}

impl Response for ByAngle {
    fn load(&self, deformation: Real, angle: Real) -> Real {
        let (low, high, share) = self.around(angle);
        let used = deformation / self.limit(angle);
        let [a, b] = [low, high].map(|c| c.load(used * c.end(), 0.0));
        a + share * (b - a)
    }

    fn limit(&self, angle: Real) -> Real {
        let (low, high, share) = self.around(angle);
        low.end() + share * (high.end() - low.end())
    }
}
