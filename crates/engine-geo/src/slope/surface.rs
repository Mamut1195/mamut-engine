//! Slip surfaces: an arc of circle or a polyline.
use super::{finite, invalid, positive, Point};
use engine_core::math;
use engine_core::{EResult, Real};

/// Nodes and weights of Gauss-Legendre with five points on `[-1, 1]`.
const GAUSS: [[Real; 2]; 5] = [
    [-0.906_179_845_938_664, 0.236_926_885_056_189_08],
    [-0.538_469_310_105_683_1, 0.478_628_670_499_366_47],
    [0.0, 0.568_888_888_888_888_9],
    [0.538_469_310_105_683_1, 0.478_628_670_499_366_47],
    [0.906_179_845_938_664, 0.236_926_885_056_189_08],
];

/// Surface where the ground slides. Only its part below the ground counts, and if that is in
/// several pieces, the one with the largest area.
#[derive(Clone, Debug, PartialEq)]
pub struct SlipSurface {
    pieces: Vec<Piece>,
    axis: Option<Point>,
}

/// Part of a slip surface, always with one `y` for each `x`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Piece {
    /// Lower half of a circle.
    Arc { center: Point, radius: Real },
    /// Segment between two points, from left to right.
    Segment { from: Point, to: Point },
}

/// Point of integration along the base: position, and the shares of width and of length.
#[derive(Clone, Copy, Debug)]
pub(super) struct Node {
    pub x: Real,
    pub y: Real,
    pub dx: Real,
    pub ds: Real,
}

impl SlipSurface {
    /// Lower half of a circle, which must come out of the ground below its center.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a radius that is not
    /// positive.
    pub fn circle(center: Point, radius: Real) -> EResult<Self> {
        finite(center[0], "x of the center (m)")?;
        finite(center[1], "y of the center (m)")?;
        positive(radius, "radius of the slip circle (m)")?;
        Ok(Self {
            pieces: vec![Piece::Arc { center, radius }],
            axis: Some(center),
        })
    }

    /// Circle through two points of the ground, the ends of the slip surface. The arc makes the
    /// angle `opening` with the chord at each end, rad: near zero it is almost the chord.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for points on a vertical
    /// line, or an angle that is not positive or makes the arc steeper than vertical at its
    /// upper end, which is the inclination of the chord plus `opening`.
    pub fn circle_through(ends: [Point; 2], opening: Real) -> EResult<Self> {
        let [mut p, mut q] = ends;
        for v in p.into_iter().chain(q) {
            finite(v, "coordinate of an end of the slip surface (m)")?;
        }
        if p[0] > q[0] {
            (p, q) = (q, p);
        }
        let d = [q[0] - p[0], q[1] - p[1]];
        let steepest = math::atan2(d[0], d[1].abs());
        if positive(opening, "opening of the arc (rad)")? > steepest || d[0] <= 0.0 {
            return Err(invalid(format!(
                "with these ends the opening of the arc must not exceed {steepest} rad."
            )));
        }
        // The center is above the middle of the chord, at half the chord over tan(opening).
        let rise = 0.5 / math::tan(opening);
        let center = [
            0.5 * (p[0] + q[0]) - d[1] * rise,
            0.5 * (p[1] + q[1]) + d[0] * rise,
        ];
        let radius = 0.5 * math::hypot(d[0], d[1]) / math::sin(opening);
        Self::circle(center, radius)
    }

    /// Polyline from the ground to the ground, with points in order of `x`, in either sense.
    /// Its ends may stick out of the ground.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for less than two points or
    /// points without order.
    pub fn polyline(mut points: Vec<Point>) -> EResult<Self> {
        for p in &points {
            finite(p[0], "x of the slip surface (m)")?;
            finite(p[1], "y of the slip surface (m)")?;
        }
        if let (Some(first), Some(last)) = (points.first(), points.last()) {
            if first[0] > last[0] {
                points.reverse();
            }
        }
        if points.len() < 2 || points.windows(2).any(|p| p[1][0] <= p[0][0]) {
            return Err(invalid(
                "give at least two points of the slip surface, in order of x and without \
                 vertical parts.",
            ));
        }
        Ok(Self {
            pieces: points
                .windows(2)
                .map(|p| Piece::Segment {
                    from: p[0],
                    to: p[1],
                })
                .collect(),
            axis: None,
        })
    }

