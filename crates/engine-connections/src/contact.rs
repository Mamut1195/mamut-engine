//! Rigid plate that presses on a support and is held by bolts or anchors in tension.
//!
//! The support pushes in proportion to how far the plate sinks, and does not pull; the anchors
//! pull and do not push. Both may have a limit, after which their stress or force is constant.
//! With axial force and two moments, the unknowns are one displacement and two rotations. They
//! minimize a convex energy, so the solution is unique; the integrals of the pressure are
//! exact for any polygon.
//!
//! [`Contact::state`] gives the pressure and the anchor forces under a load.
//! [`Contact::strength`] gives the plastic limit: the load at which plate, support, and anchors
//! move without more load. It is the least, over every rigid motion, of the work of the limits
//! over that of the load.
//!
//! The plate must be stiff enough to stay flat; a thin one adds prying (see [`crate::tee`]).
use crate::model::{Action, Motion, Plate, Point};
use crate::polygon::{self, linear};
use crate::search::{across, dot, least_convex, norm, solve};
use crate::{finite, invalid, positive, unsolved};
use engine_core::math;
use engine_core::{EResult, Real};

const MAX_STEPS: usize = 200;

/// Bolt or anchor that only pulls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    /// Center, m.
    pub at: Point,
    /// Axial stiffness, N/m: for a rod, `E A / L`.
    pub stiffness: Real,
    /// Largest tension, N.
    pub limit: Option<Real>,
}

/// Support under the plate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bearing {
    /// Pressure per displacement, Pa/m: about `E / h` for a block of depth `h`.
    pub modulus: Real,
    /// Largest pressure, Pa.
    pub limit: Option<Real>,
}

/// Plate, support, and anchors.
#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    outline: Vec<Point>,
    bearing: Bearing,
    anchors: Vec<Anchor>,
    center: Point,
    size: Real,
}

/// Equilibrium of the plate under a load.
#[derive(Clone, Debug, PartialEq)]
pub struct ContactState {
    /// Movement of the plate; along z, positive away from the support.
    pub motion: Motion,
    /// Tension of each anchor, N, in order.
    pub anchors: Vec<Real>,
    /// Resultant of the pressure, N, positive.
    pub compression: Real,
    /// Point where that resultant acts, m; `None` without contact.
    pub compression_at: Option<Point>,
    /// Largest pressure, Pa.
    pub peak_pressure: Real,
    /// Area in contact, m².
    pub contact_area: Real,
    /// Tangent stiffness at the origin for `[uz, rx, ry]`, in N/m, N, and N·m.
    pub stiffness: [[Real; 3]; 3],
}

/// Plastic limit of a plate, its support, and its anchors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlasticLimit {
    /// Times the growing load that is resisted.
    pub factor: Real,
    /// Mechanism; only its shape has a meaning.
    pub motion: Motion,
}

/// Unknowns: displacement at the center and rotations times the size.
type Unknown = [Real; 3];

impl Contact {
    /// Plate whose whole outline can press on the support.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a modulus, stiffness, or limit that is not positive.
    pub fn new(plate: &Plate, bearing: Bearing, anchors: Vec<Anchor>) -> EResult<Self> {
        positive(bearing.modulus, "modulus of the support (Pa/m)")?;
        if let Some(limit) = bearing.limit {
            positive(limit, "pressure limit (Pa)")?;
        }
        for anchor in &anchors {
            finite(anchor.at[0], "anchor x (m)")?;
            finite(anchor.at[1], "anchor y (m)")?;
            positive(anchor.stiffness, "anchor stiffness (N/m)")?;
            if let Some(limit) = anchor.limit {
                positive(limit, "anchor limit (N)")?;
            }
        }
        let outline = plate.outline().to_vec();
        let whole = polygon::pressed(&outline, [1.0, 0.0, 0.0]).load;
        Ok(Self {
            outline,
            bearing,
            anchors,
            center: [whole[1] / whole[0], whole[2] / whole[0]],
            size: math::sqrt(whole[0]),
        })
    }

    /// The anchors, in order.
    pub fn anchors(&self) -> &[Anchor] {
        &self.anchors
    }

