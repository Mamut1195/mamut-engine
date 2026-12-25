//! Strength in the plane by the instantaneous center of rotation.
//!
//! The loaded part moves as a rigid body, so the motion is a direction in the space of two
//! displacements and a rotation, scaled until one connector reaches a share of its deformation
//! limit. Each connector resists along its own displacement. The unknown is the direction of
//! motion whose resultant is parallel to the action. It always exists: resultant and motion
//! never oppose each other, because every connector takes work, so the map between both
//! directions covers the whole sphere.
use super::curve::Response;
use crate::model::{Action, Bolt, Motion, Point, Weld};
use crate::search::{across, dot, norm};
use crate::{invalid, positive, unsolved};
use engine_core::math;
use engine_core::{EResult, Real};

/// Difference between the directions of resultant and action that ends the search.
const TOLERANCE: Real = 1e-12;
/// Difference that is accepted when rounding stops the search.
const ACCEPTED: Real = 1e-8;
/// Directions of motion tried when the first search stops early.
const STARTS: usize = 400;
/// The best of them that are refined.
const REFINED: usize = 30;

/// Connectors with their curves.
#[derive(Clone, Default)]
pub struct Ultimate<'a> {
    pieces: Vec<Piece<'a>>,
}

#[derive(Clone, Copy)]
struct Piece<'a> {
    at: Point,
    /// Unit vector along a weld.
    axis: Option<Point>,
    /// Factor from the curve to a force: 1 for a bolt, throat area for a weld.
    weight: Real,
    response: &'a dyn Response,
}

/// State of a group when one connector reaches a share of its limit.
#[derive(Clone, Debug, PartialEq)]
pub struct UltimateState {
    /// Times the action that the group resists.
    pub factor: Real,
    /// Movement of the loaded part.
    pub motion: Motion,
    /// Instantaneous center, m; `None` when the group only translates.
    pub center: Option<Point>,
    /// Force on each piece, N: the bolts and the pieces of welds in the order they were
    /// added. Their sum is `factor` times the action.
    pub forces: Vec<[Real; 2]>,
    /// Deformation of each piece, m.
    pub deformations: Vec<Real>,
    /// Piece that reaches its limit first.
    pub critical: usize,
}

/// Center and size that make the three unknowns comparable.
#[derive(Clone, Copy)]
struct Frame {
    center: Point,
    size: Real,
}

struct Trial {
    /// Unit vector along `[Fx, Fy, Mz / size]`, and its length.
    direction: [Real; 3],
    length: Real,
    /// From the unit motion to the real one.
    scale: Real,
    critical: usize,
}

impl<'a> Ultimate<'a> {
    /// Group without connectors.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds bolts whose curve gives their load in N.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for bolts or a deformation limit out of range.
    pub fn with_bolts(mut self, bolts: &[Bolt], response: &'a dyn Response) -> EResult<Self> {
        positive(response.limit(0.0), "deformation limit (m)")?;
        for bolt in bolts {
            bolt.check()?;
            self.pieces.push(Piece {
                at: bolt.at,
                axis: None,
                weight: 1.0,
                response,
            });
        }
        Ok(self)
    }

    /// Adds welds whose curve gives their stress on the throat in Pa.
    ///
    /// Each weld is cut into `pieces` equal parts that work at their middle, as the published
    /// method does. The limit applies there too, so the result
    /// depends a little on their number: with 20 per weld, usually less than 1 %.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for welds or a deformation limit out of range, or no pieces.
    pub fn with_welds(
        mut self,
        welds: &[Weld],
        pieces: usize,
        response: &'a dyn Response,
    ) -> EResult<Self> {
        if pieces == 0 {
            return Err(invalid("Cut each weld into at least one piece."));
        }
        for angle in [0.0, std::f64::consts::FRAC_PI_2] {
            positive(response.limit(angle), "deformation limit (m)")?;
        }
        for weld in welds {
            weld.check()?;
            let length = weld.length();
            let axis = [0, 1].map(|i| (weld.to[i] - weld.from[i]) / length);
            for i in 0..pieces {
                self.pieces.push(Piece {
                    at: weld.at((i as Real + 0.5) / pieces as Real),
                    axis: Some(axis),
                    weight: weld.throat * length / pieces as Real,
                    response,
                });
            }
        }
        Ok(self)
    }

    /// Strength along an action in the plane: one connector is at its limit.
    ///
    /// # Errors
    /// As [`Self::at_share`].
    pub fn strength(&self, action: &Action) -> EResult<UltimateState> {
        self.at_share(action, 1.0)
    }