    /// Same surface with another axis for the methods that only balance moments,
    /// [`Body::fellenius`](super::Body::fellenius) and [`Body::bishop`](super::Body::bishop).
    /// A polyline has none until it is given here, and their result depends on it.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn with_axis(mut self, axis: Point) -> EResult<Self> {
        finite(axis[0], "x of the axis (m)")?;
        finite(axis[1], "y of the axis (m)")?;
        self.axis = Some(axis);
        Ok(self)
    }

    /// Center and radius, if it is a circle.
    pub fn as_circle(&self) -> Option<(Point, Real)> {
        match self.pieces[0] {
            Piece::Arc { center, radius } => Some((center, radius)),
            Piece::Segment { .. } => None,
        }
    }

    /// Points from left to right, if it is a polyline.
    pub fn as_polyline(&self) -> Option<Vec<Point>> {
        let mut points = Vec::with_capacity(self.pieces.len() + 1);
        for piece in &self.pieces {
            let Piece::Segment { from, to } = *piece else {
                return None;
            };
            if points.is_empty() {
                points.push(from);
            }
            points.push(to);
        }
        Some(points)
    }

    pub(super) fn axis(&self) -> Option<Point> {
        self.axis
    }

    pub(super) fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// Side limits.
    pub(super) fn range(&self) -> [Real; 2] {
        [
            self.pieces[0].range()[0],
            self.pieces[self.pieces.len() - 1].range()[1],
        ]
    }

    /// Piece at `x`, the right one at a vertex.
    pub(super) fn piece(&self, x: Real) -> &Piece {
        let i = self.pieces.partition_point(|p| p.range()[0] <= x);
        &self.pieces[i.max(1) - 1]
    }

    /// Where it crosses the line that passes through `through` with slope `slope`, for `x` in
    /// `[left, right]`, in order.
    pub(super) fn crossings(
        &self,
        through: Point,
        slope: Real,
        left: Real,
        right: Real,
        found: &mut Vec<Real>,
    ) {
        let start = found.len();
        for piece in &self.pieces {
            let [from, to] = piece.range();
            let (low, high) = (from.max(left), to.min(right));
            if low <= high {
                let roots = piece.crossings(through, slope);
                found.extend(
                    roots
                        .into_iter()
                        .flatten()
                        .filter(|x| *x > low && *x < high),
                );
            }
        }
        found[start..].sort_by(Real::total_cmp);
    }
}

impl Piece {
    pub fn range(&self) -> [Real; 2] {
        match *self {
            Self::Arc { center, radius } => [center[0] - radius, center[0] + radius],
            Self::Segment { from, to } => [from[0], to[0]],
        }
    }

    pub fn y(&self, x: Real) -> Real {
        match *self {
            Self::Arc { center, radius } => {
                let u = x - center[0];
                center[1] - math::sqrt(((radius - u) * (radius + u)).max(0.0))
            }
            Self::Segment { from, to } => {
                from[1] + (to[1] - from[1]) * ((x - from[0]) / (to[0] - from[0]))
            }
        }
    }

    /// Angle of the radius from the vertical, which is the inclination of the tangent.
    fn angle(center: Point, radius: Real, x: Real) -> Real {
        math::asin(((x - center[0]) / radius).clamp(-1.0, 1.0))
    }

    fn crossings(&self, through: Point, slope: Real) -> [Option<Real>; 2] {
        match *self {
            Self::Arc { center, radius } => {
                // (1 + m²)·u² + 2·e·m·u + e² − R² = 0, from the center.
                let e = through[1] + slope * (center[0] - through[0]) - center[1];
                let a = 1.0 + slope * slope;
                let root = a * radius * radius - e * e;
                if root < 0.0 {
                    return [None, None];
                }
                let root = math::sqrt(root);
                [-1.0, 1.0].map(|sign| {
                    let u = (sign * root - e * slope) / a;
                    (e + slope * u <= 0.0).then_some(center[0] + u)
                })
            }
            Self::Segment { from, to } => {
                let own = (to[1] - from[1]) / (to[0] - from[0]);
                let gap = through[1] + slope * (from[0] - through[0]) - from[1];
                [(own != slope).then(|| from[0] + gap / (own - slope)), None]
            }
        }
    }

    /// Length between two `x`.
    pub fn length(&self, from: Real, to: Real) -> Real {
        match *self {
            Self::Arc { center, radius } => {
                radius * (Self::angle(center, radius, to) - Self::angle(center, radius, from))
            }
            Self::Segment { .. } => math::hypot(to - from, self.y(to) - self.y(from)),
        }
    }

    /// Splits `[from, to]` into `n` parts of the same length and returns the inner points.
    pub fn split(&self, from: Real, to: Real, n: usize) -> impl Iterator<Item = Real> {
        let (piece, count) = (*self, n as Real);
        (1..n).map(move |i| {
            let t = i as Real / count;
            match piece {
                Self::Arc { center, radius } => {
                    let a = Self::angle(center, radius, from);
                    let b = Self::angle(center, radius, to);
                    center[0] + radius * math::sin(a + (b - a) * t)
                }
                Self::Segment { .. } => from + (to - from) * t,
            }
        })
    }

    /// Middle point by length, its tangent `[cos, sin]` toward +x, and the integration points.
    pub fn nodes(&self, from: Real, to: Real) -> (Point, [Real; 2], [Node; 5]) {
        match *self {
            Self::Arc { center, radius } => {
                let a = Self::angle(center, radius, from);
                let b = Self::angle(center, radius, to);
                let (middle, half) = (0.5 * (a + b), 0.5 * (b - a));
                let at = |angle: Real| {
                    let (sin, cos) = math::sin_cos(angle);
                    (
                        [center[0] + radius * sin, center[1] - radius * cos],
                        [cos, sin],
                    )
                };
                let nodes = GAUSS.map(|[t, w]| {
                    let ([x, y], [cos, _]) = at(middle + half * t);
                    let ds = radius * half * w;
                    Node {
                        x,
                        y,
                        dx: ds * cos,
                        ds,
                    }
                });
                let (point, tangent) = at(middle);
                (point, tangent, nodes)
            }
            Self::Segment { .. } => {
                let (middle, half) = (0.5 * (from + to), 0.5 * (to - from));
                let length = self.length(from, to);
                let nodes = GAUSS.map(|[t, w]| {
                    let x = middle + half * t;
                    Node {
                        x,
                        y: self.y(x),
                        dx: half * w,
                        ds: 0.5 * length * w,
                    }
                });
                let tangent = [(to - from) / length, (self.y(to) - self.y(from)) / length];
                ([middle, self.y(middle)], tangent, nodes)
            }
        }
    }
}
