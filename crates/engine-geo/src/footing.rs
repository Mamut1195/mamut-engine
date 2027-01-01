//! Rigid footing on ground that pushes but does not pull: contact pressure, the load on a part
//! of the plan cut by a line, effective area, and stability checks. Common to every code.
//!
//! # Units, axes, and signs
//!
//! N, m, and Pa throughout; unlike the profile of this crate, nothing here is in kPa. The plan
//! is a simple polygon in its own x, y axes, which should be local to the footing: the
//! coefficients of the pressure plane refer to that origin.
//!
//! A [`Load`] is what the structure puts on the footing at the level of its base: a vertical
//! force `n`, positive downward (compression), and the moment vector `(mx, my)` about the
//! point `about` by the right-hand rule with z upward. Horizontal forces enter through the
//! moment they make about the base. So `my > 0` presses the +x side, `mx > 0` presses the −y
//! side, and the resultant acts at `(about_x + my/n, about_y − mx/n)`. Pressures are positive
//! in compression.
//!
//! # Contact pressure
//!
//! The pressure is `q = max(0, a + b·x + c·y)`. With full contact it is the plane given by the
//! area, first moments and second moments of the plan, product of inertia included. Otherwise
//! [`Plan::contact`] minimizes the convex potential
//! `Φ(θ) = ½∫max(0, θ·φ)² dA − θ·F`, with `φ = (1, x, y)` and `F` the force and the moments of
//! the load, whose gradient is the equilibrium residual and whose Hessian is the matrix of area
//! properties of the pressed part. Damped Newton starts from the full-contact plane, where
//! Φ < 0, and takes a step when Φ or the residual decreases enough. The integrals are exact,
//! taken in axes along and across the line `q = 0`. The solution exists and is unique when
//! `n > 0` and the resultant is inside the convex hull of the plan (not necessarily inside the
//! plan, if it is concave); otherwise there is no equilibrium and the result says so
//! ([`NoEquilibrium`]). provenance/ENG-GEO-007.md proves both statements and the convergence.
//!
//! Near the edge the coefficients `a, b, c` grow as the inverse of the square of the distance
//! and cancel when the plane is evaluated; keep the axes of the plan near the footing.
//!
//! ```
//! use engine_geo::footing::*;
//! // 2 m along x, 3 m along y; 600 kN with 0.2 m of eccentricity toward +x.
//! let plan = Plan::rectangle(2.0, 3.0, [0.0, 0.0], 0.0)?;
//! let load = Load { n: 600e3, mx: 0.0, my: 600e3 * 0.2, about: [0.0, 0.0] };
//! let Contact::Pressed(pressure) = plan.contact(load)? else { panic!() };
//! // N/A·(1 ± 6e/B) = 100 kPa·(1 ± 0.6)
//! assert!((pressure.max - 160e3).abs() < 1e-6);
//! assert!((pressure.at([-1.0, 0.0]) - 40e3).abs() < 1e-6);
//! assert_eq!(pressure.contact_fraction, 1.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

mod combined;
mod extremes;
mod geometry;
mod stability;
mod strap;

pub use combined::{Bending, Column, Combined, Forces, Peak, Section, Side};
pub use extremes::{largest_in_box, largest_in_wide_box, Extreme};
use geometry::{clip_into, linear, pressed, Moments};
pub use stability::{sliding, EdgeMoments, Friction, Sliding, SlidingInput, Uplift};
pub use strap::{Strap, StrapFailure, StrapFooting, StrapLine, Straps};

/// Point of the plan, `[x, y]` in m.
pub type Point = [Real; 2];

/// A resultant closer than this times √(plan area) to the edge of the convex hull of the plan
/// has no equilibrium: the pressure would grow without bound, as the inverse of that distance
/// or of its square.
pub const EDGE_TOLERANCE: Real = 1e-9;

const MAX_ITERATIONS: usize = 200;
const TOLERANCE: Real = 1e-13;
const STALL_TOLERANCE: Real = 1e-9;

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message.into())
}

fn finite(value: Real, name: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Footing: {name} must be finite."),
        ))
    }
}

/// Plan of a rigid footing: a simple polygon, convex or concave.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    vertices: Vec<Point>,
    hull: Vec<Point>,
    area: Real,
    centroid: Point,
    scale: Real,
    rectangle: Option<Rectangle>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rectangle {
    b: Real,
    l: Real,
    center: Point,
    /// Unit vector of the side `b`.
    axis: Point,
}

