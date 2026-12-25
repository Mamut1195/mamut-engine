//! Loads of a wall together, and where its forces are largest.
use super::wall::{Wall, WallForces};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_geo::earth_pressure::Distribution;

/// Points of the search in the length where an edge disturbance decays, `1/β`.
const POINTS_PER_DECAY: Real = 8.0;
/// Values under this part of what the displacements would ask for in a held wall are rounding.
const ROUNDING: Real = 1e-9;

/// A value and its depth below the top, m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    /// With its sign.
    pub value: Real,
    /// Depth, m.
    pub depth: Real,
}

/// Largest values along a wall, from [`Wall::peaks`]; `None` where there is none of that sign.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WallPeaks {
    /// Radial displacement, m, of either sign.
    pub displacement: Option<Peak>,
    /// Ring force in tension, N/m.
    pub hoop_tension: Option<Peak>,
    /// Ring force in compression, N/m, negative.
    pub hoop_compression: Option<Peak>,
    /// Vertical moment that stretches the outer face, N·m/m.
    pub outer_moment: Option<Peak>,
    /// Vertical moment that stretches the inner face, N·m/m, negative.
    pub inner_moment: Option<Peak>,
    /// Shear, N/m, of either sign.
    pub shear: Option<Peak>,
}

impl WallForces {
    /// Sum of the forces of several loads at one depth, each times its factor: the wall is linear.
    pub fn combine(parts: &[(Real, Self)]) -> Self {
        let sum = |get: fn(&Self) -> Real| parts.iter().map(|(f, w)| f * get(w)).sum();
        Self {
            displacement: sum(|w| w.displacement),
            rotation: sum(|w| w.rotation),
            hoop: sum(|w| w.hoop),
            moment: sum(|w| w.moment),
            hoop_moment: sum(|w| w.hoop_moment),
            shear: sum(|w| w.shear),
        }
    }
}

/// Pressure at a depth, Pa: just below it where it jumps, and zero in a gap or past the end.
pub fn pressure_at(pressure: &Distribution, depth: Real) -> Real {
    let segments = pressure.segments();
    let last = segments.len() - 1;
    segments
        .iter()
        .enumerate()
        .find(|(i, s)| s.top <= depth && (depth < s.bottom || (*i == last && depth <= s.bottom)))
        .map_or(0.0, |(_, s)| {
            s.at_top + (s.at_bottom - s.at_top) * ((depth - s.top) / (s.bottom - s.top))
        })
}

impl Wall {
    /// Largest values of a solution of this wall, or of several together, that `at` gives by its
    /// depth. `thinnest` is the least thickness, m, and `marks` the depths where the thickness or
    /// the pressure jumps, m.
    ///
    /// It looks at eight points in every length where an edge effect decays, and then around the
    /// best one.
    ///
    /// # Errors
    /// Those of `at`, and `ENG-E-0010` for data of the wall outside their range.
    pub fn peaks(
        &self,
        thinnest: Real,
        marks: &[Real],
        at: impl Fn(Real) -> EResult<WallForces>,
    ) -> EResult<WallPeaks> {
        self.check()?;
        self.check_thickness(thinnest)?;
        let beta = math::sqrt(math::sqrt(
            self.rings(thinnest) / (4.0 * self.bending(thinnest)),
        ));
        let count = (POINTS_PER_DECAY * beta * self.height).ceil();
        let count = count.clamp(100.0, 100_000.0) as usize;
        let mut depths: Vec<Real> = (0..=count)
            .map(|i| self.height * (i as Real / count as Real))
            .collect();
        for &mark in marks {
            // Both sides of a jump.
            depths.extend([mark * (1.0 - 1e-12), mark]);
        }
        depths.retain(|d| (0.0..=self.height).contains(d));
        depths.sort_by(Real::total_cmp);
        depths.dedup();
        let values = depths.iter().map(|&d| at(d)).collect::<EResult<Vec<_>>>()?;
        let moved = values
            .iter()
            .fold(0.0_f64, |m, w| m.max(w.displacement.abs()));
        let [hoop, moment] = [
            self.young * thinnest / self.radius,
            self.bending(thinnest) * beta * beta,
        ]
        .map(|stiffness| ROUNDING * stiffness * moved);
        let find = |get: fn(&WallForces) -> Real, sign: Real, rounding: Real| {
            // With sign 0, the largest of either.
            let size = |w: &WallForces| {
                let v = get(w);
                if sign == 0.0 {
                    v.abs()
                } else {
                    sign * v
                }
            };
            let mut best = 0;
            for i in 1..values.len() {
                if size(&values[i]) > size(&values[best]) {
                    best = i;
                }
            }
            if size(&values[best]) <= rounding {
                return Ok::<_, engine_core::EngineError>(None);
            }
            let (mut depth, mut forces) = (depths[best], values[best]);
            // Golden section between the neighbors.
            let mut low = depths[best.saturating_sub(1)];
            let mut high = depths[(best + 1).min(depths.len() - 1)];
            const GOLDEN: Real = 0.618_033_988_749_894_9;
            for _ in 0..30 {
                let (a, b) = (high - GOLDEN * (high - low), low + GOLDEN * (high - low));
                let (at_a, at_b) = (at(a)?, at(b)?);
                let (better, forces_there) = if size(&at_a) > size(&at_b) {
                    high = b;
                    (a, at_a)
                } else {
                    low = a;
                    (b, at_b)
                };
                if size(&forces_there) > size(&forces) {
                    (depth, forces) = (better, forces_there);
                }
            }
            Ok(Some(Peak {
                value: get(&forces),
                depth,
            }))
        };
        Ok(WallPeaks {
            displacement: find(|w| w.displacement, 0.0, 0.0)?,
            hoop_tension: find(|w| w.hoop, 1.0, hoop)?,
            hoop_compression: find(|w| w.hoop, -1.0, hoop)?,
            outer_moment: find(|w| w.moment, 1.0, moment)?,
            inner_moment: find(|w| w.moment, -1.0, moment)?,
            shear: find(|w| w.shear, 0.0, moment * beta)?,
        })
    }
}
