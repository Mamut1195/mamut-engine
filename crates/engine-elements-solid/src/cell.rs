//! Shapes of the elements: nodes, interpolation, faces, and integration points.
use crate::quadrature::{self, Sample};
use engine_core::Real;

/// Shape and integration of an element.
///
/// Corners come first, counterclockwise in the plane; then the nodes at the middle of the
/// sides, in the order of the sides 1-2, 2-3, and so on. The solid ones say their own.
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
    /// Hexahedron of eight nodes, with the same treatment as [`Self::Quad4`]: the one to use
    /// by default in three dimensions. Nodes 1 to 4 go around a face, counterclockwise seen
    /// from the opposite one, and 5 to 8 around that one, each above its partner.
    Hex8,
    /// Tetrahedron of ten nodes and 4 points, also with curved faces, for shapes that
    /// hexahedra do not fill. Nearly incompressible or without volume change in the plastic
    /// flow it is too stiff, and its stresses at the points are then useless: use
    /// [`Self::Hex8`]. Nodes 1 to 3 go counterclockwise seen from 4; the middle ones
    /// follow the edges 1-2, 2-3, 3-1, 1-4, 2-4, and 3-4.
    Tet10,
}

/// Values and natural derivatives of the interpolation at one point.
pub(crate) struct Shape {
    pub n: Vec<Real>,
    pub d: Vec<[Real; 3]>,
}

