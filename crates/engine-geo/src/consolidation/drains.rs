//! Vertical drains by the theory of Barron (1948) with equal strains, as Hansbo (1979, 1981)
//! gives it with smear and the resistance of the drain.
use super::{finite, invalid, positive, Drainage};
use crate::{GeoResult, Real};
use engine_core::math;

/// Drains from the surface down, all alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VerticalDrains {
    /// Diameter of the soil that goes to each drain, m; see [`Pattern::influence`].
    pub influence_m: Real,
    /// Diameter of the drain, m; see [`band_diameter`].
    pub diameter_m: Real,
    /// Depth of their tips, m, at a node of the mesh.
    pub depth_m: Real,
    /// Soil disturbed as they went in.
    pub smear: Option<Smear>,
    /// Water that a drain carries under a unit gradient, `qw`, m³/s; `None` is without limit.
    pub discharge_m3_s: Option<Real>,
}

/// Soil disturbed around a drain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Smear {
    /// Its diameter, m.
    pub diameter_m: Real,
    /// `kh/ks`, conductivity of the soil over that of the disturbed one.
    pub permeability_ratio: Real,
}

/// Plan of the drains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Equilateral triangles.
    Triangle,
    /// Squares.
    Square,
}

impl Pattern {
    /// Diameter of the circle with the area of each drain: `s·√(2√3/π)` or `s·√(4/π)`, the 1.05
    /// and 1.13 of the manuals.
    pub fn influence(self, spacing_m: Real) -> Real {
        let area = match self {
            Self::Triangle => math::sqrt(3.0) / 2.0,
            Self::Square => 1.0,
        };
        2.0 * spacing_m * math::sqrt(area / std::f64::consts::PI)
    }
}

/// Diameter of the circle taken for a band of `width` by `thickness`, m: `(a + b)/2`.
pub fn band_diameter(width_m: Real, thickness_m: Real) -> Real {
    (width_m + thickness_m) / 2.0
}

/// Parts of the divisor `F` of the radial flow, `du/dt = −8·ch·u/(D²·F)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrainFactor {
    /// Of the spacing: `n²/(n² − 1)·ln n − (3n² − 1)/(4n²)`, `n = D/dw`.
    pub spacing: Real,
    /// Of the smear: `(kh/ks − 1)·ln(ds/dw)`.
    pub smear: Real,
    /// Of the drain: `π·z·(2L − z)·kh/qw`.
    pub well: Real,
}

impl DrainFactor {
    /// Their sum.
    pub fn total(&self) -> Real {
        self.spacing + self.smear + self.well
    }
}

impl VerticalDrains {
    /// Checks them, and for how long the water runs inside from each end.
    pub(super) fn check(&self, bottom: Real, drainage: Drainage) -> GeoResult<()> {
        positive(self.diameter_m, "drain diameter (m)")?;
        positive(self.influence_m, "diameter of influence (m)")?;
        positive(self.depth_m, "depth of the drains (m)")?;
        if self.influence_m <= self.diameter_m {
            return Err(invalid(
                "The drains are closer than their own diameter; check spacing and diameter.",
            ));
        }
        if self.depth_m > bottom * (1.0 + 1e-12) {
            return Err(invalid("The drains go deeper than the layers."));
        }
        if drainage == Drainage::Bottom && self.depth_m < bottom * (1.0 - 1e-12) {
            return Err(invalid(
                "With drainage only at the bottom, drains that do not reach it have no outlet; use top or double drainage, or deeper drains.",
            ));
        }
        if let Some(smear) = self.smear {
            finite(smear.diameter_m, "smear diameter (m)")?;
            finite(smear.permeability_ratio, "smear permeability ratio")?;
            if smear.diameter_m < self.diameter_m || smear.diameter_m > self.influence_m {
                return Err(invalid(
                    "The smear diameter must be between those of the drain and of its influence.",
                ));
            }
            if smear.permeability_ratio < 1.0 {
                return Err(invalid(
                    "The smear permeability ratio is that of the soil over the disturbed one, 1 or more.",
                ));
            }
        }
        if let Some(q) = self.discharge_m3_s {
            positive(q, "discharge capacity of the drains (m³/s)")?;
        }
        Ok(())
    }

    /// The divisor at a depth, m, for a horizontal conductivity `kh`, m/s.
    ///
    /// `both_ends`: the water leaves also through the tip, so it runs half of the length at most.
    pub fn factor(&self, depth_m: Real, kh_m_s: Real, from: DrainEnds) -> DrainFactor {
        let n2 = (self.influence_m / self.diameter_m) * (self.influence_m / self.diameter_m);
        let spacing = n2 / (n2 - 1.0) * 0.5 * math::ln(n2) - (3.0 * n2 - 1.0) / (4.0 * n2);
        let smear = self.smear.map_or(0.0, |s| {
            (s.permeability_ratio - 1.0) * math::ln(s.diameter_m / self.diameter_m)
        });
        let (z, length) = match from {
            DrainEnds::Top => (depth_m, self.depth_m),
            DrainEnds::Bottom => (self.depth_m - depth_m, self.depth_m),
            DrainEnds::Both => (depth_m.min(self.depth_m - depth_m), self.depth_m / 2.0),
        };
        let well = self.discharge_m3_s.map_or(0.0, |q| {
            std::f64::consts::PI * z * (2.0 * length - z) * kh_m_s / q
        });
        DrainFactor {
            spacing,
            smear,
            well,
        }
    }

    /// Where the water leaves the drains.
    pub(super) fn ends(&self, bottom: Real, drainage: Drainage) -> DrainEnds {
        match drainage {
            Drainage::Bottom => DrainEnds::Bottom,
            Drainage::Double if self.depth_m >= bottom * (1.0 - 1e-12) => DrainEnds::Both,
            _ => DrainEnds::Top,
        }
    }
}

/// Ends through which the water leaves a drain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrainEnds {
    /// The surface.
    Top,
    /// The tip, over a layer that drains.
    Bottom,
    /// Both.
    Both,
}