/// What the structure puts on the footing at the level of its base. See the module doc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    /// Vertical force, N, positive downward.
    pub n: Real,
    /// Moment about the x axis through `about`, N·m; positive presses the −y side.
    pub mx: Real,
    /// Moment about the y axis through `about`, N·m; positive presses the +x side.
    pub my: Real,
    /// Point of the base plane about which the moments are given, m.
    pub about: Point,
}

impl Load {
    fn check(&self) -> EResult<()> {
        finite(self.n, "vertical force n (N)")?;
        finite(self.mx, "moment mx (N·m)")?;
        finite(self.my, "moment my (N·m)")?;
        finite(self.about[0], "x of the moment point (m)")?;
        finite(self.about[1], "y of the moment point (m)")?;
        Ok(())
    }

    /// Point where the vertical force acts with no moment; `n` must not be zero.
    fn resultant(&self) -> Point {
        [
            self.about[0] + self.my / self.n,
            self.about[1] - self.mx / self.n,
        ]
    }
}

/// Plane `a + b·x + c·y`, Pa, in the axes of the plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    /// Value at the origin, Pa.
    pub a: Real,
    /// Slope along x, Pa/m.
    pub b: Real,
    /// Slope along y, Pa/m.
    pub c: Real,
}

impl Plane {
    /// The ground pressure `max(0, a + b·x + c·y)`, Pa. It does not check that the point is in
    /// the plan.
    pub fn pressure(&self, [x, y]: Point) -> Real {
        (self.a + self.b * x + self.c * y).max(0.0)
    }
}

/// Contact pressure in equilibrium with a load.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressure {
    /// Plane of the pressure; the ground pressure is its positive part.
    pub plane: Plane,
    /// Largest pressure, Pa, found at a vertex of the plan.
    pub max: Real,
    /// Index in [`Plan::vertices`] of the vertex with the largest pressure.
    pub max_vertex: usize,
    /// That vertex, m.
    pub max_point: Point,
    /// Area where the footing presses the ground, m².
    pub contact_area: Real,
    /// Contact area over the area of the plan, 1 with full contact.
    pub contact_fraction: Real,
    /// Point where the load acts with no moment, m.
    pub resultant: Point,
}

impl Pressure {
    /// The ground pressure at a point of the plan, Pa. It does not check that the point is in
    /// the plan.
    pub fn at(&self, point: Point) -> Real {
        self.plane.pressure(point)
    }
}

/// Why a load has no contact pressure in equilibrium with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoEquilibrium {
    /// `n ≤ 0`: the ground cannot pull the footing down.
    NotCompressed,
    /// The resultant is outside the convex hull of the plan, on its edge, or closer to it than
    /// [`EDGE_TOLERANCE`] times √(plan area): the footing overturns.
    ResultantOutside {
        /// Point where the load acts with no moment, m.
        resultant: Point,
        /// Distance from the resultant to the nearest edge of the hull, m, negative outside.
        margin: Real,
    },
}

/// Result of [`Plan::contact`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Contact {
    /// The ground carries the load with this pressure.
    Pressed(Pressure),
    /// No pressure the ground can give is in equilibrium with the load.
    NoEquilibrium(NoEquilibrium),
}

/// Straight line in the plan. The part to its left, looking along `direction`, is the one
/// that [`Plan::cut`] integrates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// A point of the line, m.
    pub point: Point,
    /// Direction of the line, not zero; its length does not matter.
    pub direction: Point,
}

/// Ground pressure on the part of the plan on one side of a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutLoad {
    /// Upward force, N.
    pub force: Real,
    /// Moment of that force about the line, N·m: each force times its distance to the line.
    pub moment: Real,
}

/// Effective rectangle `B' × L'` centered on the resultant, under uniform pressure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectiveRectangle {
    /// `B' = B − 2|e_B|`, m, along the side `b` of [`Plan::rectangle`].
    pub b: Real,
    /// `L' = L − 2|e_L|`, m, along the side `l`.
    pub l: Real,
    /// `B'·L'`, m².
    pub area: Real,
    /// Its center, the resultant, m.
    pub center: Point,
}

impl Plan {
    /// A simple polygon, convex or concave, in either orientation; it is kept counterclockwise.
    ///
    /// # Errors
    /// `ENG-E-0008` for coordinates that are not finite, and `ENG-E-0010` for fewer than three
    /// vertices, repeated consecutive vertices, edges that cross, touch or fold back, or no area.
    pub fn polygon(vertices: Vec<Point>) -> EResult<Self> {
        Self::build(vertices, None)
    }

