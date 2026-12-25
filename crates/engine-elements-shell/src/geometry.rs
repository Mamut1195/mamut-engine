//! Mean plane, local axes, rigid arms, and quadrature.
use crate::{finite, invalid, matrices::Matrix, matrices::Vector};
use engine_contracts::ElementCtx;
use engine_core::math;
use engine_core::{Dim, EResult, EngineError, Real};

/// Natural coordinate of the 2×2 Gauss points, 1/√3.
pub(crate) const GAUSS: Real = 0.577_350_269_189_625_8;
/// Outer point of the 3-point Gauss rule, √(3/5).
const GAUSS_3: Real = 0.774_596_669_241_483_4;
const CORNERS: [[Real; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

/// Bilinear shapes and their derivatives along r and s.
pub(crate) fn shape([r, s]: [Real; 2]) -> ([Real; 4], [[Real; 4]; 2]) {
    (
        CORNERS.map(|[a, b]| (1.0 + a * r) * (1.0 + b * s) / 4.0),
        [
            CORNERS.map(|[a, b]| a * (1.0 + b * s) / 4.0),
            CORNERS.map(|[a, b]| b * (1.0 + a * r) / 4.0),
        ],
    )
}

/// Shapes, x and y derivatives, and inverse Jacobian at one point.
pub(crate) struct Point {
    pub natural: [Real; 2],
    pub n: [Real; 4],
    pub dx: [[Real; 4]; 2],
    /// `inverse[i][j]` = ∂(r,s)_j/∂(x,y)_i.
    pub inverse: [[Real; 2]; 2],
    /// Jacobian determinant; the four Gauss weights are one.
    pub area: Real,
}

pub(crate) struct Geometry {
    /// Rows: global directions of local x, y, z.
    pub axes: [[Real; 3]; 3],
    /// Nodes on the mean plane.
    pub plane: [[Real; 2]; 4],
    /// Height of each node over it.
    height: [Real; 4],
}

impl Geometry {
    pub fn new(ctx: &ElementCtx<'_>, axis: Option<[Real; 3]>) -> EResult<Self> {
        let &[a, b, c, d] = ctx.coords else {
            return Err(invalid("Shell: requires four nodes."));
        };
        if ctx.dim != Dim::D3 {
            return Err(invalid("Shell: requires D3 nodes."));
        }
        finite(&[a, b, c, d].concat())?;
        let sub = |a: [Real; 3], b: [Real; 3]| std::array::from_fn(|i| a[i] - b[i]);
        let (first, second): ([Real; 3], [Real; 3]) = (sub(c, a), sub(d, b));
        let normal = cross(first, second);
        let scale = norm(first).max(norm(second));
        if norm(normal) <= 1e-12 * scale * scale || scale <= 1e-12 {
            return Err(EngineError::new(
                "ENG-E-0005",
                "Shell: the nodes enclose no area; list them in order around it.",
            ));
        }
        let z = unit(normal);
        let side = std::array::from_fn(|i| b[i] + c[i] - a[i] - d[i]);
        let axes = frame(z, axis.unwrap_or(side))?;
        let center: [Real; 3] = std::array::from_fn(|i| (a[i] + b[i] + c[i] + d[i]) / 4.0);
        let local = [a, b, c, d].map(|p| axes.map(|e| dot(e, sub(p, center))));
        let g = Self {
            axes,
            plane: local.map(|p| [p[0], p[1]]),
            height: local.map(|p| p[2]),
        };
        // Bilinear Jacobian: its extremes are at the corners.
        if CORNERS
            .iter()
            .any(|&c| g.point(c).area <= 1e-9 * scale * scale)
        {
            return Err(invalid(
                "Shell: nodes must go around a convex quadrilateral, in order.",
            ));
        }
        Ok(g)
    }

    pub fn point(&self, natural: [Real; 2]) -> Point {
        let (n, d) = shape(natural);
        let j: [[Real; 2]; 2] = d.map(|d| {
            std::array::from_fn(|axis| d.iter().zip(&self.plane).map(|(d, p)| d * p[axis]).sum())
        });
        let area = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        let inverse = [
            [j[1][1] / area, -j[0][1] / area],
            [-j[1][0] / area, j[0][0] / area],
        ];
        let dx = inverse.map(|row| std::array::from_fn(|i| row[0] * d[0][i] + row[1] * d[1][i]));
        Point {
            natural,
            n,
            dx,
            inverse,
            area,
        }
    }

    /// Gauss points in node order.
    pub fn gauss(&self) -> [Point; 4] {
        CORNERS.map(|c| self.point(c.map(|x| x * GAUSS)))
    }

    /// Quadrature of the part of the mean plane below a global height, each point with its
    /// depth. The free surface is a straight line, so no point straddles it.
    pub fn below(&self, coords: &[[Real; 3]], level: Real) -> Vec<(Real, Point)> {
        // Height of the corners of the mean plane over the level.
        let z: [Real; 4] =
            std::array::from_fn(|i| coords[i][2] - self.height[i] * self.axes[2][2] - level);
        let depth = |p: &Point| -p.n.iter().zip(z).map(|(n, z)| n * z).sum::<Real>();
        if z.iter().all(|z| *z <= 0.0) {
            return self.gauss().into_iter().map(|p| (depth(&p), p)).collect();
        }
        // Along r, the lower and the upper side cross the level at most once each.
        let side = |a: Real, b: Real, r: Real| ((1.0 - r) * a + (1.0 + r) * b) / 2.0;
        let mut breaks = vec![-1.0, 1.0];
        for [a, b] in [[z[0], z[1]], [z[3], z[2]]] {
            if (a < 0.0) != (b < 0.0) {
                breaks.push(-1.0 + 2.0 * a / (a - b));
            }
        }
        breaks.sort_by(Real::total_cmp);
        let mut points = Vec::new();
        for (start, end) in breaks.iter().zip(&breaks[1..]) {
            let half = (end - start) / 2.0;
            for (x, weight) in [(-GAUSS_3, 5.0), (0.0, 8.0), (GAUSS_3, 5.0)] {
                let r = start + half * (1.0 + x);
                let (bottom, top) = (side(z[0], z[1], r), side(z[3], z[2], r));
                let crossing = -1.0 + 2.0 * bottom / (bottom - top);
                let [low, high] = match (bottom < 0.0, top < 0.0) {
                    (true, true) => [-1.0, 1.0],
                    (true, false) => [-1.0, crossing],
                    (false, true) => [crossing, 1.0],
                    (false, false) => continue,
                };
                let wet = (high - low) / 2.0;
                for y in [-GAUSS, GAUSS] {
                    let mut point = self.point([r, low + wet * (1.0 + y)]);
                    point.area *= half * weight / 9.0 * wet;
                    points.push((depth(&point), point));
                }
            }
        }
        points
    }

    /// Displacements in local axes when the rigid arms get longer by `rate` of their length.
    pub fn longer_arms(&self, rate: Real) -> Vector {
        let mut out = [0.0; 24];
        for (node, height) in out.chunks_exact_mut(6).zip(self.height) {
            node[2] = rate * height;
        }
        out
    }

    pub fn to_local(&self, v: [Real; 3]) -> [Real; 3] {
        self.axes.map(|e| dot(e, v))
    }

    /// Displacements of the mean plane in local axes: u = u_node − h θ×z.
    pub fn local_vector(&self, u: &[Real]) -> Vector {
        let mut out = [0.0; 24];
        for i in 0..4 {
            for part in [0, 3] {
                let at = 6 * i + part;
                out[at..at + 3].copy_from_slice(&self.to_local([u[at], u[at + 1], u[at + 2]]));
            }
            out[6 * i] -= self.height[i] * out[6 * i + 4];
            out[6 * i + 1] += self.height[i] * out[6 * i + 3];
        }
        out
    }

    /// Transpose of [`Self::local_vector`].
    pub fn global_vector(&self, f: &Vector) -> Vector {
        let mut f = *f;
        let mut out = [0.0; 24];
        for i in 0..4 {
            f[6 * i + 4] -= self.height[i] * f[6 * i];
            f[6 * i + 3] += self.height[i] * f[6 * i + 1];
            for part in [0, 3] {
                for axis in 0..3 {
                    out[6 * i + part + axis] = (0..3)
                        .map(|k| self.axes[k][axis] * f[6 * i + part + k])
                        .sum();
                }
            }
        }
        out
    }

    /// Congruence of a local matrix, mirrored so that rounding keeps it symmetric.
    pub fn global_matrix(&self, m: &Matrix) -> Matrix {
        let half = m.map(|row| self.global_vector(&row));
        let mut out = [[0.0; 24]; 24];
        for j in 0..24 {
            let column = self.global_vector(&std::array::from_fn(|i| half[i][j]));
            for i in j..24 {
                out[i][j] = column[i];
                out[j][i] = column[i];
            }
        }
        out
    }
}

/// Axes of a surface of normal `z`, with x along the projection of `direction` on it.
pub(crate) fn frame(z: [Real; 3], direction: [Real; 3]) -> EResult<[[Real; 3]; 3]> {
    let out = dot(direction, z);
    let x: [Real; 3] = std::array::from_fn(|i| direction[i] - out * z[i]);
    if norm(x) <= 1e-6 * norm(direction) || norm(x) == 0.0 {
        return Err(invalid("Shell: the local axis is normal to the shell."));
    }
    let x = unit(x);
    Ok([x, cross(z, x), z])
}
pub(crate) fn dot(a: [Real; 3], b: [Real; 3]) -> Real {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: [Real; 3], b: [Real; 3]) -> [Real; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(crate) fn norm(a: [Real; 3]) -> Real {
    math::hypot(math::hypot(a[0], a[1]), a[2])
}
pub(crate) fn unit(a: [Real; 3]) -> [Real; 3] {
    let n = norm(a);
    a.map(|v| v / n)
}
