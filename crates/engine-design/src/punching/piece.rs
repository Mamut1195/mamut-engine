//! Straight and circular pieces of a perimeter, and the exact integrals along them.
use super::Point;
use engine_core::math;
use engine_core::Real;

const PI: Real = std::f64::consts::PI;
const TAU: Real = std::f64::consts::TAU;

/// Straight or circular piece of a perimeter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    /// Straight segment.
    Line {
        /// First end, m.
        start: Point,
        /// Last end, m.
        end: Point,
    },
    /// Circular arc that turns counterclockwise.
    Arc {
        /// Center, m.
        center: Point,
        /// Radius, m.
        radius: Real,
        /// Angle of the first end from x toward y, rad.
        start: Real,
        /// Angle it turns, positive, rad.
        sweep: Real,
    },
}

/// Straight line `from + s·direction` for `s` from 0 to `reach`, which may be infinite.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cut {
    pub from: Point,
    pub direction: Point,
    pub reach: Real,
}

pub(super) fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

pub(super) fn dot(a: Point, b: Point) -> Real {
    a[0] * b[0] + a[1] * b[1]
}

pub(super) fn cross(a: Point, b: Point) -> Real {
    a[0] * b[1] - a[1] * b[0]
}

impl Piece {
    /// Length, m.
    #[must_use]
    pub fn length(&self) -> Real {
        match *self {
            Self::Line { start, end } => math::hypot(end[0] - start[0], end[1] - start[1]),
            Self::Arc { radius, sweep, .. } => radius * sweep,
        }
    }

