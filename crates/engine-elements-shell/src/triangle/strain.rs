//! Strain-displacement rows, stiffness, resultants, and mass, in local axes.
//!
//! A point is given by its three linear shapes h, which are also its area coordinates.
use super::{next, plane::Plane};
use crate::{
    matrices::{add_eccentric, dot, solve},
    section::{Plane as Material, Section},
};
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::{EResult, Real};

pub(crate) type Vector = [Real; 18];
pub(crate) type Matrix = [Vector; 18];

pub(crate) const CENTER: [Real; 3] = [1.0 / 3.0; 3];
pub(crate) const CORNERS: [[Real; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
/// Midpoints of the sides: with a third of the area each, exact for quadratics.
const MIDPOINTS: [[Real; 3]; 3] = [[0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5]];

/// Part of the cubic deflection of a beam, along a side, that a pair of normal rotations
/// moves. With 3/2 a rectangle made of two triangles bends exactly.
pub(super) const SIDE_BENDING: Real = 1.5;

/// Everything that gives the strains of a triangle for its local displacements.
pub(crate) struct Strains {
    moduli: [[Real; 9]; 9],
    area: Real,
    /// Mean membrane strain, and curvature of the linear rotations.
    mean: [Vector; 6],
    /// Membrane strain of each corner minus the mean; linear between corners.
    bending: [[Vector; 3]; 3],
    /// Part of the energy of `bending` that the stiffness takes.
    bending_energy: Real,
    /// Shear strain along each side times its length, without the internal modes.
    side_shear: [Vector; 3],
    /// The same with them, for unit values without them.
    relaxed: [[Real; 3]; 3],
    modes: Modes,
    /// Membrane strains that go with the curvature of the modes; see [`Section`].
    follow: Option<Material>,
}

impl Strains {
    pub fn new(section: &Section, plane: &Plane, straight: [bool; 3]) -> EResult<Self> {
        let moduli = section.moduli;
        let (mean, in_plane) = membrane(plane, straight);
        let modes = Modes::new(plane);
        // The internal modes take the values of least energy. Their curvature has no mean,
        // so only the shear joins them to the nodes.
        // In a section with coupling they stretch the plane of the nodes as well, so that they
        // cause no membrane force and only the bending about the centroid resists them.
        let bending = match &section.follow {
            None => moduli,
            Some(follow) => {
                let mut reduced = moduli;
                for i in 0..3 {
                    for j in 0..3 {
                        let coupled = (0..3).map(|k| moduli[3 + i][k] * follow[k][j]);
                        reduced[3 + i][3 + j] += coupled.sum::<Real>();
                    }
                }
                reduced
            }
        };
        let (mut soft, mut total) = ([[0.0; 3]; 3], [[0.0; 3]; 3]);
        for h in MIDPOINTS {
            let (curvature, shear) = (modes.curvature(h), modes.shear(h));
            for i in 0..3 {
                for j in 0..3 {
                    let bend = work(&bending, 3, &curvature, i, j);
                    soft[i][j] += bend;
                    total[i][j] += bend + work(&moduli, 6, &shear, i, j);
                }
            }
        }
        Ok(Self {
            moduli,
            area: plane.area,
            mean,
            bending: in_plane,
            bending_energy: ((1.0 - 4.0 * section.poisson_squared) / 2.0).max(0.01),
            side_shear: side_shear(plane),
            relaxed: solve(total, soft)?,
            modes,
            follow: section.follow,
        })
    }

    /// Rows of the eight strains at a point, with `bending` times a factor.
    fn rows(&self, h: [Real; 3], factor: Real) -> [Vector; 8] {
        let mut rows = [[0.0; 18]; 8];
        rows[..6].copy_from_slice(&self.mean);
        for (h, corner) in h.iter().zip(&self.bending) {
            for (row, bending) in rows.iter_mut().zip(corner) {
                add(row, bending, factor * h);
            }
        }
        let (curvature, shear) = (self.modes.curvature(h), self.modes.shear(h));
        for (side, nodal) in self.side_shear.iter().enumerate() {
            for mode in 0..3 {
                let left = self.relaxed[mode][side];
                let amplitude = if mode == side { left - 1.0 } else { left };
                for i in 0..3 {
                    add(&mut rows[3 + i], nodal, curvature[i][mode] * amplitude);
                }
                if let Some(follow) = &self.follow {
                    for (row, follow) in rows.iter_mut().zip(follow) {
                        let strain: Real = (0..3).map(|i| follow[i] * curvature[i][mode]).sum();
                        add(row, nodal, strain * amplitude);
                    }
                }
                for i in 0..2 {
                    add(&mut rows[6 + i], nodal, shear[i][mode] * left);
                }
            }
        }
        rows
    }

    pub fn stiffness(&self) -> Matrix {
        let mut k = [[0.0; 18]; 18];
        let factor = math::sqrt(self.bending_energy);
        for h in MIDPOINTS {
            let rows = self.rows(h, factor);
            let forces: [Vector; 8] = std::array::from_fn(|i| {
                std::array::from_fn(|n| (0..8).map(|j| self.moduli[i][j] * rows[j][n]).sum())
            });
            for (row, force) in rows.iter().zip(&forces) {
                for (i, target) in k.iter_mut().enumerate() {
                    let left = row[i] * self.area / 3.0;
                    for (sum, right) in target.iter_mut().zip(force) {
                        *sum += left * right;
                    }
                }
            }
        }
        k
    }

    /// Nodal forces that do the work of constant forces and moments. The strains that change
    /// inside the element have no mean, so only the mean ones count.
    pub fn constant_work(&self, resultants: &[Real; 9]) -> Vector {
        let mut out = [0.0; 18];
        for (row, value) in self.mean.iter().zip(resultants) {
            add(&mut out, row, value * self.area);
        }
        out
    }

    /// Mean membrane forces for unit displacements.
    pub fn mean_forces(&self) -> [Vector; 3] {
        std::array::from_fn(|i| {
            let mut out = [0.0; 18];
            for (row, modulus) in self.mean.iter().zip(&self.moduli[i]) {
                add(&mut out, row, *modulus);
            }
            out
        })
    }

    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]` at a point.
    pub fn resultants(&self, h: [Real; 3], u: &Vector) -> [Real; 8] {
        let strain = self.rows(h, 1.0).map(|row| dot(&row, u));
        std::array::from_fn(|i| dot(&self.moduli[i][..8], &strain))
    }
}

/// Mean membrane strain with the linear curvature, and strains of in-plane bending.
///
/// The mean comes from the displacement of the sides: linear, plus the bulge that the
/// normal rotations of its ends give to a side that is not `straight`. The bending comes
/// from the rotations minus that of the linear displacements.
fn membrane(plane: &Plane, straight: [bool; 3]) -> ([Vector; 6], [[Vector; 3]; 3]) {
    let (s, area) = (&plane.sides, plane.area);
    let mut mean = [[0.0; 18]; 6];
    let mut turn = [0.0; 18];
    for (i, [dx, dy]) in plane.gradients().into_iter().enumerate() {
        let at = 6 * i;
        mean[0][at] = dx;
        mean[1][at + 1] = dy;
        mean[2][at] = dy;
        mean[2][at + 1] = dx;
        mean[3][at + 4] = dx;
        mean[4][at + 3] = -dy;
        mean[5][at + 4] = dy;
        mean[5][at + 3] = -dx;
        turn[at] = -dy / 2.0;
        turn[at + 1] = dx / 2.0;
    }
    for k in (0..3).filter(|k| !straight[*k]) {
        let ([x, y], end) = (s[k], next(k)[0]);
        let bulge = SIDE_BENDING / (12.0 * area);
        for (row, value) in [y * y, x * x, -2.0 * x * y].into_iter().enumerate() {
            mean[row][6 * end + 5] += bulge * value;
            mean[row][6 * k + 5] -= bulge * value;
        }
    }
    // Strain tensors that stretch one side and leave the other two as they are.
    let stretch: [[Real; 3]; 3] = std::array::from_fn(|k| {
        let ([x1, y1], [x2, y2]) = (s[next(k)[0]], s[next(k)[1]]);
        [-y1 * y2, -x1 * x2, x1 * y2 + x2 * y1].map(|v| v / (4.0 * area))
    });
    let bending = std::array::from_fn(|c| {
        let [n, p] = next(c);
        // Rotations of the nodes c, n, p that stretch the sides c-n, n-p, and p-c.
        let sides = [
            (stretch[c], [1.0, 2.0, 1.0]),
            (stretch[n], [0.0, 1.0, -1.0]),
            (stretch[p], [-1.0, -1.0, -2.0]),
        ];
        std::array::from_fn(|row| {
            let mut out = [0.0; 18];
            for (stretch, weights) in &sides {
                for (node, weight) in [c, n, p].into_iter().zip(weights) {
                    let value = stretch[row] * weight;
                    out[6 * node + 5] += value;
                    add(&mut out, &turn, -value);
                }
            }
            out
        })
    });
    (mean, bending)
}

/// Rows of w_b − w_a + side·(β_a + β_b)/2 for each side a-b, with β = (θy, −θx).
fn side_shear(plane: &Plane) -> [Vector; 3] {
    std::array::from_fn(|k| {
        let ([x, y], end) = (plane.sides[k], next(k)[0]);
        let mut row = [0.0; 18];
        row[6 * k + 2] = -1.0;
        row[6 * end + 2] = 1.0;
        for node in [k, end] {
            row[6 * node + 3] = -y / 2.0;
            row[6 * node + 4] = x / 2.0;
        }
        row
    })
}

/// One rotation mode per side, along it and quadratic, zero at the nodes and the other two
/// sides. Its unit value adds one to the shear strain of the side times its length.
struct Modes {
    sides: [[Real; 2]; 3],
    gradients: [[Real; 2]; 3],
    area: Real,
}

impl Modes {
    fn new(plane: &Plane) -> Self {
        Self {
            sides: plane.sides,
            gradients: plane.gradients(),
            area: plane.area,
        }
    }

    /// Curvatures `[κx, κy, κxy]` of each mode, without their mean: a constant moment does
    /// no work on them, whatever the element at the other side.
    fn curvature(&self, h: [Real; 3]) -> [[Real; 3]; 3] {
        let mut rows = [[0.0; 3]; 3];
        for k in 0..3 {
            let ([x, y], end) = (self.sides[k], next(k)[0]);
            let scale = 6.0 / (x * x + y * y);
            let [dx, dy]: [Real; 2] = std::array::from_fn(|axis| {
                scale
                    * ((h[k] - CENTER[k]) * self.gradients[end][axis]
                        + (h[end] - CENTER[end]) * self.gradients[k][axis])
            });
            rows[0][k] = dx * x;
            rows[1][k] = dy * y;
            rows[2][k] = dy * x + dx * y;
        }
        rows
    }

    /// Shear strains `[γx, γy]` for unit values along each side. Each corner has those of
    /// its two sides, and they are linear between corners.
    fn shear(&self, h: [Real; 3]) -> [[Real; 3]; 2] {
        let mut rows = [[0.0; 3]; 2];
        for (corner, h) in h.iter().enumerate() {
            let before = next(corner)[1];
            let (out, back) = (self.sides[corner], self.sides[before]);
            let scale = h / (2.0 * self.area);
            rows[0][corner] -= scale * back[1];
            rows[0][before] += scale * out[1];
            rows[1][corner] += scale * back[0];
            rows[1][before] -= scale * out[0];
        }
        rows
    }
}

/// Work per area between the modes i and j, whose strains start at row `at` of the moduli.
fn work<const N: usize>(
    moduli: &[[Real; 9]; 9],
    at: usize,
    strain: &[[Real; 3]; N],
    i: usize,
    j: usize,
) -> Real {
    let row = |a: usize| (0..N).map(move |b| moduli[at + a][at + b] * strain[b][j]);
    (0..N).map(|a| strain[a][i] * row(a).sum::<Real>()).sum()
}

fn add(row: &mut Vector, other: &Vector, factor: Real) {
    for (sum, v) in row.iter_mut().zip(other) {
        *sum += factor * v;
    }
}

/// Local Kg of the mean membrane forces: their work on the products of the gradients of
/// the three displacements, taken linear.
pub(crate) fn geometric(plane: &Plane, forces: [Real; 8]) -> Matrix {
    let [nx, ny, nxy] = [forces[0], forces[1], forces[2]].map(|n| n * plane.area);
    let d = plane.gradients();
    let mut kg = [[0.0; 18]; 18];
    for i in 0..3 {
        for j in 0..3 {
            let value =
                d[i][0] * (nx * d[j][0] + nxy * d[j][1]) + d[i][1] * (nxy * d[j][0] + ny * d[j][1]);
            for axis in 0..3 {
                kg[6 * i + axis][6 * j + axis] = value;
            }
        }
    }
    kg
}

/// Global mass, with the linear shapes and the criteria of the four-node shell. Lumped:
/// translations only. Consistent: also the rotary inertia of the thickness.
pub(crate) fn mass(section: &Section, plane: &Plane, kind: MassKind) -> Matrix {
    let whole = section.mass * plane.area;
    let rotary = whole * section.inertia_thickness * section.inertia_thickness / 12.0;
    let mut m = [[0.0; 18]; 18];
    for i in 0..3 {
        if kind == MassKind::Lumped {
            for axis in 0..3 {
                m[6 * i + axis][6 * i + axis] = whole / 3.0;
            }
            continue;
        }
        for j in 0..3 {
            let product = if i == j { 1.0 / 6.0 } else { 1.0 / 12.0 };
            for axis in 0..3 {
                m[6 * i + axis][6 * j + axis] = whole * product;
            }
            for axis in 3..5 {
                m[6 * i + axis][6 * j + axis] = rotary * product;
            }
            let eccentric = section.first_moment * plane.area * product;
            if eccentric != 0.0 {
                add_eccentric(&mut m, [i, j], eccentric);
            }
        }
    }
    // The lumped mass is the same in every direction.
    if kind == MassKind::Lumped {
        m
    } else {
        plane.global_matrix(&m)
    }
}
