//! Slope without ends that slides on a plane parallel to its face.
use super::{finite, friction_angle, invalid, not_negative, positive};
use crate::earth_pressure::Seismic;
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::FRAC_PI_2;

/// Long slope with a plane slip surface parallel to its face: the shallow slide of sands, and of
/// a thin soil on rock. All the depths are vertical.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InfiniteSlope {
    /// Inclination `β` of the face, rad, in `(0, π/2)`.
    pub inclination: Real,
    /// Vertical depth `z` of the slip surface, m.
    pub depth: Real,
    /// Average total unit weight `γ` down to it, N/m³.
    pub unit_weight: Real,
    /// Cohesion `c` on it, Pa.
    pub cohesion: Real,
    /// Friction angle `φ` on it, rad, in `[0, π/2)`.
    pub friction_angle: Real,
    /// Pore pressure `u` on it, Pa; [`seepage_pressure`] gives that of a steady flow.
    pub pore_pressure: Real,
    /// Pseudostatic coefficients.
    pub seismic: Option<Seismic>,
}

impl InfiniteSlope {
    /// Factor of safety. Per unit of horizontal width,
    ///
    /// `F = {c/cos β + [γz((1 − kv)·cos β − kh·sin β) − u/cos β]·tan φ} / {γz[(1 − kv)·sin β + kh·cos β]}`.
    ///
    /// The effective normal stress does not count when it is negative.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for an inclination outside
    /// `(0, π/2)`, a depth or weight that is not positive, a negative cohesion, pore pressure or
    /// horizontal coefficient, or `kv ≥ 1`.
    pub fn factor(&self) -> EResult<Real> {
        let ((sin, cos), weight, kh, kv) = self.check()?;
        let normal = weight * ((1.0 - kv) * cos - kh * sin) - self.pore_pressure / cos;
        let drive = weight * ((1.0 - kv) * sin + kh * cos);
        let friction = math::tan(self.friction_angle);
        finite(
            (self.cohesion / cos + normal.max(0.0) * friction) / drive,
            "factor of safety",
        )
    }

    /// Horizontal seismic coefficient with which the factor of safety is 1, for the vertical one
    /// given; the horizontal one given does not count. It is negative if the slope fails without
    /// earthquake.
    ///
    /// # Errors
    /// Those of [`Self::factor`].
    pub fn critical_acceleration(&self) -> EResult<Real> {
        let ((sin, cos), weight, _, kv) = self.check()?;
        let friction = math::tan(self.friction_angle);
        let vertical = 1.0 - kv;
        // With a base in compression: c + [γz(vc − ks) − u/c]·f = γz(vs + kc), solved for k.
        let held = (self.cohesion - self.pore_pressure * friction) / (cos * weight);
        let k = (held + vertical * (cos * friction - sin)) / (cos + sin * friction);
        let normal = weight * (vertical * cos - k * sin) - self.pore_pressure / cos;
        let k = if normal >= 0.0 {
            k
        } else {
            self.cohesion / (cos * cos * weight) - vertical * sin / cos
        };
        finite(k, "critical seismic coefficient")
    }

    #[allow(clippy::type_complexity)]
    fn check(&self) -> EResult<((Real, Real), Real, Real, Real)> {
        if positive(self.inclination, "inclination of the slope (rad)")? >= FRAC_PI_2 {
            return Err(invalid(
                "the inclination must be below π/2; give it in radians.",
            ));
        }
        let weight = positive(self.depth, "depth of the slip surface (m)")?
            * positive(self.unit_weight, "unit weight (N/m³)")?;
        not_negative(self.cohesion, "cohesion (Pa)")?;
        friction_angle(self.friction_angle)?;
        not_negative(self.pore_pressure, "pore pressure (Pa)")?;
        let (kh, kv) = self
            .seismic
            .map_or((0.0, 0.0), |s| (s.horizontal, s.vertical));
        not_negative(kh, "horizontal seismic coefficient")?;
        if finite(kv, "vertical seismic coefficient")? >= 1.0 {
            return Err(invalid("the vertical seismic coefficient must be below 1."));
        }
        Ok((math::sin_cos(self.inclination), weight, kh, kv))
    }
}

/// Pore pressure, Pa, on a plane parallel to a long slope with steady uniform flow:
/// `u = γw·h·cos²β·(1 + tan β·tan α)`.
///
/// `height` is the vertical distance `h` from the plane to the free water surface, parallel to
/// the slope, and `flow` the angle `α` of the flow from the face toward the outside, rad: zero
/// for flow parallel to the face, `β` for horizontal flow, negative for flow into the slope.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for an inclination outside
/// `[0, π/2)`, a negative height, a unit weight that is not positive, or a flow outside
/// `(−π/2, π/2)`.
pub fn seepage_pressure(
    inclination: Real,
    height: Real,
    unit_weight: Real,
    flow: Real,
) -> EResult<Real> {
    if not_negative(inclination, "inclination of the slope (rad)")? >= FRAC_PI_2
        || finite(flow, "angle of the flow (rad)")?.abs() >= FRAC_PI_2
    {
        return Err(invalid(
            "the angles of the slope and of the flow must be below π/2; give them in radians.",
        ));
    }
    let head = not_negative(height, "height of the water (m)")?
        * positive(unit_weight, "unit weight of the water (N/m³)")?;
    let (sin, cos) = math::sin_cos(inclination);
    let pressure = head * cos * (cos + sin * math::tan(flow));
    finite(pressure.max(0.0), "pore pressure (Pa)")
}
