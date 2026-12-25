//! Soils and the polygons they fill.
use super::{finite, friction_angle, invalid, not_negative, positive, Point};
use engine_core::{EResult, Real};

/// Relative size, to that of the section, below which two points are the same.
const TOLERANCE: Real = 1e-9;

/// Shear strength on the slip surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Strength {
    /// `c + σ'·tan φ`, with the pore pressure of the soil.
    MohrCoulomb {
        /// Cohesion, Pa, not negative.
        cohesion: Real,
        /// Friction angle, rad, in `[0, π/2)`.
        friction_angle: Real,
    },
    /// Undrained strength `strength + gradient·depth` in total stresses, without friction.
    Undrained {
        /// Strength at zero depth, Pa, not negative.
        strength: Real,
        /// Increase per metre of depth, Pa/m; negative in a crust that weakens downward.
        gradient: Real,
        /// Where the depth is measured from.
        from: DepthFrom,
    },
}

/// Origin of the depth of an undrained strength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DepthFrom {
    /// The surface of the ground above each point.
    Surface,
    /// The top of the region that holds the point, above it.
    RegionTop,
    /// A fixed level `y`, m. The strength must not become negative above it.
    Level(Real),
}

/// Pore pressure in a soil. It only matters with friction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PorePressure {
    /// That of [`Slope::water`](super::Slope::water), or none without water.
    Water,
    /// `ru` times the vertical stress of the weight of the soil above, without surcharges, not
    /// negative. The water table then only sets the weights.
    Ratio(Real),
    /// None, whatever the water table says.
    None,
}

/// A soil with its weights, strength and pore pressure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Soil {
    /// Total unit weight above the water table, N/m³.
    pub unit_weight: Real,
    /// Total unit weight below the water table, N/m³, water included.
    pub saturated_unit_weight: Real,
    /// Shear strength.
    pub strength: Strength,
    /// Pore pressure.
    pub pore_pressure: PorePressure,
}

impl Soil {
    /// Soil with the same unit weight above and below the water table, whose pore pressure is
    /// that of the water.
    pub const fn new(unit_weight: Real, strength: Strength) -> Self {
        Self {
            unit_weight,
            saturated_unit_weight: unit_weight,
            strength,
            pore_pressure: PorePressure::Water,
        }
    }

    fn check(&self) -> EResult<()> {
        positive(self.unit_weight, "unit weight (N/m³)")?;
        positive(self.saturated_unit_weight, "saturated unit weight (N/m³)")?;
        if let PorePressure::Ratio(ratio) = self.pore_pressure {
            not_negative(ratio, "pore pressure ratio")?;
        }
        match self.strength {
            Strength::MohrCoulomb {
                cohesion,
                friction_angle: angle,
            } => {
                not_negative(cohesion, "cohesion (Pa)")?;
                friction_angle(angle)?;
            }
            Strength::Undrained {
                strength,
                gradient,
                from,
            } => {
                not_negative(strength, "undrained strength (Pa)")?;
                finite(gradient, "gradient of the undrained strength (Pa/m)")?;
                if let DepthFrom::Level(y) = from {
                    finite(y, "level of the undrained strength (m)")?;
                }
            }
        }
        Ok(())
    }
}

/// Part of the section filled by one soil.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    /// Corners of a simple polygon, convex or concave, in either sense.
    pub outline: Vec<Point>,
    /// What fills it.
    pub soil: Soil,
}

/// Straight line over the width of a [`Column`], by its values at both sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Line {
    pub at_left: Real,
    pub at_right: Real,
}

/// Part of a region inside a column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stratum {
    pub region: usize,
    pub bottom: Line,
    pub top: Line,
}

/// Vertical strip of the section between consecutive corners: there all the edges are lines
/// that do not cross.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Column {
    pub left: Real,
    pub right: Real,
    /// From the bottom to the surface.
    pub strata: Vec<Stratum>,
}

impl Column {
    pub fn at(&self, line: Line, x: Real) -> Real {
        let t = (x - self.left) / (self.right - self.left);
        line.at_left + (line.at_right - line.at_left) * t
    }

    pub fn slope(&self, line: Line) -> Real {
        (line.at_right - line.at_left) / (self.right - self.left)
    }

    pub fn surface(&self) -> Line {
        self.strata[self.strata.len() - 1].top
    }

    pub fn floor(&self) -> Line {
        self.strata[0].bottom
    }
}

/// Section of the ground: polygons that fill it from side to side without holes or overlaps.
///
/// The surface is the upper edge of the polygons; it may have vertical faces. The ground ends at
/// the lower edge: a slip surface cannot go below it, so end the polygons at the bedrock.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    regions: Vec<Region>,
    columns: Vec<Column>,
    size: Real,
}

