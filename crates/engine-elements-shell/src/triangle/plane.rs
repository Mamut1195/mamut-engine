//! Plane of the triangle, local axes, and the part of it below a level.
use super::{corners, next, no_area, strain::Matrix, strain::Vector};
use crate::geometry::{cross, dot, frame, norm, unit};
use engine_contracts::ElementCtx;
use engine_core::{EResult, Real};

/// Least area against the square of the longest side.
const FLAT: Real = 1e-9;

pub(crate) struct Plane {
    /// Rows: global directions of local x, y, z.
    pub axes: [[Real; 3]; 3],
    /// Local vector of each side, from its node to the next one.
    pub sides: [[Real; 2]; 3],
    pub area: Real,
}

impl Plane {
    pub fn new(ctx: &ElementCtx<'_>, axis: Option<[Real; 3]>) -> EResult<Self> {
        let nodes = corners(ctx)?;
        let sides: [[Real; 3]; 3] = std::array::from_fn(|k| {
            std::array::from_fn(|axis| nodes[next(k)[0]][axis] - nodes[k][axis])
        });
        let normal = cross(sides[0], sides[1]);
        let area = norm(normal) / 2.0;
        let longest = sides.iter().fold(0.0, |m: Real, s| m.max(norm(*s)));
        if area <= FLAT * longest * longest || longest <= 1e-12 {
            return Err(no_area());
        }
        let axes = frame(unit(normal), axis.unwrap_or(sides[0]))?;
        Ok(Self {
            axes,
            sides: sides.map(|s| [dot(axes[0], s), dot(axes[1], s)]),
            area,
        })
    }

    /// Gradient of the linear shape of each node.
    pub fn gradients(&self) -> [[Real; 2]; 3] {
        std::array::from_fn(|i| {
            let [x, y] = self.sides[next(i)[0]];
            [-y / (2.0 * self.area), x / (2.0 * self.area)]
        })
    }

    /// Triangles, by the linear shapes of their corners, that make up the part with positive
    /// depth, for the depths of the nodes.
    pub fn parts_below(&self, depths: [Real; 3]) -> Vec<[[Real; 3]; 3]> {
        let mut outline: Vec<[Real; 3]> = Vec::with_capacity(4);
        for i in 0..3 {
            let j = next(i)[0];
            let (from, to) = (depths[i], depths[j]);
            let mut point = [0.0; 3];
            if from >= 0.0 {
                point[i] = 1.0;
                outline.push(point);
            }
            if (from >= 0.0) != (to >= 0.0) {
                point[j] = from / (from - to);
                point[i] = 1.0 - point[j];
                outline.push(point);
            }
        }
        let pairs = outline.windows(2).skip(1);
        pairs.map(|pair| [outline[0], pair[0], pair[1]]).collect()
    }

    /// Area of a part given by the linear shapes of its corners.
    pub fn area_of(&self, part: &[[Real; 3]; 3]) -> Real {
        // Shapes are areas over the whole: their determinant is the share of the part.
        self.area * dot(part[0], cross(part[1], part[2]))
    }

    /// Quadrature of the part with positive depth, for the depths of the nodes: linear
    /// shapes and area of each point. Exact for the product of two linear functions.
    pub fn below(&self, depths: [Real; 3]) -> Vec<([Real; 3], Real)> {
        let mut points = Vec::with_capacity(6);
        for part in self.parts_below(depths) {
            let area = self.area_of(&part);
            for i in 0..3 {
                let (a, b) = (part[i], part[next(i)[0]]);
                points.push((std::array::from_fn(|k| (a[k] + b[k]) / 2.0), area / 3.0));
            }
        }
        points
    }

    pub fn local_vector(&self, u: &[Real]) -> Vector {
        std::array::from_fn(|i| {
            let at = i - i % 3;
            dot(self.axes[i % 3], [u[at], u[at + 1], u[at + 2]])
        })
    }

    /// Transpose of [`Self::local_vector`].
    pub fn global_vector(&self, f: &Vector) -> Vector {
        std::array::from_fn(|i| {
            let at = i - i % 3;
            (0..3).map(|k| self.axes[k][i % 3] * f[at + k]).sum()
        })
    }

    /// Congruence of a local matrix, mirrored so that rounding keeps it symmetric.
    pub fn global_matrix(&self, m: &Matrix) -> Matrix {
        let half = m.map(|row| self.global_vector(&row));
        let mut out = [[0.0; 18]; 18];
        for j in 0..18 {
            let column = self.global_vector(&std::array::from_fn(|i| half[i][j]));
            for i in j..18 {
                out[i][j] = column[i];
                out[j][i] = column[i];
            }
        }
        out
    }
}
