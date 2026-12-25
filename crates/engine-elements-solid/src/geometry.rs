//! From natural to global coordinates: volumes, gradients, and faces.
use crate::cell::{Cell, Shape};
use crate::quadrature::{self, Sample};
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};

/// What a two-dimensional mesh stands for, or a solid one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Domain {
    /// Thin body loaded in its plane X-Y: σzz = 0 and it is free to change its thickness.
    PlaneStress {
        /// Thickness, m.
        thickness: Real,
    },
    /// Slice of a long body that cannot stretch along Z: εzz = 0. Dams, walls, slopes.
    PlaneStrain {
        /// Length of the slice along Z, m; 1 gives forces per meter.
        thickness: Real,
    },
    /// Body of revolution about the Y axis; X is the radius, never negative. The results
    /// `zz` are the hoop ones, and the forces are those of the whole ring of 2π rad.
    Axisymmetric,
    /// Body in three dimensions; Z is vertical.
    Solid,
}

impl Domain {
    /// Space dimension of its meshes.
    pub fn dim(self) -> usize {
        match self {
            Self::Solid => 3,
            _ => 2,
        }
    }
    /// Index of the vertical coordinate, along which water depth is measured.
    pub fn vertical(self) -> usize {
        self.dim() - 1
    }
    pub(crate) fn check(self) -> EResult<()> {
        if let Self::PlaneStress { thickness } | Self::PlaneStrain { thickness } = self {
            finite(&[thickness], "Thickness")?;
            if thickness <= 0.0 {
                return Err(invalid("Thickness must be greater than zero."));
            }
        }
        Ok(())
    }
    /// Volume per unit of modeled area at a radius.
    fn depth(self, x: Real) -> Real {
        match self {
            Self::PlaneStress { thickness } | Self::PlaneStrain { thickness } => thickness,
            Self::Axisymmetric => 2.0 * std::f64::consts::PI * x,
            Self::Solid => 1.0,
        }
    }
}

/// One integration point of an element.
#[derive(Clone, Debug)]
pub(crate) struct Point {
    pub natural: [Real; 3],
    pub position: [Real; 3],
    pub n: Vec<Real>,
    /// Global gradients of the interpolation, 1/m.
    pub grad: Vec<[Real; 3]>,
    /// Volume that the point stands for, m³.
    pub volume: Real,
    /// Determinant of the Jacobian, without thickness.
    pub det: Real,
    /// 1/r, zero unless axisymmetric.
    pub inverse_radius: Real,
}

/// Determinant and inverse of the Jacobian; `inverse[i][j]` is ∂ξj/∂xi.
pub(crate) fn jacobian(
    coords: &[[Real; 3]],
    d: &[[Real; 3]],
    dim: usize,
) -> (Real, [[Real; 3]; 3]) {
    let mut j = [[0.0; 3]; 3];
    if dim == 2 {
        j[2][2] = 1.0;
    }
    for (x, d) in coords.iter().zip(d) {
        for a in 0..dim {
            for b in 0..dim {
                j[a][b] += d[a] * x[b];
            }
        }
    }
    let cofactor = |a: usize, b: usize| {
        let (p, q) = ((a + 1) % 3, (a + 2) % 3);
        let (r, s) = ((b + 1) % 3, (b + 2) % 3);
        j[p][r] * j[q][s] - j[p][s] * j[q][r]
    };
    let det = (0..3).map(|b| j[0][b] * cofactor(0, b)).sum::<Real>();
    (
        det,
        std::array::from_fn(|b| std::array::from_fn(|a| cofactor(a, b) / det)),
    )
}

fn interpolate(coords: &[[Real; 3]], n: &[Real]) -> [Real; 3] {
    std::array::from_fn(|k| coords.iter().zip(n).map(|(x, n)| x[k] * n).sum())
}