    /// Pressure and anchor forces that balance a load out of the plane.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for an action in the plane, and `ENG-E-0007` when nothing
    /// balances it: an uplift without anchors, an overturned plate, or a load past the limits.
    pub fn state(&self, action: &Action) -> EResult<ContactState> {
        let load = self.scaled(action)?;
        let tolerance = 1e-11 * norm(load);
        let missing = |f: [Real; 3]| [0, 1, 2].map(|i| load[i] - f[i]);
        let mut x = [0.0; 3];
        let mut left = load;
        let mut found = norm(load) == 0.0;
        for _ in 0..MAX_STEPS {
            if found {
                return Ok(self.describe(x));
            }
            let mut k = self.tangent(x);
            // A direction without stiffness keeps a trace of it, so the step exists.
            let trace = 1e-12 * (0..3).fold(0.0, |m: Real, i| m.max(k[i][i]));
            let trace = trace.max(1e-12 * self.bearing.modulus * self.size * self.size);
            for (i, row) in k.iter_mut().enumerate() {
                row[i] += trace;
            }
            let Some(step) = solve(k, left) else { break };
            // Along the step, the work of what is missing falls to zero at the best point.
            let work = dot(left, step);
            let (mut low, mut high, mut share) = (0.0, None, 1.0);
            for _ in 0..60 {
                let next = [0, 1, 2].map(|i| x[i] + share * step[i]);
                let rate = dot(missing(self.forces(next)), step);
                if rate.abs() <= 0.5 * work || (high.is_none() && rate > 0.0) {
                    break;
                }
                if rate > 0.0 {
                    low = share;
                } else {
                    high = Some(share);
                }
                share = (low + high.unwrap_or(1.0)) / 2.0;
            }
            x = [0, 1, 2].map(|i| x[i] + share * step[i]);
            left = missing(self.forces(x));
            found = norm(left) <= tolerance;
            if !norm(x).is_finite() {
                break;
            }
        }
        Err(unsolved(
            "Pressure and anchors cannot balance this load; add anchors or a larger plate.",
        ))
    }

    /// Times that a load can grow, with a `steady` one that does not, until the plate moves
    /// without more load. For the moment strength at an axial force, the axial force is steady.
    /// The factor is zero when nothing resists the growing load, as an uplift without anchors.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for an action in the plane, a growing load of zero, or a
    /// support or anchor without limit; `ENG-E-0007` when the steady load alone is too much.
    pub fn strength(&self, growing: &Action, steady: &Action) -> EResult<PlasticLimit> {
        let (load, steady) = (self.scaled(growing)?, self.scaled(steady)?);
        let length = norm(load);
        if length == 0.0 {
            return Err(invalid("The growing load cannot be zero."));
        }
        let limits: Option<Vec<Real>> = self.anchors.iter().map(|a| a.limit).collect();
        let (Some(pressure), Some(tensions)) = (self.bearing.limit, limits) else {
            return Err(invalid(
                "A plastic limit needs the limits of the support and of every anchor.",
            ));
        };
        let toward = load.map(|v| v / length);
        let [e1, e2] = across(toward);
        let motion = |a: Real, b: Real| [0, 1, 2].map(|i| toward[i] + a * e1[i] + b * e2[i]);
        let work = |x: Unknown| {
            let sunk = polygon::pressed(&self.outline, self.sinking(x)).load[0];
            let support = pressure * sunk.max(0.0);
            let pulled = self.anchors.iter().zip(&tensions);
            let anchors: Real = pulled.map(|(a, t)| t * self.lift(x, a.at).max(0.0)).sum();
            support + anchors - dot(steady, x)
        };
        let inner = |a: Real| least_convex(|b| work(motion(a, b)));
        let best = least_convex(|a| inner(a).map_or(Real::NEG_INFINITY, |[_, w]| w));
        let found = best.and_then(|[a, w]| inner(a).map(|[b, _]| (motion(a, b), w)));
        match found {
            Some((x, w)) if w >= -1e-9 * norm(steady) && w.is_finite() => Ok(PlasticLimit {
                factor: w.max(0.0) / length,
                motion: self.motion(x),
            }),
            _ => Err(unsolved(
                "The steady load alone passes the limits of the support and the anchors.",
            )),
        }
    }

    /// Load at the center, with moments over the size.
    fn scaled(&self, action: &Action) -> EResult<[Real; 3]> {
        action.check()?;
        if action.force[0] != 0.0 || action.force[1] != 0.0 || action.moment[2] != 0.0 {
            return Err(invalid(
                "Contact only takes the z force and the x and y moments; give the rest to a group.",
            ));
        }
        let a = action.about(self.center);
        Ok([a.force[2], a.moment[0] / self.size, a.moment[1] / self.size])
    }

    /// Displacement away from the support.
    fn lift(&self, x: Unknown, at: Point) -> Real {
        let [dx, dy] = [0, 1].map(|i| (at[i] - self.center[i]) / self.size);
        x[0] + x[1] * dy - x[2] * dx
    }

    /// Coefficients of the displacement toward the support, `f0 + f1 x + f2 y`.
    fn sinking(&self, x: Unknown) -> [Real; 3] {
        let [slope_x, slope_y] = [x[2] / self.size, -x[1] / self.size];
        let at_origin = -x[0] - slope_x * self.center[0] - slope_y * self.center[1];
        [at_origin, slope_x, slope_y]
    }

    /// The part of the support that pushes in proportion to the displacement, and that at its
    /// limit, taken away from it: together they are the real pressure over the modulus.
    fn supports(&self, x: Unknown) -> impl Iterator<Item = (Real, [Real; 3])> {
        let f = self.sinking(x);
        let limit = self.bearing.limit.map(|limit| {
            let [f0, f1, f2] = f;
            (-1.0, [f0 - limit / self.bearing.modulus, f1, f2])
        });
        std::iter::once((1.0, f)).chain(limit)
    }

