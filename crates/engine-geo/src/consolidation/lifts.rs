//! Loads placed and removed in time, whose stress may fall with the depth: lifts of an
//! embankment and preloads.
use super::{finite, invalid, positive};
use crate::{GeoResult, Parameter, Real};
use engine_core::math;
use std::f64::consts::PI;

/// Load that goes on in a straight line between two times, and may come off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lift {
    /// Pressure when it is whole, kPa.
    pub pressure_kpa: Parameter,
    /// Start and end of its placing, s; the same time for a sudden load.
    pub placed_s: [Real; 2],
    /// Start and end of its removal, s.
    pub removed_s: Option<[Real; 2]>,
    /// Shape in plan; `None` is so wide that its stress does not change with the depth.
    pub embankment: Option<Embankment>,
}

/// Long embankment on an elastic half-space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Embankment {
    /// Half of the width at its crest, m.
    pub half_crest_m: Real,
    /// Width of each slope in plan, m; 0 for vertical sides.
    pub slope_m: Real,
    /// Distance from its axis to the vertical under study, m.
    pub offset_m: Real,
}

impl Embankment {
    fn check(&self) -> GeoResult<()> {
        for (value, name) in [
            (self.half_crest_m, "half width of the crest (m)"),
            (self.slope_m, "width of the slope (m)"),
        ] {
            if finite(value, name)? < 0.0 {
                return Err(invalid(&format!("{name} cannot be negative.")));
            }
        }
        finite(self.offset_m, "offset from the axis (m)")?;
        if self.half_crest_m + self.slope_m <= 0.0 {
            return Err(invalid("The embankment has no width."));
        }
        Ok(())
    }

    /// Vertical stress over the pressure at a depth, m.
    ///
    /// The load is a sum of four corners of `|x|`, and `s/π·atan(s/z)` is what the ground makes of
    /// each: its second derivative is the stress `2z³/π(s² + z²)²` under a line load.
    pub fn influence(&self, depth_m: Real) -> Real {
        let (b, a, x) = (self.half_crest_m, self.slope_m, self.offset_m.abs());
        if depth_m <= 0.0 {
            return if x < b || (x == b && a > 0.0) {
                1.0
            } else if x < a + b {
                (a + b - x) / a
            } else if x == b {
                0.5
            } else {
                0.0
            };
        }
        let z = depth_m;
        if a == 0.0 {
            let edge = |s: Real| (math::atan(s / z) + s * z / (s * s + z * z)) / PI;
            return edge(x + b) - edge(x - b);
        }
        let corner = |s: Real| s / PI * math::atan(s / z);
        (corner(x + a + b) - corner(x + b) - corner(x - b) + corner(x - a - b)) / a
    }
}

/// Side from which a sudden load is seen at its own time.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Side {
    Before,
    After,
}

impl Lift {
    pub(super) fn check(&self) -> GeoResult<()> {
        let [start, end] = self.placed_s;
        for t in self.placed_s.iter().chain(self.removed_s.iter().flatten()) {
            finite(*t, "time of a lift (s)")?;
        }
        if start < 0.0 || end < start {
            return Err(invalid(
                "A lift is placed from a time of 0 or more to a later one.",
            ));
        }
        if let Some([start, stop]) = self.removed_s {
            if start < end || stop < start || stop <= self.placed_s[0] {
                return Err(invalid(
                    "A lift is removed after it is placed, from one time to a later one.",
                ));
            }
        }
        positive(self.pressure_kpa.value, "pressure of a lift (kPa)")?;
        self.embankment.map_or(Ok(()), |e| e.check())
    }

    /// Times where its line bends.
    pub(super) fn breaks(&self) -> impl Iterator<Item = Real> + '_ {
        let removed = self.removed_s.into_iter().flatten();
        self.placed_s.into_iter().chain(removed)
    }

    /// Part of the load that is there.
    pub(super) fn part(&self, time: Real, side: Side) -> Real {
        let ramp = |[start, end]: [Real; 2]| {
            if time > end || (time == end && (end > start || side == Side::After)) {
                1.0
            } else if time <= start {
                0.0
            } else {
                (time - start) / (end - start)
            }
        };
        ramp(self.placed_s) - self.removed_s.map_or(0.0, ramp)
    }
}
