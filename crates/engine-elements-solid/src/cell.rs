//! Shapes of the elements: nodes, interpolation, faces, and integration points.
use crate::quadrature::{self, Sample};
use engine_core::Real;

/// Shape and integration of an element.
///
/// Corners come first, counterclockwise; then the nodes at the middle of the sides, in the
/// order of the sides 1-2, 2-3, and so on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Four nodes, with incompatible modes: it bends in its plane and keeps its volume
    /// without locking. The one to use by default.
    Quad4,
    /// Eight nodes and 3 × 3 points. Most accurate in elasticity, also with curved sides.
    /// Nearly incompressible or plastic materials make it too stiff, and its stresses at
    /// the points are then useless.
    Quad8,
    /// Eight nodes and 2 × 2 points: better than [`Self::Quad8`] for nearly incompressible
    /// and plastic materials. One element alone has a motion without stiffness, which
    /// disappears as soon as two elements share a side.
    Quad8Reduced,
    /// Six-node triangle and 3 points, also with curved sides.
    Tri6,
}

/// Values and natural derivatives of the interpolation at one point.
pub(crate) struct Shape {
    pub n: Vec<Real>,
    pub d: Vec<[Real; 3]>,
}

const QUAD_CORNERS: [[Real; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

impl Cell {
    /// Number of nodes.
    pub fn n_nodes(self) -> usize {
        match self {
            Self::Quad4 => 4,
            Self::Quad8 | Self::Quad8Reduced => 8,
            Self::Tri6 => 6,
        }
    }
    /// Number of corners, which are the first nodes.
    pub fn n_corners(self) -> usize {
        match self {
            Self::Tri6 => 3,
            _ => 4,
        }
    }
    /// Space dimension: 2 or 3.
    pub fn dim(self) -> usize {
        2
    }
    /// Local nodes of each side: both ends and then the middle node. Going from the first
    /// to the second, the element is on the left.
    pub fn faces(self) -> &'static [&'static [usize]] {
        match self {
            Self::Quad4 => &[&[0, 1], &[1, 2], &[2, 3], &[3, 0]],
            Self::Quad8 | Self::Quad8Reduced => &[&[0, 1, 4], &[1, 2, 5], &[2, 3, 6], &[3, 0, 7]],
            Self::Tri6 => &[&[0, 1, 3], &[1, 2, 4], &[2, 0, 5]],
        }
    }
    /// Corners at both ends of the side of each middle node.
    pub(crate) fn middle_ends(self) -> &'static [(usize, usize)] {
        match self {
            Self::Quad4 => &[],
            Self::Quad8 | Self::Quad8Reduced => &[(0, 1), (1, 2), (2, 3), (3, 0)],
            Self::Tri6 => &[(0, 1), (1, 2), (2, 0)],
        }
    }
    /// Degree of the complete polynomial that the displacements contain.
    pub(crate) fn degree(self) -> usize {
        match self {
            Self::Quad4 => 1,
            _ => 2,
        }
    }
    /// Natural coordinates of the center.
    pub(crate) fn center(self) -> [Real; 3] {
        match self {
            Self::Tri6 => [1.0 / 3.0, 1.0 / 3.0, 0.0],
            _ => [0.0; 3],
        }
    }
    /// Points where the stresses are computed.
    pub(crate) fn stress_rule(self) -> Vec<Sample> {
        match self {
            Self::Quad4 | Self::Quad8Reduced => quadrature::square(2),
            Self::Quad8 => quadrature::square(3),
            Self::Tri6 => quadrature::triangle(),
        }
    }
    /// Points that integrate products of two interpolated fields: mass and storage.
    pub(crate) fn full_rule(self) -> Vec<Sample> {
        match self {
            Self::Quad4 | Self::Quad8 | Self::Quad8Reduced => quadrature::square(3),
            Self::Tri6 => quadrature::triangle_fine(),
        }
    }
    pub(crate) fn shape(self, [x, y, _]: [Real; 3]) -> Shape {
        let mut n = Vec::with_capacity(self.n_nodes());
        let mut d = Vec::with_capacity(self.n_nodes());
        let mut add = |value: Real, dx: Real, dy: Real| {
            n.push(value);
            d.push([dx, dy, 0.0]);
        };
        match self {
            Self::Quad4 => {
                for [a, b] in QUAD_CORNERS {
                    let (p, q) = (1.0 + a * x, 1.0 + b * y);
                    add(0.25 * p * q, 0.25 * a * q, 0.25 * b * p);
                }
            }
            Self::Quad8 | Self::Quad8Reduced => {
                for [a, b] in QUAD_CORNERS {
                    let (p, q, r) = (1.0 + a * x, 1.0 + b * y, a * x + b * y - 1.0);
                    add(
                        0.25 * p * q * r,
                        0.25 * a * q * (r + p),
                        0.25 * b * p * (r + q),
                    );
                }
                for [a, b] in [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]] {
                    if a == 0.0 {
                        let (bubble, q) = (1.0 - x * x, 1.0 + b * y);
                        add(0.5 * bubble * q, -x * q, 0.5 * b * bubble);
                    } else {
                        let (bubble, p) = (1.0 - y * y, 1.0 + a * x);
                        add(0.5 * bubble * p, 0.5 * a * bubble, -y * p);
                    }
                }
            }
            Self::Tri6 => {
                let l = [1.0 - x - y, x, y];
                let g = [[-1.0, -1.0], [1.0, 0.0], [0.0, 1.0]];
                for i in 0..3 {
                    let slope = 4.0 * l[i] - 1.0;
                    add(l[i] * (2.0 * l[i] - 1.0), slope * g[i][0], slope * g[i][1]);
                }
                for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                    add(
                        4.0 * l[i] * l[j],
                        4.0 * (l[i] * g[j][0] + l[j] * g[i][0]),
                        4.0 * (l[i] * g[j][1] + l[j] * g[i][1]),
                    );
                }
            }
        }
        Shape { n, d }
    }
}