    fn tension(&self, x: Unknown, anchor: &Anchor) -> Real {
        let force = anchor.stiffness * self.lift(x, anchor.at).max(0.0);
        anchor.limit.map_or(force, |limit| force.min(limit))
    }

    /// Pressure integrated with 1, x, and y.
    fn push(&self, x: Unknown, outline: &[Point]) -> [Real; 3] {
        let mut sum = [0.0; 3];
        for (sign, f) in self.supports(x) {
            let part = polygon::pressed(outline, f).load;
            sum = [0, 1, 2].map(|i| sum[i] + sign * self.bearing.modulus * part[i]);
        }
        sum
    }

    fn forces(&self, x: Unknown) -> [Real; 3] {
        let [p, px, py] = self.push(x, &self.outline);
        let [cx, cy] = self.center;
        let mut sum = [-p, -(py - cy * p) / self.size, (px - cx * p) / self.size];
        for anchor in &self.anchors {
            let t = self.tension(x, anchor);
            sum[0] += t;
            sum[1] += t * (anchor.at[1] - cy) / self.size;
            sum[2] -= t * (anchor.at[0] - cx) / self.size;
        }
        sum
    }

    fn tangent(&self, x: Unknown) -> [[Real; 3]; 3] {
        // From (1, x, y) to the displacement of each unknown.
        let [cx, cy] = self.center.map(|c| c / self.size);
        let s = 1.0 / self.size;
        let basis = [[1.0, 0.0, 0.0], [-cy, 0.0, s], [cx, -s, 0.0]];
        let mut sum = [[0.0; 3]; 3];
        for (sign, f) in self.supports(x) {
            let m = polygon::pressed(&self.outline, f).moments;
            for i in 0..3 {
                for j in 0..3 {
                    let part: Real = (0..3)
                        .flat_map(|p| (0..3).map(move |q| (p, q)))
                        .map(|(p, q)| basis[i][p] * m[p][q] * basis[j][q])
                        .sum();
                    sum[i][j] += sign * self.bearing.modulus * part;
                }
            }
        }
        for anchor in &self.anchors {
            let lift = self.lift(x, anchor.at);
            let held = anchor.limit.is_none_or(|t| anchor.stiffness * lift < t);
            if lift >= 0.0 && held {
                let row = [1.0, anchor.at[1] * s - cy, -(anchor.at[0] * s - cx)];
                for i in 0..3 {
                    for j in 0..3 {
                        sum[i][j] += anchor.stiffness * row[i] * row[j];
                    }
                }
            }
        }
        sum
    }

    fn motion(&self, x: Unknown) -> Motion {
        let [f0, f1, f2] = self.sinking(x);
        Motion {
            translation: [0.0, 0.0, -f0],
            rotation: [-f2, f1, 0.0],
        }
    }

    fn unknown(&self, motion: &Motion) -> Unknown {
        let [rx, ry, _] = motion.rotation;
        [motion.at(self.center)[2], rx * self.size, ry * self.size]
    }

    fn describe(&self, x: Unknown) -> ContactState {
        let f = self.sinking(x);
        let [p, px, py] = self.push(x, &self.outline);
        let sunk = self
            .outline
            .iter()
            .fold(0.0, |m: Real, c| m.max(linear(f, *c)));
        let peak = self.bearing.modulus * sunk;
        // At rest the plate touches, but the area in contact means nothing.
        let area = if p > 0.0 {
            polygon::pressed(&self.outline, f).moments[0][0]
        } else {
            0.0
        };
        // From the center and the size to the origin.
        let (s, [cx, cy]) = (self.size, self.center);
        let to_unknown = [[1.0, cy, -cx], [0.0, s, 0.0], [0.0, 0.0, s]];
        let k = self.tangent(x);
        let mut stiffness = [[0.0; 3]; 3];
        for (i, row) in stiffness.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                for p in 0..3 {
                    for q in 0..3 {
                        *value += to_unknown[p][i] * k[p][q] * to_unknown[q][j];
                    }
                }
            }
        }
        ContactState {
            motion: self.motion(x),
            anchors: self.anchors.iter().map(|a| self.tension(x, a)).collect(),
            compression: p,
            compression_at: (p > 0.0).then(|| [px / p, py / p]),
            peak_pressure: self.bearing.limit.map_or(peak, |limit| peak.min(limit)),
            contact_area: area,
            stiffness,
        }
    }

    /// Pressure under a point, Pa. It does not check that the point is in the plate.
    pub fn pressure(&self, state: &ContactState, at: Point) -> Real {
        let pressure = self.bearing.modulus * (-state.motion.at(at)[2]).max(0.0);
        let limit = self.bearing.limit;
        limit.map_or(pressure, |limit| pressure.min(limit))
    }

    /// Pressure on part of the plate, integrated with 1, x, and y.
    pub(crate) fn push_on(&self, state: &ContactState, part: &[Point]) -> [Real; 3] {
        self.push(self.unknown(&state.motion), part)
    }

    pub(crate) fn outline(&self) -> &[Point] {
        &self.outline
    }

    pub(crate) fn outline_area(&self) -> Real {
        self.size * self.size
    }
}