    /// Rectangle with sides `b` and `l`, m, centered at `center`; the side `b` is at `angle`,
    /// rad, from the x axis toward y.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for sides that are not
    /// positive.
    pub fn rectangle(b: Real, l: Real, center: Point, angle: Real) -> EResult<Self> {
        for (value, name) in [
            (b, "side b (m)"),
            (l, "side l (m)"),
            (center[0], "x of the center (m)"),
            (center[1], "y of the center (m)"),
            (angle, "angle (rad)"),
        ] {
            finite(value, name)?;
        }
        if b <= 0.0 || l <= 0.0 {
            return Err(invalid(
                "Footing: the sides of the rectangle must be positive.",
            ));
        }
        let (sin, cos) = math::sin_cos(angle);
        let corner =
            |u: Real, v: Real| [center[0] + u * cos - v * sin, center[1] + u * sin + v * cos];
        let (hb, hl) = (b / 2.0, l / 2.0);
        let vertices = vec![
            corner(-hb, -hl),
            corner(hb, -hl),
            corner(hb, hl),
            corner(-hb, hl),
        ];
        Self::build(
            vertices,
            Some(Rectangle {
                b,
                l,
                center,
                axis: [cos, sin],
            }),
        )
    }

    fn build(mut vertices: Vec<Point>, rectangle: Option<Rectangle>) -> EResult<Self> {
        if vertices.len() < 3 {
            return Err(invalid("Footing plan: give at least three vertices."));
        }
        for v in &vertices {
            finite(v[0], "x of a vertex (m)")?;
            finite(v[1], "y of a vertex (m)")?;
        }
        geometry::check_simple(&vertices)?;
        let mut m = Moments::of(&vertices);
        if m.a < 0.0 {
            vertices.reverse();
            m = Moments::of(&vertices);
        }
        let area = finite(m.a, "area (m²)")?;
        if area <= 0.0 {
            return Err(invalid("Footing plan: the polygon has no area."));
        }
        Ok(Self {
            hull: geometry::convex_hull(&vertices),
            centroid: [m.x / area, m.y / area],
            scale: math::sqrt(area),
            area,
            vertices,
            rectangle,
        })
    }

    /// Vertices, counterclockwise.
    pub fn vertices(&self) -> &[Point] {
        &self.vertices
    }

    /// Vertices of the convex hull, counterclockwise.
    pub fn hull(&self) -> &[Point] {
        &self.hull
    }

    /// Area, m².
    pub fn area(&self) -> Real {
        self.area
    }

    /// Centroid, m.
    pub fn centroid(&self) -> Point {
        self.centroid
    }

