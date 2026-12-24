//! Exact area integrals of polygons and of their part on one side of a line, and the convex
//! hull.
use super::{invalid, Point};
use engine_core::math;
use engine_core::{EResult, Real};

/// `∫1, ∫x, ∫y, ∫x², ∫xy, ∫y²` over a polygon, in its own coordinates.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Moments {
    pub a: Real,
    pub x: Real,
    pub y: Real,
    pub xx: Real,
    pub xy: Real,
    pub yy: Real,
}

impl Moments {
    /// Green's theorem over the edges; a counterclockwise polygon gives a positive area.
    /// Edges that go and come back along the same line, as clipping leaves, cancel out.
    pub fn of(polygon: &[Point]) -> Self {
        let mut m = Self::default();
        let n = polygon.len();
        for i in 0..n {
            let [x0, y0] = polygon[i];
            let [x1, y1] = polygon[(i + 1) % n];
            let cross = x0 * y1 - x1 * y0;
            m.a += cross;
            m.x += (x0 + x1) * cross;
            m.y += (y0 + y1) * cross;
            m.xx += (x0 * x0 + x0 * x1 + x1 * x1) * cross;
            m.yy += (y0 * y0 + y0 * y1 + y1 * y1) * cross;
            m.xy += (x0 * y1 + 2.0 * x0 * y0 + 2.0 * x1 * y1 + x1 * y0) * cross;
        }
        Self {
            a: m.a / 2.0,
            x: m.x / 6.0,
            y: m.y / 6.0,
            xx: m.xx / 12.0,
            xy: m.xy / 24.0,
            yy: m.yy / 12.0,
        }
    }

    /// `∫ (1, x, y)ᵀ (1, x, y) dA`.
    pub fn matrix(&self) -> [[Real; 3]; 3] {
        [
            [self.a, self.x, self.y],
            [self.x, self.xx, self.xy],
            [self.y, self.xy, self.yy],
        ]
    }
}

/// Value of `f₀ + f₁x + f₂y`.
pub(super) fn linear(f: [Real; 3], [x, y]: Point) -> Real {
    f[0] + f[1] * x + f[2] * y
}

/// Coordinate where `f` crosses zero between `a` (value `fa`) and `b` (value `fb`), of opposite
/// signs. It starts from the end nearer the line, so a crossing near one end keeps its digits.
fn crossing(a: Real, b: Real, fa: Real, fb: Real) -> Real {
    if fa.abs() <= fb.abs() {
        a + fa / (fa - fb) * (b - a)
    } else {
        b + fb / (fb - fa) * (a - b)
    }
}

/// Integrals over the part of a polygon where a linear function `f` is not negative.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Pressed {
    /// Moments of that part.
    pub moments: Moments,
    /// `∫ f·(1, x, y) dA` over it.
    pub load: [Real; 3],
    /// `∫ f² dA` over it.
    pub square: Real,
}

/// Integrals of the part of `polygon` where `f = f₀ + f₁x + f₂y ≥ 0`, in the axes of the polygon.
///
/// They are integrated in axes `u` along the line `f = 0` and `v = f/|∇f|` across it, by
/// `∫∫g dA = −∮G du` with `G(u, v) = ∫₀ᵛ g dv`. Edges on the line, which join the pieces of a
/// concave polygon, have `v = 0` exactly and add nothing, so their rounding cannot swamp small
/// pressed pieces far apart. Each edge is clipped on its own; no polygon is built. As
/// `f = |∇f|·v`, the integrals of `f` come from those of `v`, without the cancellation of
/// `f₀ + f₁x + f₂y` when its coefficients are large.
pub(super) fn pressed(polygon: &[Point], f: [Real; 3]) -> Pressed {
    let gradient = math::hypot(f[1], f[2]);
    if gradient == 0.0 {
        if f[0] < 0.0 {
            return Pressed::default();
        }
        let m = Moments::of(polygon);
        return Pressed {
            moments: m,
            load: [f[0] * m.a, f[0] * m.x, f[0] * m.y],
            square: f[0] * f[0] * m.a,
        };
    }
    let n = [f[1] / gradient, f[2] / gradient];
    let t = [n[1], -n[0]];
    let o = [-f[0] / gradient * n[0], -f[0] / gradient * n[1]];
    let uv = |p: Point| [t[0] * p[0] + t[1] * p[1], linear(f, p) / gradient];
    let mut m = Moments::default();
    let count = polygon.len();
    for i in 0..count {
        let [u0, v0] = uv(polygon[i]);
        let [u1, v1] = uv(polygon[(i + 1) % count]);
        let ([u0, v0], [u1, v1]) = if v0 >= 0.0 && v1 >= 0.0 {
            ([u0, v0], [u1, v1])
        } else if v0 >= 0.0 {
            ([u0, v0], [crossing(u0, u1, v0, v1), 0.0])
        } else if v1 >= 0.0 {
            ([crossing(u0, u1, v0, v1), 0.0], [u1, v1])
        } else {
            continue;
        };
        let du = u1 - u0;
        m.a -= du * (v0 + v1) / 2.0;
        m.x -= du * (2.0 * u0 * v0 + u0 * v1 + u1 * v0 + 2.0 * u1 * v1) / 6.0;
        m.y -= du * (v0 * v0 + v0 * v1 + v1 * v1) / 6.0;
        m.xx -= du
            * (3.0 * u0 * u0 * v0
                + 2.0 * u0 * u1 * v0
                + u1 * u1 * v0
                + u0 * u0 * v1
                + 2.0 * u0 * u1 * v1
                + 3.0 * u1 * u1 * v1)
            / 12.0;
        m.xy -= du
            * (3.0 * v0 * v0 * u0
                + 2.0 * v0 * v1 * u0
                + v1 * v1 * u0
                + v0 * v0 * u1
                + 2.0 * v0 * v1 * u1
                + 3.0 * v1 * v1 * u1)
            / 24.0;
        m.yy -= du * (v0 + v1) * (v0 * v0 + v1 * v1) / 12.0;
    }
    // Back to x, y with x = o + u·t + v·n; the fields of `m` hold the moments in u, v.
    let first = [
        m.a * o[0] + m.x * t[0] + m.y * n[0],
        m.a * o[1] + m.x * t[1] + m.y * n[1],
    ];
    let second = |i: usize, j: usize| {
        m.a * o[i] * o[j]
            + o[i] * (m.x * t[j] + m.y * n[j])
            + o[j] * (m.x * t[i] + m.y * n[i])
            + m.xx * t[i] * t[j]
            + m.xy * (t[i] * n[j] + n[i] * t[j])
            + m.yy * n[i] * n[j]
    };
    // ∫v·x = ∫v·(o + u·t + v·n).
    let vx = |i: usize| m.y * o[i] + m.xy * t[i] + m.yy * n[i];
    Pressed {
        moments: Moments {
            a: m.a,
            x: first[0],
            y: first[1],
            xx: second(0, 0),
            xy: second(0, 1),
            yy: second(1, 1),
        },
        load: [gradient * m.y, gradient * vx(0), gradient * vx(1)],
        square: gradient * gradient * m.yy,
    }
}