/// Checks the nodes of an element against its shape and domain.
pub(crate) fn check(cell: Cell, domain: Domain, coords: &[[Real; 3]]) -> EResult<()> {
    domain.check()?;
    if cell.dim() != domain.dim() {
        return Err(invalid(format!(
            "{cell:?} does not belong in this domain: plane cells need a plane or axisymmetric domain, and solid cells a solid one."
        )));
    }
    if coords.len() != cell.n_nodes() {
        return Err(invalid(format!(
            "{cell:?} needs {} nodes and has {}.",
            cell.n_nodes(),
            coords.len()
        )));
    }
    finite(coords.as_flattened(), "Coordinates")?;
    if domain.dim() == 2 && coords.iter().any(|x| x[2] != 0.0) {
        return Err(invalid("A two-dimensional mesh needs Z = 0 at every node."));
    }
    if domain == Domain::Axisymmetric && coords.iter().any(|x| x[0] < 0.0) {
        return Err(invalid(
            "An axisymmetric mesh needs X ≥ 0 at every node: X is the radius.",
        ));
    }
    Ok(())
}

/// Integration points of an element whose nodes passed [`check`].
pub(crate) fn points(
    cell: Cell,
    domain: Domain,
    coords: &[[Real; 3]],
    rule: &[Sample],
) -> EResult<Vec<Point>> {
    rule.iter()
        .map(|&(natural, weight)| {
            let shape = cell.shape(natural);
            let (det, inverse) = jacobian(coords, &shape.d, cell.dim());
            if det.is_nan() || det <= 0.0 {
                return Err(invalid(format!(
                    "{cell:?} is folded or its nodes are in the wrong order: list the corners counterclockwise (see Cell for the solid ones) and keep every corner angle below 180 degrees."
                )));
            }
            let position = interpolate(coords, &shape.n);
            let grad = shape
                .d
                .iter()
                .map(|d| {
                    std::array::from_fn(|i| (0..3).map(|j| inverse[i][j] * d[j]).sum::<Real>())
                })
                .collect();
            Ok(Point {
                natural,
                position,
                n: shape.n,
                grad,
                volume: weight * det * domain.depth(position[0]),
                det,
                inverse_radius: if domain == Domain::Axisymmetric {
                    1.0 / position[0]
                } else {
                    0.0
                },
            })
        })
        .collect()
}

/// One integration point of a face.
pub(crate) struct FacePoint {
    /// Interpolation of the nodes of the face, in their order.
    pub n: Vec<Real>,
    pub position: [Real; 3],
    /// Outward normal times the area that the point stands for, m².
    pub area: [Real; 3],
}

impl FacePoint {
    pub fn size(&self) -> Real {
        math::hypot(math::hypot(self.area[0], self.area[1]), self.area[2])
    }
}

/// Point of a face at parameters `[across, along]` in `[0, 1]`, with a weight in them. A side
/// in the plane uses only the first one. In a triangle `along` goes towards its third corner,
/// where the width across vanishes.
fn face_point(
    domain: Domain,
    coords: &[[Real; 3]],
    [across, along]: [Real; 2],
    weight: Real,
) -> FacePoint {
    let s = 2.0 * across - 1.0;
    let (shape, scale) = match coords.len() {
        2 => (
            Shape {
                n: vec![1.0 - across, across],
                d: vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            },
            1.0,
        ),
        3 => (
            Shape {
                n: vec![0.5 * s * (s - 1.0), 0.5 * s * (s + 1.0), 1.0 - s * s],
                d: [2.0 * s - 1.0, 2.0 * s + 1.0, -4.0 * s]
                    .map(|d| [d, 0.0, 0.0])
                    .to_vec(),
            },
            1.0,
        ),
        4 => (Cell::Quad4.shape([s, 2.0 * along - 1.0, 0.0]), 4.0),
        _ => {
            let width = 1.0 - along;
            (Cell::Tri6.shape([across * width, along, 0.0]), width)
        }
    };
    let position = interpolate(coords, &shape.n);
    let slope = |k: usize| {
        let d: Vec<Real> = shape.d.iter().map(|d| d[k]).collect();
        interpolate(coords, &d)
    };
    let t = slope(0);
    // Out of the plane, the other direction of a side is Z.
    let u = if domain.dim() == 2 {
        [0.0, 0.0, 1.0]
    } else {
        slope(1)
    };
    let w = weight * scale * domain.depth(position[0]);
    FacePoint {
        area: [
            (t[1] * u[2] - t[2] * u[1]) * w,
            (t[2] * u[0] - t[0] * u[2]) * w,
            (t[0] * u[1] - t[1] * u[0]) * w,
        ],
        n: shape.n,
        position,
    }
}

