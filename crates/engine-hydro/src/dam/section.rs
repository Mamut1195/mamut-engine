//! Profile of the dam and the part of it above a cut.
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_geo::footing::{Plan, Point};

/// Rounding allowed at a cut, over the size of the profile.
const TOLERANCE: Real = 1e-9;

/// Gravity dam: a profile of any polygonal shape, with galleries if it has them.
#[derive(Clone, Debug, PartialEq)]
pub struct Dam {
    /// Counterclockwise.
    profile: Vec<Point>,
    galleries: Vec<Plan>,
    unit_weight: Real,
    size: Real,
}

/// Straight line that cuts the dam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// A point of the line, m.
    pub point: Point,
    /// Its slope `dy/dx`; negative when it goes down toward downstream.
    pub slope: Real,
}

impl Cut {
    /// Horizontal cut at a level, m.
    pub const fn level(y: Real) -> Self {
        Self {
            point: [0.0, y],
            slope: 0.0,
        }
    }

    /// Height above the line, measured along y.
    fn above(&self, p: Point) -> Real {
        p[1] - self.point[1] - self.slope * (p[0] - self.point[0])
    }
}

/// A cut of a [`Dam`] with what is above it.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// Upstream end, m.
    pub upstream: Point,
    /// Downstream end, m.
    pub downstream: Point,
    /// Faces from the section up to the crest.
    pub(super) upstream_face: Vec<Point>,
    pub(super) downstream_face: Vec<Point>,
    /// Weight of the concrete above, N/m, and where it acts.
    pub(super) weight: Real,
    pub(super) centroid: Point,
}

impl Dam {
    /// A dam from the vertices of its profile and of each gallery, in m and in either
    /// orientation, and the unit weight of the concrete, N/m³.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for polygons that cross
    /// themselves or have no area, a gallery with a vertex outside the profile, or a unit weight
    /// that is not positive.
    pub fn new(
        profile: Vec<Point>,
        galleries: Vec<Vec<Point>>,
        unit_weight: Real,
    ) -> EResult<Self> {
        positive(unit_weight, "unit weight of the concrete (N/m³)")?;
        let outline = Plan::polygon(profile)?;
        let galleries = galleries
            .into_iter()
            .map(Plan::polygon)
            .collect::<EResult<Vec<_>>>()?;
        let profile = outline.vertices().to_vec();
        for gallery in &galleries {
            if gallery.vertices().iter().any(|&p| !inside(&profile, p)) {
                return Err(invalid(
                    "Dam: every vertex of a gallery must be inside the profile.",
                ));
            }
        }
        Ok(Self {
            size: math::sqrt(outline.area()),
            profile,
            galleries,
            unit_weight,
        })
    }

    /// The part of the dam above a cut. Where the cut runs along a berm, the section is that of
    /// the part that goes on up.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a cut that misses the
    /// dam, meets its outline more than twice, or goes through a gallery: the stresses of a
    /// section in two pieces are not those of a beam, so take it above or below.
    pub fn section(&self, cut: Cut) -> EResult<Section> {
        finite(cut.point[0], "x of the cut (m)")?;
        finite(cut.point[1], "y of the cut (m)")?;
        finite(cut.slope, "slope of the cut")?;
        let tolerance = TOLERANCE * self.size;
        let n = self.profile.len();
        let height = |i: usize| cut.above(self.profile[i % n]);
        let is_above = |i: usize| height(i) > tolerance;
        let starts: Vec<usize> = (0..n)
            .filter(|&i| !is_above(i) && is_above(i + 1))
            .collect();
        let [start] = starts[..] else {
            return Err(invalid(if starts.is_empty() {
                "Dam: the cut must pass through the profile, with concrete above and below or at \
                 its base."
            } else {
                "Dam: the cut meets the outline more than twice; move it or change its slope."
            }));
        };
        let crossing = |out: usize, within: usize| -> Point {
            let (p, q) = (self.profile[out % n], self.profile[within % n]);
            let (a, b) = (height(out), height(within));
            if a.abs() <= tolerance {
                return p;
            }
            let t = a / (a - b);
            [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]
        };
        // Counterclockwise, the outline goes up the downstream face and down the upstream one.
        let downstream = crossing(start, start + 1);
        let mut outline = vec![downstream];
        let mut i = start + 1;
        while is_above(i) {
            outline.push(self.profile[i % n]);
            i += 1;
        }
        let upstream = crossing(i, i - 1);
        outline.push(upstream);
        if downstream[0] - upstream[0] <= tolerance {
            return Err(invalid(
                "Dam: the section has no width; x must go downstream.",
            ));
        }
        let crest = outline.iter().fold(Real::NEG_INFINITY, |m, p| m.max(p[1]));
        let last = |face: &mut dyn Iterator<Item = &Point>| -> Vec<Point> {
            let mut kept = Vec::new();
            for &p in face {
                kept.push(p);
                if p[1] >= crest {
                    break;
                }
            }
            kept
        };
        let downstream_face = last(&mut outline.iter());
        let upstream_face = last(&mut outline.iter().rev());

        let body = Plan::polygon(outline)?;
        let (mut area, c) = (body.area(), body.centroid());
        let (mut x, mut y) = (area * c[0], area * c[1]);
        for gallery in &self.galleries {
            let heights = gallery.vertices().iter().map(|&p| cut.above(p));
            let low = heights.clone().fold(Real::INFINITY, Real::min);
            let high = heights.fold(Real::NEG_INFINITY, Real::max);
            if low >= -tolerance {
                let c = gallery.centroid();
                area -= gallery.area();
                x -= gallery.area() * c[0];
                y -= gallery.area() * c[1];
            } else if high > tolerance {
                return Err(invalid(
                    "Dam: the cut goes through a gallery; take the section above or below it.",
                ));
            }
        }
        if area <= 0.0 {
            return Err(invalid(
                "Dam: the galleries leave no concrete above the cut; check that they do not overlap.",
            ));
        }
        Ok(Section {
            upstream,
            downstream,
            upstream_face,
            downstream_face,
            weight: finite(area * self.unit_weight, "weight above the cut (N/m)")?,
            centroid: [x / area, y / area],
        })
    }
}

/// Face of the dam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// That of the reservoir.
    Upstream,
    /// The other one.
    Downstream,
}

impl Section {
    /// Length from face to face, m.
    pub fn length(&self) -> Real {
        math::hypot(
            self.downstream[0] - self.upstream[0],
            self.downstream[1] - self.upstream[1],
        )
    }

    /// Unit vector from the upstream end to the downstream one.
    pub(super) fn along(&self) -> Point {
        let l = self.length();
        [
            (self.downstream[0] - self.upstream[0]) / l,
            (self.downstream[1] - self.upstream[1]) / l,
        ]
    }

    /// Point at a fraction of the length from the upstream end.
    pub(super) fn point(&self, s: Real) -> Point {
        [
            self.upstream[0] + s * (self.downstream[0] - self.upstream[0]),
            self.upstream[1] + s * (self.downstream[1] - self.upstream[1]),
        ]
    }
}

/// Whether a point is inside a polygon, by the crossings of a ray.
fn inside(polygon: &[Point], p: Point) -> bool {
    let n = polygon.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            odd = !odd;
        }
    }
    odd
}