/// Writes in `out` the part of `polygon` where `f₀ + f₁x + f₂y ≥ 0` (Sutherland–Hodgman with one
/// half-plane). A concave polygon may give several pieces joined by edges along the line.
pub(super) fn clip_into(polygon: &[Point], f: [Real; 3], out: &mut Vec<Point>) {
    out.clear();
    let n = polygon.len();
    for i in 0..n {
        let p = polygon[i];
        let q = polygon[(i + 1) % n];
        let (fp, fq) = (linear(f, p), linear(f, q));
        if fp >= 0.0 {
            out.push(p);
        }
        if (fp > 0.0 && fq < 0.0) || (fp < 0.0 && fq > 0.0) {
            out.push([crossing(p[0], q[0], fp, fq), crossing(p[1], q[1], fp, fq)]);
        }
    }
}

fn orient(a: Point, b: Point, c: Point) -> Real {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Counterclockwise convex hull without collinear points (Andrew's monotone chain).
pub(super) fn convex_hull(points: &[Point]) -> Vec<Point> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|p, q| p[0].total_cmp(&q[0]).then(p[1].total_cmp(&q[1])));
    sorted.dedup();
    let mut hull: Vec<Point> = Vec::with_capacity(2 * sorted.len());
    for pass in 0..2 {
        let start = hull.len();
        let chain: Vec<Point> = if pass == 0 {
            sorted.clone()
        } else {
            sorted.iter().rev().copied().collect()
        };
        for p in chain {
            while hull.len() >= start + 2
                && orient(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

fn segments_touch(a: Point, b: Point, c: Point, d: Point) -> bool {
    let (o1, o2) = (orient(a, b, c), orient(a, b, d));
    let (o3, o4) = (orient(c, d, a), orient(c, d, b));
    let boxes = a[0].min(b[0]) <= c[0].max(d[0])
        && c[0].min(d[0]) <= a[0].max(b[0])
        && a[1].min(b[1]) <= c[1].max(d[1])
        && c[1].min(d[1]) <= a[1].max(b[1]);
    boxes && o1 * o2 <= 0.0 && o3 * o4 <= 0.0
}

/// Rejects repeated consecutive vertices, edges that fold back, and edges that cross or touch.
pub(super) fn check_simple(polygon: &[Point]) -> EResult<()> {
    let n = polygon.len();
    for i in 0..n {
        let (p, q, r) = (polygon[i], polygon[(i + 1) % n], polygon[(i + 2) % n]);
        if p == q {
            return Err(invalid(format!(
                "Footing plan: vertices {i} and {} coincide; remove one.",
                (i + 1) % n
            )));
        }
        let back = (q[0] - p[0]) * (r[0] - q[0]) + (q[1] - p[1]) * (r[1] - q[1]);
        if orient(p, q, r) == 0.0 && back < 0.0 {
            return Err(invalid(format!(
                "Footing plan: the edges at vertex {} fold back on each other.",
                (i + 1) % n
            )));
        }
    }
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            let (c, d) = (polygon[j], polygon[(j + 1) % n]);
            if segments_touch(a, b, c, d) {
                return Err(invalid(format!(
                    "Footing plan: edges {i} and {j} cross or touch; give a simple polygon."
                )));
            }
        }
    }
    Ok(())
}