    /// State when the first connector reaches a `share` of its limit, from 0 to 1. Several
    /// shares give the curve of load against motion for a fixed eccentricity.
    ///
    /// With curves that fall after a peak, a share below 1 may resist more than the limit.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for an action of zero or out of the plane, a share out of
    /// range, or an empty group; `ENG-E-0007` when no motion resists the action, as a moment on
    /// one bolt.
    pub fn at_share(&self, action: &Action, share: Real) -> EResult<UltimateState> {
        action.check()?;
        if self.pieces.is_empty() {
            return Err(invalid("The group needs at least one bolt or weld."));
        }
        if positive(share, "share of the limit")? > 1.0 {
            return Err(invalid("The share of the limit goes up to 1."));
        }
        if action.force[2] != 0.0 || action.moment[0] != 0.0 || action.moment[1] != 0.0 {
            return Err(invalid(
                "The instantaneous center only takes forces in the plane; use Elastic or contact.",
            ));
        }
        let frame = self.frame();
        let centered = action.about(frame.center);
        let load = [
            centered.force[0],
            centered.force[1],
            centered.moment[2] / frame.size,
        ];
        let length = norm(load);
        if length == 0.0 {
            return Err(invalid("The action cannot be zero."));
        }
        let target = load.map(|v| v / length);
        let motion = self
            .find(target, frame, share)
            .ok_or_else(|| unsolved("No motion of this group resists the action."))?;
        self.describe(motion, frame, share, length)
            .ok_or_else(|| unsolved("The curves give no load for this motion."))
    }

    fn frame(&self) -> Frame {
        let count = self.pieces.len() as Real;
        let center = [0, 1].map(|i| self.pieces.iter().map(|p| p.at[i]).sum::<Real>() / count);
        let size = self.pieces.iter().fold(0.0, |m: Real, p| {
            m.max(math::hypot(p.at[0] - center[0], p.at[1] - center[1]))
        });
        Frame {
            center,
            size: if size > 0.0 { size } else { 1.0 },
        }
    }