const HEX_CORNERS: [[Real; 3]; 8] = [
    [-1.0, -1.0, -1.0],
    [1.0, -1.0, -1.0],
    [1.0, 1.0, -1.0],
    [-1.0, 1.0, -1.0],
    [-1.0, -1.0, 1.0],
    [1.0, -1.0, 1.0],
    [1.0, 1.0, 1.0],
    [-1.0, 1.0, 1.0],
];
const QUAD_CORNERS: [[Real; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

impl Cell {
    /// Number of nodes.
    pub fn n_nodes(self) -> usize {
        match self {
            Self::Quad4 => 4,
            Self::Quad8 | Self::Quad8Reduced | Self::Hex8 => 8,
            Self::Tri6 => 6,
            Self::Tet10 => 10,
        }
    }
    /// Number of corners, which are the first nodes.
    pub fn n_corners(self) -> usize {
        match self {
            Self::Tri6 => 3,
            Self::Hex8 => 8,
            _ => 4,
        }
    }
    /// Space dimension: 2 or 3.
    pub fn dim(self) -> usize {
        match self {
            Self::Hex8 | Self::Tet10 => 3,
            _ => 2,
        }
    }
    /// Local nodes of each face. In two dimensions, both ends of the side and then the middle
    /// node; going from the first to the second, the element is on the left. In three, the
    /// corners counterclockwise seen from outside and then the middle nodes.
    pub fn faces(self) -> &'static [&'static [usize]] {
        match self {
            Self::Quad4 => &[&[0, 1], &[1, 2], &[2, 3], &[3, 0]],
            Self::Quad8 | Self::Quad8Reduced => &[&[0, 1, 4], &[1, 2, 5], &[2, 3, 6], &[3, 0, 7]],
            Self::Tri6 => &[&[0, 1, 3], &[1, 2, 4], &[2, 0, 5]],
            Self::Hex8 => &[
                &[0, 3, 2, 1],
                &[4, 5, 6, 7],
                &[0, 1, 5, 4],
                &[1, 2, 6, 5],
                &[2, 3, 7, 6],
                &[3, 0, 4, 7],
            ],
            Self::Tet10 => &[
                &[0, 2, 1, 6, 5, 4],
                &[0, 1, 3, 4, 8, 7],
                &[1, 2, 3, 5, 9, 8],
                &[2, 0, 3, 6, 7, 9],
            ],
        }
    }
    /// Corners at both ends of each edge, and the node at its middle if there is one.
    pub(crate) fn edges(self) -> impl Iterator<Item = (usize, usize, Option<usize>)> {
        let ends: &[(usize, usize)] = match self {
            Self::Quad4 | Self::Quad8 | Self::Quad8Reduced => &[(0, 1), (1, 2), (2, 3), (3, 0)],
            Self::Tri6 => &[(0, 1), (1, 2), (2, 0)],
            Self::Hex8 => &[
                (0, 1),
                (1, 2),
                (2, 3),
                (3, 0),
                (4, 5),
                (5, 6),
                (6, 7),
                (7, 4),
                (0, 4),
                (1, 5),
                (2, 6),
                (3, 7),
            ],
            Self::Tet10 => &[(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)],
        };
        let has_middle = self.n_nodes() > self.n_corners();
        ends.iter()
            .enumerate()
            .map(move |(k, &(a, b))| (a, b, has_middle.then_some(self.n_corners() + k)))
    }
    /// Degree of the complete polynomial that the displacements contain.
    pub(crate) fn degree(self) -> usize {
        match self {
            Self::Quad4 | Self::Hex8 => 1,
            _ => 2,
        }
    }
    /// Natural coordinates of the center.
    pub(crate) fn center(self) -> [Real; 3] {
        match self {
            Self::Tri6 => [1.0 / 3.0, 1.0 / 3.0, 0.0],
            Self::Tet10 => [0.25; 3],
            _ => [0.0; 3],
        }
    }
    /// Points where the stresses are computed.
    pub(crate) fn stress_rule(self) -> Vec<Sample> {
        match self {
            Self::Quad4 | Self::Quad8Reduced => quadrature::square(2),
            Self::Quad8 => quadrature::square(3),
            Self::Tri6 => quadrature::triangle(),
            Self::Hex8 => quadrature::cube(2),
            Self::Tet10 => quadrature::tetrahedron(),
        }
    }
    /// Points that integrate products of two interpolated fields: mass and storage.
    pub(crate) fn full_rule(self) -> Vec<Sample> {
        match self {
            Self::Quad4 | Self::Quad8 | Self::Quad8Reduced => quadrature::square(3),
            Self::Tri6 => quadrature::triangle_fine(),
            Self::Hex8 => quadrature::cube(3),
            Self::Tet10 => quadrature::tetrahedron_fine(),
        }
    }
    pub(crate) fn shape(self, [x, y, z]: [Real; 3]) -> Shape {
        let mut n = Vec::with_capacity(self.n_nodes());
        let mut d = Vec::with_capacity(self.n_nodes());
        let mut add = |value: Real, dx: Real, dy: Real| {
            n.push(value);
            d.push([dx, dy, 0.0]);
        };
        // Quadratic interpolation from the barycentric coordinates and their gradients.
        let quadratic = |l: &[Real], g: &[[Real; 3]]| -> Shape {
            let corner = |i: usize| {
                (
                    l[i] * (2.0 * l[i] - 1.0),
                    g[i].map(|g| (4.0 * l[i] - 1.0) * g),
                )
            };
            let middle = |i: usize, j: usize| {
                let slope = std::array::from_fn(|k| 4.0 * (l[i] * g[j][k] + l[j] * g[i][k]));
                (4.0 * l[i] * l[j], slope)
            };
            let (n, d) = (0..l.len())
                .map(corner)
                .chain(self.edges().map(|(i, j, _)| middle(i, j)))
                .unzip();
            Shape { n, d }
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
                return quadratic(
                    &[1.0 - x - y, x, y],
                    &[[-1.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                )
            }
            Self::Tet10 => {
                return quadratic(
                    &[1.0 - x - y - z, x, y, z],
                    &[[-1.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                )
            }
            Self::Hex8 => {
                for [a, b, c] in HEX_CORNERS {
                    let (p, q, r) = (1.0 + a * x, 1.0 + b * y, 1.0 + c * z);
                    n.push(0.125 * p * q * r);
                    d.push([0.125 * a * q * r, 0.125 * b * p * r, 0.125 * c * p * q]);
                }
            }
        }
        Shape { n, d }
    }
}
