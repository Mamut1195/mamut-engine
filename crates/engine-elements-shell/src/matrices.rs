//! Strain-displacement rows, condensed stiffness, resultants, and mass, in local axes.
use crate::{
    geometry::{Geometry, Point},
    Shell,
};
use engine_contracts::MassKind;
use engine_core::{EResult, EngineError, Real};

pub(crate) type Vector = [Real; 24];
pub(crate) type Matrix = [Vector; 24];
/// Amplitudes of the incompatible modes 1−r² and 1−s²: `[u₁, v₁, u₂, v₂]`.
type Modes = [Real; 4];

/// Rows of one point: 3 membrane, 3 bending, 2 shear, and the normal rotation.
struct Rows {
    nodal: [Vector; 9],
    /// Membrane rows and normal rotation of the incompatible modes.
    modes: [Modes; 9],
}

/// Strain along r (or s) at the midpoint of a side: w,ᵣ + β·x,ᵣ with β = (θy, −θx).
fn side_shear(g: &Geometry, natural: [Real; 2], direction: usize) -> Vector {
    let (n, d) = crate::geometry::shape(natural);
    let d = d[direction];
    let tangent: [Real; 2] =
        std::array::from_fn(|a| d.iter().zip(&g.plane).map(|(d, p)| d * p[a]).sum());
    let mut row = [0.0; 24];
    for i in 0..4 {
        row[6 * i + 2] = d[i];
        row[6 * i + 3] = -n[i] * tangent[1];
        row[6 * i + 4] = n[i] * tangent[0];
    }
    row
}

/// Gradients `[∂x, ∂y]` of the two incompatible modes.
///
/// With the Jacobian of the center they integrate to zero, so a constant strain does no
/// work on these modes: the patch test holds for any quadrilateral.
fn mode_gradients(p: &Point, center: &Point) -> [[Real; 2]; 2] {
    let ratio = center.area / p.area;
    let slopes = p.natural.map(|x| -2.0 * x);
    std::array::from_fn(|m| center.inverse.map(|row| ratio * row[m] * slopes[m]))
}

fn rows(p: &Point, center: &Point, sides: &[Vector; 4]) -> Rows {
    let mut nodal = [[0.0; 24]; 9];
    for i in 0..4 {
        let ([dx, dy], at) = ([p.dx[0][i], p.dx[1][i]], 6 * i);
        nodal[0][at] = dx;
        nodal[1][at + 1] = dy;
        nodal[2][at] = dy;
        nodal[2][at + 1] = dx;
        nodal[3][at + 4] = dx;
        nodal[4][at + 3] = -dy;
        nodal[5][at + 4] = dy;
        nodal[5][at + 3] = -dx;
        // θz − (v,x − u,y)/2.
        nodal[8][at] = dy / 2.0;
        nodal[8][at + 1] = -dx / 2.0;
        nodal[8][at + 5] = p.n[i];
    }
    let [r, s] = p.natural;
    for k in 0..24 {
        let along_r = (1.0 - s) / 2.0 * sides[0][k] + (1.0 + s) / 2.0 * sides[1][k];
        let along_s = (1.0 - r) / 2.0 * sides[2][k] + (1.0 + r) / 2.0 * sides[3][k];
        nodal[6][k] = p.inverse[0][0] * along_r + p.inverse[0][1] * along_s;
        nodal[7][k] = p.inverse[1][0] * along_r + p.inverse[1][1] * along_s;
    }
    let mut modes = [[0.0; 4]; 9];
    for (m, [dx, dy]) in mode_gradients(p, center).into_iter().enumerate() {
        modes[0][2 * m] = dx;
        modes[1][2 * m + 1] = dy;
        modes[2][2 * m] = dy;
        modes[2][2 * m + 1] = dx;
        modes[8][2 * m] = dy / 2.0;
        modes[8][2 * m + 1] = -dx / 2.0;
    }
    Rows { nodal, modes }
}

/// Elastic moduli per area, symmetric 9×9: membrane, bending, shear, and normal rotation.
pub(crate) fn moduli(shell: &Shell) -> [[Real; 9]; 9] {
    let (t, nu) = (shell.thickness, shell.nu);
    let plane = shell.e / (1.0 - nu * nu);
    let shear = shell.e / (2.0 * (1.0 + nu));
    let mut d = [[0.0; 9]; 9];
    for (at, scale) in [(0, t), (3, t * t * t / 12.0)] {
        d[at][at] = plane * scale;
        d[at + 1][at + 1] = plane * scale;
        d[at][at + 1] = nu * plane * scale;
        d[at + 1][at] = nu * plane * scale;
        d[at + 2][at + 2] = shear * scale;
    }
    d[6][6] = 5.0 / 6.0 * shear * t;
    d[7][7] = d[6][6];
    d[8][8] = shear * t;
    d
}

/// Stiffness without the incompatible modes, and how to recover them.
pub(crate) struct Condensed {
    pub stiffness: Matrix,
    /// Amplitudes of the modes for unit nodal displacements.
    modes: [Vector; 4],
    points: [Rows; 4],
}