    fn find(&self, target: [Real; 3], frame: Frame, share: Real) -> Option<[Real; 3]> {
        let (mut best, mut error) = self.refine(target, target, frame, share)?;
        if error > TOLERANCE {
            // Points spread evenly over the sphere, on the side of the action.
            let turn = std::f64::consts::PI * (3.0 - math::sqrt(5.0));
            let mut starts: Vec<_> = (0..STARTS)
                .filter_map(|i| {
                    let z = 1.0 - (2 * i + 1) as Real / STARTS as Real;
                    let radius = math::sqrt(1.0 - z * z);
                    let (s, c) = math::sin_cos(turn * i as Real);
                    let n = [radius * c, radius * s, z];
                    let error = self.error(n, target, frame, share)?;
                    (dot(n, target) > 0.0).then_some((error, n))
                })
                .collect();
            starts.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, start) in starts.into_iter().take(REFINED) {
                if error <= ACCEPTED {
                    break;
                }
                if let Some((n, e)) = self.refine(start, target, frame, share) {
                    if e < error {
                        (best, error) = (n, e);
                    }
                }
            }
        }
        (error <= ACCEPTED).then_some(best)
    }

    /// Damped Newton steps on the sphere, with a numerical derivative.
    fn refine(
        &self,
        start: [Real; 3],
        target: [Real; 3],
        frame: Frame,
        share: Real,
    ) -> Option<([Real; 3], Real)> {
        let mut n = start;
        let mut error = self.error(n, target, frame, share)?;
        let [t1, t2] = across(target);
        let miss = |n| {
            let trial = self.resist(n, frame, share)?;
            Some([dot(trial.direction, t1), dot(trial.direction, t2)])
        };
        for _ in 0..60 {
            if error <= TOLERANCE {
                break;
            }
            let [e1, e2] = across(n);
            let moved = |a: Real, b: Real| {
                let n = [0, 1, 2].map(|i| n[i] + a * e1[i] + b * e2[i]);
                let length = norm(n);
                n.map(|v| v / length)
            };
            let h = 1e-6 * error.clamp(1e-3, 1.0);
            let slope = |a: Real, b: Real| {
                let (up, down) = (miss(moved(a, b))?, miss(moved(-a, -b))?);
                Some([0, 1].map(|i| (up[i] - down[i]) / (2.0 * h)))
            };
            let (Some(now), Some(a), Some(b)) = (miss(n), slope(h, 0.0), slope(0.0, h)) else {
                break;
            };
            let det = a[0] * b[1] - a[1] * b[0];
            if det == 0.0 || !det.is_finite() {
                break;
            }
            let step = [
                (now[1] * b[0] - now[0] * b[1]) / det,
                (now[0] * a[1] - now[1] * a[0]) / det,
            ];
            // Steps longer than a radian leave the part of the sphere where the slope holds.
            let long = math::hypot(step[0], step[1]).max(1.0);
            let mut damping = 1.0 / long;
            let mut better = None;
            while damping > 1e-9 {
                let next = moved(damping * step[0], damping * step[1]);
                match self.error(next, target, frame, share) {
                    Some(e) if e < error => {
                        better = Some((next, e));
                        break;
                    }
                    _ => damping /= 2.0,
                }
            }
            match better {
                Some(found) => (n, error) = found,
                None => break,
            }
        }
        Some((n, error))
    }

    fn error(&self, n: [Real; 3], target: [Real; 3], frame: Frame, share: Real) -> Option<Real> {
        let found = self.resist(n, frame, share)?.direction;
        Some(norm([0, 1, 2].map(|i| found[i] - target[i])))
    }

    /// Displacement of each piece for a unit motion: its size, direction, and angle to a weld.
    fn displaced(piece: &Piece<'_>, n: [Real; 3], frame: Frame) -> Option<(Real, Point, Real)> {
        let [x, y] = [0, 1].map(|i| (piece.at[i] - frame.center[i]) / frame.size);
        let d = [n[0] - n[2] * y, n[1] + n[2] * x];
        let size = math::hypot(d[0], d[1]);
        if size == 0.0 {
            return None;
        }
        let d = d.map(|v| v / size);
        let angle = piece.axis.map_or(0.0, |[ax, ay]| {
            math::atan2((ax * d[1] - ay * d[0]).abs(), (ax * d[0] + ay * d[1]).abs())
        });
        Some((size, d, angle))
    }

    fn resist(&self, n: [Real; 3], frame: Frame, share: Real) -> Option<Trial> {
        let mut most = (0.0, 0);
        for (i, piece) in self.pieces.iter().enumerate() {
            if let Some((size, _, angle)) = Self::displaced(piece, n, frame) {
                let used = size / piece.response.limit(angle);
                if used > most.0 {
                    most = (used, i);
                }
            }
        }
        let scale = share / most.0;
        let mut sum = [0.0; 3];
        for piece in &self.pieces {
            if let Some((size, d, angle)) = Self::displaced(piece, n, frame) {
                let load = piece.weight * piece.response.load(size * scale, angle);
                let [x, y] = [0, 1].map(|i| (piece.at[i] - frame.center[i]) / frame.size);
                sum[0] += load * d[0];
                sum[1] += load * d[1];
                sum[2] += load * (x * d[1] - y * d[0]);
            }
        }
        let length = norm(sum);
        (length > 0.0 && length.is_finite() && scale.is_finite()).then(|| Trial {
            direction: sum.map(|v| v / length),
            length,
            scale,
            critical: most.1,
        })
    }

    fn describe(
        &self,
        n: [Real; 3],
        frame: Frame,
        share: Real,
        action: Real,
    ) -> Option<UltimateState> {
        let trial = self.resist(n, frame, share)?;
        let turn = n[2] * trial.scale / frame.size;
        let [cx, cy] = frame.center;
        let pieces = self.pieces.iter().map(|piece| {
            Self::displaced(piece, n, frame).map_or(([0.0; 2], 0.0), |(size, d, angle)| {
                let deformation = size * trial.scale;
                let load = piece.weight * piece.response.load(deformation, angle);
                (d.map(|v| v * load), deformation)
            })
        });
        let (forces, deformations) = pieces.unzip();
        Some(UltimateState {
            factor: trial.length / action,
            motion: Motion {
                translation: [
                    n[0] * trial.scale + turn * cy,
                    n[1] * trial.scale - turn * cx,
                    0.0,
                ],
                rotation: [0.0, 0.0, turn],
            },
            // Beyond a million sizes away, the rotation is rounding.
            center: (n[2].abs() > 1e-6 * math::hypot(n[0], n[1]))
                .then(|| [cx - n[1] / n[2] * frame.size, cy + n[0] / n[2] * frame.size]),
            forces,
            deformations,
            critical: trial.critical,
        })
    }
}