    /// Point at a fraction `t` of the piece, from 0 at its start to 1 at its end.
    #[must_use]
    pub fn point(&self, t: Real) -> Point {
        match *self {
            Self::Line { start, end } => [
                start[0] + t * (end[0] - start[0]),
                start[1] + t * (end[1] - start[1]),
            ],
            Self::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let (s, c) = math::sin_cos(start + t * sweep);
                [center[0] + radius * c, center[1] + radius * s]
            }
        }
    }

    /// The piece between two fractions.
    pub(super) fn part(&self, from: Real, to: Real) -> Self {
        match *self {
            Self::Line { .. } => Self::Line {
                start: self.point(from),
                end: self.point(to),
            },
            Self::Arc {
                center,
                radius,
                start,
                sweep,
            } => Self::Arc {
                center,
                radius,
                start: start + from * sweep,
                sweep: (to - from) * sweep,
            },
        }
    }

    /// Outward normal at `t`, for a perimeter that runs counterclockwise around its column.
    pub(super) fn normal(&self, t: Real) -> Point {
        match *self {
            Self::Line { start, end } => {
                let length = self.length();
                [(end[1] - start[1]) / length, -(end[0] - start[0]) / length]
            }
            Self::Arc { start, sweep, .. } => {
                let (s, c) = math::sin_cos(start + t * sweep);
                [c, s]
            }
        }
    }

    /// Fraction at which an arc points at `angle`, if it gets there.
    fn at_angle(&self, angle: Real) -> Option<Real> {
        let Self::Arc { start, sweep, .. } = *self else {
            return None;
        };
        let turn = (angle - start).rem_euclid(TAU);
        (turn <= sweep).then_some(turn / sweep)
    }

    /// Fractions where an arc's normal is perpendicular to `n`.
    pub(super) fn turns(&self, n: Point) -> Vec<Real> {
        let angle = math::atan2(n[1], n[0]);
        [angle + PI / 2.0, angle - PI / 2.0]
            .into_iter()
            .filter_map(|a| self.at_angle(a))
            .collect()
    }

    /// Fractions, strictly between the ends, where the piece crosses a cut.
    pub(super) fn crossings(&self, cut: &Cut) -> Vec<Real> {
        let Cut {
            from,
            direction,
            reach,
        } = *cut;
        let within = |s: Real| s >= -1e-12 && s <= reach + 1e-12;
        let mut found = Vec::new();
        match *self {
            Self::Line { start, end } => {
                let e = sub(end, start);
                let w = sub(from, start);
                let denominator = cross(e, direction);
                let lengths = math::sqrt(dot(e, e) * dot(direction, direction));
                if denominator.abs() > 1e-12 * lengths {
                    if within(cross(w, e) / denominator) {
                        found.push(cross(w, direction) / denominator);
                    }
                } else if cross(w, e).abs() <= 1e-9 * dot(e, e) {
                    // Along the same line: cut where the cut ends.
                    found.push(dot(w, e) / dot(e, e));
                    if reach.is_finite() {
                        let far = [
                            from[0] + reach * direction[0],
                            from[1] + reach * direction[1],
                        ];
                        found.push(dot(sub(far, start), e) / dot(e, e));
                    }
                }
            }
            Self::Arc { center, radius, .. } => {
                let f = sub(from, center);
                let a = dot(direction, direction);
                let b = 2.0 * dot(direction, f);
                let c = dot(f, f) - radius * radius;
                let discriminant = b * b - 4.0 * a * c;
                if discriminant >= 0.0 {
                    let root = math::sqrt(discriminant);
                    for s in [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)] {
                        if within(s) {
                            let x = f[0] + s * direction[0];
                            let y = f[1] + s * direction[1];
                            found.extend(self.at_angle(math::atan2(y, x)));
                        }
                    }
                }
            }
        }
        found.retain(|&t| t > 0.0 && t < 1.0);
        found
    }

    /// Integrals along the piece of 1, x, y, x², y² and xy, with x and y measured from
    /// `origin`, m to m³.
    pub(super) fn integrals(&self, origin: Point) -> [Real; 6] {
        match *self {
            Self::Line { start, end } => {
                let [x0, y0] = sub(start, origin);
                let [x1, y1] = sub(end, origin);
                let l = self.length();
                [
                    l,
                    l * (x0 + x1) / 2.0,
                    l * (y0 + y1) / 2.0,
                    l * (x0 * x0 + x0 * x1 + x1 * x1) / 3.0,
                    l * (y0 * y0 + y0 * y1 + y1 * y1) / 3.0,
                    l * (2.0 * x0 * y0 + x0 * y1 + x1 * y0 + 2.0 * x1 * y1) / 6.0,
                ]
            }
            Self::Arc {
                center,
                radius: r,
                start,
                sweep,
            } => {
                let [cx, cy] = sub(center, origin);
                let (s0, c0) = math::sin_cos(start);
                let (s1, c1) = math::sin_cos(start + sweep);
                let (ds, dc) = (s1 - s0, c1 - c0);
                // Integrals of cos², sin² and sin·cos over the sweep.
                let half = (s1 * c1 - s0 * c0) / 2.0;
                let cc = sweep / 2.0 + half;
                let ss = sweep / 2.0 - half;
                let sc = (s1 * s1 - s0 * s0) / 2.0;
                [
                    r * sweep,
                    r * (cx * sweep + r * ds),
                    r * (cy * sweep - r * dc),
                    r * (cx * cx * sweep + 2.0 * cx * r * ds + r * r * cc),
                    r * (cy * cy * sweep - 2.0 * cy * r * dc + r * r * ss),
                    r * (cx * cy * sweep - cx * r * dc + cy * r * ds + r * r * sc),
                ]
            }
        }
    }

    /// Points where a linear field `g·p` can be largest or least on the piece: the ends, and
    /// where an arc faces `g` or `−g`.
    pub(super) fn candidates(&self, g: Point) -> Vec<Point> {
        let mut points = vec![self.point(0.0), self.point(1.0)];
        if g != [0.0, 0.0] {
            let angle = math::atan2(g[1], g[0]);
            for a in [angle, angle + PI] {
                points.extend(self.at_angle(a).map(|t| self.point(t)));
            }
        }
        points
    }
}