impl Condensed {
    pub fn new(shell: &Shell, g: &Geometry) -> EResult<Self> {
        let sides = [
            side_shear(g, [0.0, -1.0], 0),
            side_shear(g, [0.0, 1.0], 0),
            side_shear(g, [-1.0, 0.0], 1),
            side_shear(g, [1.0, 0.0], 1),
        ];
        let center = g.point([0.0, 0.0]);
        let gauss = g.gauss();
        let points = gauss.each_ref().map(|p| rows(p, &center, &sides));
        let d = moduli(shell);
        let mut stiffness = [[0.0; 24]; 24];
        let mut coupling = [[0.0; 24]; 4];
        let mut internal = [[0.0; 4]; 4];
        for (p, rows) in gauss.iter().zip(&points) {
            let db: [Vector; 9] = std::array::from_fn(|i| {
                std::array::from_fn(|k| (0..9).map(|j| d[i][j] * rows.nodal[j][k]).sum::<Real>())
            });
            for row in 0..9 {
                for (i, target) in stiffness.iter_mut().enumerate() {
                    let left = rows.nodal[row][i] * p.area;
                    if left != 0.0 {
                        for (sum, right) in target.iter_mut().zip(&db[row]).take(i + 1) {
                            *sum += left * right;
                        }
                    }
                }
                for m in 0..4 {
                    let left = rows.modes[row][m] * p.area;
                    for (sum, right) in coupling[m].iter_mut().zip(&db[row]) {
                        *sum += left * right;
                    }
                    for (n, sum) in internal[m].iter_mut().enumerate() {
                        *sum += left * (0..9).map(|j| d[row][j] * rows.modes[j][n]).sum::<Real>();
                    }
                }
            }
        }
        let modes = solve(internal, coupling)?.map(|row| row.map(|v| -v));
        for i in 0..24 {
            for j in 0..=i {
                stiffness[i][j] += (0..4).map(|m| coupling[m][i] * modes[m][j]).sum::<Real>();
                stiffness[j][i] = stiffness[i][j];
            }
        }
        Ok(Self {
            stiffness,
            modes,
            points,
        })
    }

    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]` at the Gauss points.
    pub fn resultants(&self, shell: &Shell, u: &Vector) -> [[Real; 8]; 4] {
        let d = moduli(shell);
        let amplitude = self.modes.map(|row| dot(&row, u));
        self.points.each_ref().map(|p| {
            let strain: [Real; 9] =
                std::array::from_fn(|i| dot(&p.nodal[i], u) + dot(&p.modes[i], &amplitude));
            std::array::from_fn(|i| dot(&d[i], &strain))
        })
    }
}

/// Local Kg for the membrane forces that `reference` produces: the work of N on the
/// products of the gradients of the three displacements.
pub(crate) fn geometric(shell: &Shell, g: &Geometry, reference: &Vector) -> EResult<Matrix> {
    let condensed = Condensed::new(shell, g)?;
    let forces = condensed.resultants(shell, reference);
    let center = g.point([0.0, 0.0]);
    let mut kg = [[0.0; 24]; 24];
    for (p, force) in g.gauss().iter().zip(&forces) {
        let [nx, ny, nxy] = [force[0], force[1], force[2]].map(|n| n * p.area);
        let bubbles = mode_gradients(p, &center);
        for axis in 0..3 {
            let [dx, dy]: [Vector; 2] = std::array::from_fn(|along| {
                let mut row = [0.0; 24];
                for i in 0..4 {
                    row[6 * i + axis] = p.dx[along][i];
                }
                // The modes only move the shell in its plane.
                if axis < 2 {
                    for (m, gradient) in bubbles.iter().enumerate() {
                        for (sum, a) in row.iter_mut().zip(&condensed.modes[2 * m + axis]) {
                            *sum += gradient[along] * a;
                        }
                    }
                }
                row
            });
            for (i, row) in kg.iter_mut().enumerate() {
                let (a, b) = (nx * dx[i] + nxy * dy[i], nxy * dx[i] + ny * dy[i]);
                for (j, sum) in row.iter_mut().enumerate() {
                    *sum += a * dx[j] + b * dy[j];
                }
            }
        }
    }
    Ok(kg)
}

/// Global mass. Lumped: translations only. Consistent: also the rotary inertia of the
/// thickness; the normal rotation has none.
pub(crate) fn mass(shell: &Shell, g: &Geometry, kind: MassKind) -> Matrix {
    let density = shell.density * shell.thickness;
    let rotary = density * shell.thickness * shell.thickness / 12.0;
    let mut m = [[0.0; 24]; 24];
    for p in g.gauss() {
        for i in 0..4 {
            if kind == MassKind::Lumped {
                for axis in 0..3 {
                    m[6 * i + axis][6 * i + axis] += density * p.n[i] * p.area;
                }
                continue;
            }
            for j in 0..4 {
                let product = p.n[i] * p.n[j] * p.area;
                for axis in 0..3 {
                    m[6 * i + axis][6 * j + axis] += density * product;
                }
                for axis in 3..5 {
                    m[6 * i + axis][6 * j + axis] += rotary * product;
                }
            }
        }
    }
    // The lumped mass is the same in every direction and acts at the nodes.
    if kind == MassKind::Lumped {
        m
    } else {
        g.global_matrix(&m)
    }
}

pub(crate) fn dot(a: &[Real], b: &[Real]) -> Real {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// Solves the positive definite system of the N internal modes by elimination.
pub(crate) fn solve<const N: usize, const C: usize>(
    mut a: [[Real; N]; N],
    mut b: [[Real; C]; N],
) -> EResult<[[Real; C]; N]> {
    for k in 0..N {
        let pivot = a[k][k];
        if pivot <= 0.0 || !pivot.is_finite() {
            return Err(EngineError::new(
                "ENG-E-0008",
                "Shell: the stiffness of the internal modes is not positive.",
            ));
        }
        for i in 0..N {
            if i == k {
                continue;
            }
            let factor = a[i][k] / pivot;
            let (row, right) = (a[k], b[k]);
            for (v, r) in a[i].iter_mut().zip(row) {
                *v -= factor * r;
            }
            for (v, r) in b[i].iter_mut().zip(right) {
                *v -= factor * r;
            }
        }
    }
    for (k, row) in b.iter_mut().enumerate() {
        for v in row.iter_mut() {
            *v /= a[k][k];
        }
    }
    Ok(b)
}