/// Gauss points of a segment of `[0, 1]`.
fn along_segment((start, end): (Real, Real)) -> impl Iterator<Item = (Real, Real)> {
    quadrature::line(4).into_iter().map(move |(s, w)| {
        (
            start + 0.5 * (1.0 + s) * (end - start),
            0.5 * w * (end - start),
        )
    })
}

/// Integration points of a face with nodes `coords`.
pub(crate) fn face_points(domain: Domain, coords: &[[Real; 3]]) -> Vec<FacePoint> {
    face_points_where(domain, coords, &[0.0, 1.0], |_| vec![(0.0, 1.0)])
}

/// Integration points of the part of a face below a level of the vertical coordinate.
/// The face is cut exactly where it crosses the level.
pub(crate) fn face_points_below(
    domain: Domain,
    coords: &[[Real; 3]],
    level: Real,
) -> Vec<FacePoint> {
    let up = domain.vertical();
    let height = |a: Real, b: Real| face_point(domain, coords, [a, b], 0.0).position[up] - level;
    // The width under the level changes its law where the level crosses the edges.
    let mut cuts = crossings(&|b| height(0.0, b));
    cuts.extend(crossings(&|b| height(1.0, b)));
    cuts.sort_by(Real::total_cmp);
    face_points_where(domain, coords, &cuts, |b| segments_below(&|a| height(a, b)))
}

/// Points over the segments `across` given at each position along the face, integrated piece
/// by piece between the `cuts`.
fn face_points_where(
    domain: Domain,
    coords: &[[Real; 3]],
    cuts: &[Real],
    across: impl Fn(Real) -> Vec<(Real, Real)>,
) -> Vec<FacePoint> {
    let along: Vec<(Real, Real)> = if domain.dim() == 2 {
        vec![(0.0, 1.0)]
    } else {
        cuts.windows(2)
            .flat_map(|w| along_segment((w[0], w[1])))
            .collect()
    };
    along
        .into_iter()
        .flat_map(|(b, wb)| {
            across(b)
                .into_iter()
                .flat_map(along_segment)
                .map(move |(a, wa)| ([a, b], wa * wb))
        })
        .map(|(at, w)| face_point(domain, coords, at, w))
        .collect()
}

/// Zeros in `[0, 1]` of a function that is at most quadratic, and both ends, in order.
fn crossings(height: &dyn Fn(Real) -> Real) -> Vec<Real> {
    // Coefficients of c0 + c1 a + c2 a² from three values.
    let (h0, hm, h1) = (height(0.0), height(0.5), height(1.0));
    let c2 = 2.0 * (h0 - 2.0 * hm + h1);
    let c1 = h1 - h0 - c2;
    let scale = h0.abs().max(hm.abs()).max(h1.abs());
    let mut cuts = vec![0.0, 1.0];
    if c2.abs() <= 1e-12 * scale {
        if c1 != 0.0 {
            cuts.push(-h0 / c1);
        }
    } else {
        let disc = c1 * c1 - 4.0 * c2 * h0;
        if disc > 0.0 {
            let q = -0.5 * (c1 + if c1 < 0.0 { -1.0 } else { 1.0 } * math::sqrt(disc));
            cuts.push(q / c2);
            if q != 0.0 {
                cuts.push(h0 / q);
            }
        }
    }
    cuts.retain(|c| (0.0..=1.0).contains(c));
    cuts.sort_by(Real::total_cmp);
    cuts
}

/// Parts of `[0, 1]` where a function that is at most quadratic is negative.
fn segments_below(height: &dyn Fn(Real) -> Real) -> Vec<(Real, Real)> {
    crossings(height)
        .windows(2)
        .map(|w| (w[0], w[1]))
        .filter(|&(a, b)| b > a && height(0.5 * (a + b)) < 0.0)
        .collect()
}