impl Ground {
    /// Checks the polygons and how they fit.
    ///
    /// Two regions that touch may have different corners on their common edge.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for no regions, polygons
    /// with less than three corners or that cross themselves, regions that overlap or leave a
    /// hole, or soils with weights that are not positive or strengths out of range.
    pub fn new(regions: Vec<Region>) -> EResult<Self> {
        let mut xs = Vec::new();
        let (mut low, mut high) = (Real::INFINITY, Real::NEG_INFINITY);
        for region in &regions {
            region.soil.check()?;
            if region.outline.len() < 3 {
                return Err(invalid("the outline of a region needs three corners."));
            }
            for p in &region.outline {
                xs.push(finite(p[0], "x of a corner (m)")?);
                low = low.min(finite(p[1], "y of a corner (m)")?);
                high = high.max(p[1]);
            }
        }
        xs.sort_by(Real::total_cmp);
        let (Some(first), Some(last)) = (xs.first(), xs.last()) else {
            return Err(invalid("give at least one region of soil."));
        };
        let size = finite((last - first).max(high - low), "size of the section (m)")?;
        let tolerance = TOLERANCE * size;
        xs.dedup_by(|b, a| *b - *a <= tolerance);
        if xs.len() < 2 {
            return Err(invalid("the regions have no width."));
        }
        let columns = xs
            .windows(2)
            .map(|x| column(&regions, x[0], x[1], tolerance))
            .collect::<EResult<_>>()?;
        Ok(Self {
            regions,
            columns,
            size,
        })
    }

    /// The regions, as they were given.
    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    pub(super) fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// Length below which two points are the same, m.
    pub(super) fn tolerance(&self) -> Real {
        TOLERANCE * self.size
    }

    /// Side limits, m.
    pub(super) fn range(&self) -> [Real; 2] {
        [
            self.columns[0].left,
            self.columns[self.columns.len() - 1].right,
        ]
    }

    /// Lowest and highest level of the surface at `x`, m: they differ on a vertical face.
    ///
    /// # Errors
    /// `ENG-E-0010` for an `x` outside the ground.
    pub fn surface_at(&self, x: Real) -> EResult<[Real; 2]> {
        let mut levels: Option<[Real; 2]> = None;
        for c in &self.columns {
            if x >= c.left && x <= c.right {
                let y = c.at(c.surface(), x);
                levels = Some(levels.map_or([y, y], |l| [l[0].min(y), l[1].max(y)]));
            }
        }
        levels.ok_or_else(|| {
            let [a, b] = self.range();
            invalid(format!(
                "x = {x} m is outside the ground, which goes from {a} to {b} m."
            ))
        })
    }
}

fn column(regions: &[Region], left: Real, right: Real, tolerance: Real) -> EResult<Column> {
    let mut strata = Vec::new();
    for (index, region) in regions.iter().enumerate() {
        let mut edges: Vec<Line> = Vec::new();
        let n = region.outline.len();
        for i in 0..n {
            let (mut p, mut q) = (region.outline[i], region.outline[(i + 1) % n]);
            if p[0] > q[0] {
                (p, q) = (q, p);
            }
            if p[0] < q[0] && p[0] <= left + tolerance && q[0] >= right - tolerance {
                let at = |x: Real| {
                    let t = ((x - p[0]) / (q[0] - p[0])).clamp(0.0, 1.0);
                    p[1] + (q[1] - p[1]) * t
                };
                edges.push(Line {
                    at_left: at(left),
                    at_right: at(right),
                });
            }
        }
        edges.sort_by(|a, b| (a.at_left + a.at_right).total_cmp(&(b.at_left + b.at_right)));
        if edges.len() % 2 == 1 {
            return Err(invalid(format!(
                "the outline of region {index} is not a simple polygon."
            )));
        }
        strata.extend(edges.chunks_exact(2).map(|e| Stratum {
            region: index,
            bottom: e[0],
            top: e[1],
        }));
    }
    strata.sort_by(|a: &Stratum, b| {
        (a.bottom.at_left + a.bottom.at_right).total_cmp(&(b.bottom.at_left + b.bottom.at_right))
    });
    if strata.is_empty() {
        return Err(invalid(format!(
            "there is no soil between x = {left} m and x = {right} m."
        )));
    }
    let above = |a: Line, b: Line| {
        [a.at_left - b.at_left, a.at_right - b.at_right]
            .into_iter()
            .fold((Real::INFINITY, Real::NEG_INFINITY), |(l, h), d| {
                (l.min(d), h.max(d))
            })
    };
    for s in &strata {
        if above(s.top, s.bottom).0 < -tolerance {
            return Err(invalid(format!(
                "the outline of region {} crosses itself between x = {left} m and x = {right} m.",
                s.region
            )));
        }
    }
    for pair in strata.windows(2) {
        let (low, high) = above(pair[1].bottom, pair[0].top);
        if low < -tolerance || high > tolerance {
            return Err(invalid(format!(
                "regions {} and {} {} between x = {left} m and x = {right} m; make their common \
                 edges match.",
                pair[0].region,
                pair[1].region,
                if low < -tolerance {
                    "overlap"
                } else {
                    "leave a hole"
                },
            )));
        }
    }
    Ok(Column {
        left,
        right,
        strata,
    })
}