    /// Distance from a point to the nearest edge of the convex hull, positive inside, m.
    fn margin(&self, p: Point) -> Real {
        let n = self.hull.len();
        (0..n)
            .map(|i| {
                let (a, b) = (self.hull[i], self.hull[(i + 1) % n]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                (dx * (p[1] - a[1]) - dy * (p[0] - a[0])) / math::hypot(dx, dy)
            })
            .fold(Real::INFINITY, Real::min)
    }

    /// Resultant of a compressive load inside the hull, or why there is none.
    fn bearing_resultant(&self, load: &Load) -> EResult<Result<Point, NoEquilibrium>> {
        load.check()?;
        if load.n <= 0.0 {
            return Ok(Err(NoEquilibrium::NotCompressed));
        }
        let resultant = load.resultant();
        finite(resultant[0], "x of the resultant (m)")?;
        finite(resultant[1], "y of the resultant (m)")?;
        let margin = self.margin(resultant);
        if margin <= EDGE_TOLERANCE * self.scale {
            return Ok(Err(NoEquilibrium::ResultantOutside { resultant, margin }));
        }
        Ok(Ok(resultant))
    }

    /// Contact pressure under the load, or why there is none.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0007` if Newton's method does not
    /// converge, which the proof rules out except for rounding; no test load has reached it.
    pub fn contact(&self, load: Load) -> EResult<Contact> {
        let e = match self.bearing_resultant(&load)? {
            Ok(e) => e,
            Err(none) => return Ok(Contact::NoEquilibrium(none)),
        };
        // Units: lengths over √A from the resultant, pressures over N/A. Then F = (1, 0, 0).
        let s = self.scale;
        let verts: Vec<Point> = self
            .vertices
            .iter()
            .map(|v| [(v[0] - e[0]) / s, (v[1] - e[1]) / s])
            .collect();
        let full = Moments::of(&verts);
        let mut theta = solve(full.matrix(), [1.0, 0.0, 0.0])?;
        let mut touching = full;
        if verts.iter().any(|&v| linear(theta, v) < 0.0) {
            (theta, touching) = newton(&verts, theta)?;
        }
        let k = load.n / (s * s);
        let (b, c) = (k * theta[1] / s, k * theta[2] / s);
        let plane = Plane {
            a: k * theta[0] - b * e[0] - c * e[1],
            b,
            c,
        };
        let (max_vertex, peak) = verts.iter().map(|&v| linear(theta, v)).enumerate().fold(
            (0, Real::NEG_INFINITY),
            |best, (i, q)| {
                if q > best.1 {
                    (i, q)
                } else {
                    best
                }
            },
        );
        Ok(Contact::Pressed(Pressure {
            plane,
            max: finite(k * peak, "largest pressure (Pa)")?,
            max_vertex,
            max_point: self.vertices[max_vertex],
            contact_area: touching.a * s * s,
            // Both areas come from different sums; rounding must not give more than 1.
            contact_fraction: (touching.a / full.a).min(1.0),
            resultant: e,
        }))
    }

    /// Part of a convex plan where a pressure `plane` is positive, in the order of its vertices;
    /// empty if it is not anywhere. A plan that is not convex may give two parts joined by a
    /// line along its border.
    ///
    /// ```
    /// use engine_geo::footing::*;
    /// let plan = Plan::rectangle(2.0, 1.0, [0.0, 0.0], 0.0)?;
    /// // Zero at x = 0.5 and growing toward the left.
    /// let half = plan.pressed(Plane { a: 1e3, b: -2e3, c: 0.0 });
    /// let most = half.iter().fold(f64::MIN, |m, p| m.max(p[0]));
    /// assert_eq!((half.len(), most), (4, 0.5));
    /// # Ok::<(), engine_core::EngineError>(())
    /// ```
    pub fn pressed(&self, plane: Plane) -> Vec<Point> {
        let mut out = Vec::with_capacity(self.vertices.len() + 2);
        clip_into(&self.vertices, [plane.a, plane.b, plane.c], &mut out);
        out
    }

    /// Force and moment of the ground pressure `plane` on the part of the plan to the left of
    /// `line`. The parts on both sides add up to the whole load.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a zero direction.
    pub fn cut(&self, plane: Plane, line: Line) -> EResult<CutLoad> {
        for (value, name) in [
            (plane.a, "plane value a (Pa)"),
            (plane.b, "plane slope b (Pa/m)"),
            (plane.c, "plane slope c (Pa/m)"),
            (line.point[0], "x of the line point (m)"),
            (line.point[1], "y of the line point (m)"),
            (line.direction[0], "x of the line direction"),
            (line.direction[1], "y of the line direction"),
        ] {
            finite(value, name)?;
        }
        let length = math::hypot(line.direction[0], line.direction[1]);
        if length == 0.0 {
            return Err(invalid("Footing cut: the direction of the line is zero."));
        }
        // Left normal, and coordinates from the point of the line.
        let normal = [-line.direction[1] / length, line.direction[0] / length];
        let p = line.point;
        let shifted: Vec<Point> = self
            .vertices
            .iter()
            .map(|v| [v[0] - p[0], v[1] - p[1]])
            .collect();
        let q = [plane.a + plane.b * p[0] + plane.c * p[1], plane.b, plane.c];
        let mut side = Vec::with_capacity(shifted.len() + 2);
        clip_into(&shifted, [0.0, normal[0], normal[1]], &mut side);
        // With full contact the coefficients are small and the sums direct. The line of no
        // pressure of `pressed` goes away without limit as the pressure becomes even.
        let [force, mx, my] = if shifted.iter().all(|&v| linear(q, v) >= 0.0) {
            Moments::of(&side)
                .matrix()
                .map(|row| row[0] * q[0] + row[1] * q[1] + row[2] * q[2])
        } else {
            pressed(&side, q).load
        };
        Ok(CutLoad {
            force: finite(force, "cut force (N)")?,
            moment: finite(normal[0] * mx + normal[1] * my, "cut moment (N·m)")?,
        })
    }

    /// Effective rectangle centered on the resultant, `B' = B − 2|e_B|` and `L' = L − 2|e_L|`,
    /// or `None` when the load has no equilibrium ([`NoEquilibrium`]). Only for plans made by
    /// [`Plan::rectangle`]: for other shapes the reduced area has no single definition.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a plan that is not a
    /// rectangle.
    pub fn effective_rectangle(&self, load: Load) -> EResult<Option<EffectiveRectangle>> {
        let Some(r) = self.rectangle else {
            return Err(invalid(
                "Footing: the effective area is defined only for plans made by Plan::rectangle.",
            ));
        };
        let e = match self.bearing_resultant(&load)? {
            Ok(e) => e,
            Err(_) => return Ok(None),
        };
        let d = [e[0] - r.center[0], e[1] - r.center[1]];
        let e_b = d[0] * r.axis[0] + d[1] * r.axis[1];
        let e_l = -d[0] * r.axis[1] + d[1] * r.axis[0];
        let (b, l) = (r.b - 2.0 * e_b.abs(), r.l - 2.0 * e_l.abs());
        Ok(Some(EffectiveRectangle {
            b,
            l,
            area: b * l,
            center: e,
        }))
    }
}

/// Solves `M x = r` for a symmetric positive definite `M` (LDLᵀ).
fn solve(m: [[Real; 3]; 3], r: [Real; 3]) -> EResult<[Real; 3]> {
    let d0 = m[0][0];
    let (l10, l20) = (m[1][0] / d0, m[2][0] / d0);
    let d1 = m[1][1] - l10 * l10 * d0;
    let l21 = (m[2][1] - l20 * l10 * d0) / d1;
    let d2 = m[2][2] - l20 * l20 * d0 - l21 * l21 * d1;
    if !(d0 > 0.0 && d1 > 0.0 && d2 > 0.0) || !(d0 * d1 * d2).is_finite() {
        return Err(EngineError::new(
            "ENG-E-0007",
            "Footing: the pressed area became too small to solve; report this load.",
        ));
    }
    let z1 = r[1] - l10 * r[0];
    let z2 = r[2] - l20 * r[0] - l21 * z1;
    let x2 = z2 / d2;
    let x1 = z1 / d1 - l21 * x2;
    Ok([r[0] / d0 - l10 * x1 - l20 * x2, x1, x2])
}

/// Damped Newton on Φ from a plane with Φ < 0; returns the plane and the pressed moments.
///
/// A step is taken when Φ decreases enough (Armijo), or when the residual does: Newton's step
/// also descends on |g|², and Φ stops resolving progress when the pressed parts are tiny.
fn newton(verts: &[Point], mut theta: [Real; 3]) -> EResult<([Real; 3], Moments)> {
    let eval = |t: [Real; 3]| {
        let p = pressed(verts, t);
        let g = [p.load[0] - 1.0, p.load[1], p.load[2]];
        (0.5 * p.square - t[0], p.moments, g)
    };
    let size = |g: [Real; 3]| g.iter().fold(0.0, |r: Real, v| r.max(v.abs()));
    let (mut phi, mut m, mut g) = eval(theta);
    let mut last = Real::INFINITY;
    for _ in 0..MAX_ITERATIONS {
        // Converged, or stalled at rounding with a residual small enough.
        let r = size(g);
        if r <= TOLERANCE || (r <= STALL_TOLERANCE && r >= last) {
            return Ok((theta, m));
        }
        last = r;
        // The step itself, not the next plane: its error is relative to the step.
        let d = solve(m.matrix(), [-g[0], -g[1], -g[2]])?;
        let slope = dot(g, d);
        let mut step = 1.0;
        loop {
            let trial = [
                theta[0] + step * d[0],
                theta[1] + step * d[1],
                theta[2] + step * d[2],
            ];
            let (p, tm, tg) = eval(trial);
            if p <= phi + 1e-4 * step * slope || size(tg) <= (1.0 - 1e-4 * step) * r {
                (theta, phi, m, g) = (trial, p, tm, tg);
                break;
            }
            step *= 0.5;
            if step < 1e-12 {
                if r <= STALL_TOLERANCE {
                    return Ok((theta, m));
                }
                return Err(not_converged());
            }
        }
    }
    Err(not_converged())
}

fn not_converged() -> EngineError {
    EngineError::new(
        "ENG-E-0007",
        "Footing: the contact pressure did not converge; report this load and plan.",
    )
}

fn dot(a: [Real; 3], b: [Real; 3]) -> Real {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
