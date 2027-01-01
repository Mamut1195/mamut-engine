//! The four-node shell with any law of forces and moments in its points: the balance of the
//! internal modes, the condensed tangent, and the work of the membrane forces on the slopes.
//!
//! Derivations in `provenance/ENG-ELM-018.md`.
use crate::geometry::Geometry;
use crate::matrices::{dot, mode_gradients, solve, Matrix, Modes, Rows, Vector};
use crate::section::FreeStrain;
use crate::{finite, size, spread, Shell};
use engine_contracts::{ElementResponse, SurfacePoint};
use engine_core::{EResult, EngineError, Real};
use engine_linalg::DMat;
use std::borrow::Cow;

/// Iterations of the internal modes of one element.
const MAX_ITERATIONS: usize = 200;
/// Those that try the tangent. Later ones only take the steady stiffness, which cannot go round
/// the same cracks.
const WITH_TANGENT: usize = 20;
/// Changes of length of one correction of them.
const MAX_CUTS: usize = 8;
/// Unbalanced force of the modes over the sum of what balances.
const TOLERANCE: Real = 1e-10;
/// Rounding of the force of a strain in second order over that of its parts: an element that
/// turns as a solid has nothing else.
const ROUNDING: Real = 1e-14;

/// Resultants `[N, M]` and tangent at a point.
pub(crate) struct Point {
    pub force: [Real; 6],
    pub tangent: [[Real; 6]; 6],
    /// Never negative: the tangent, or what follows the section where it softens.
    pub steady: [[Real; 6]; 6],
}

/// Law of forces and moments per width.
pub(crate) trait PointSection {
    /// Values of the history of one point.
    fn state_len(&self) -> usize;
    /// Response to `[ε, κ]` from the accepted history.
    fn respond(&self, strain: &[Real; 6], committed: &[Real], trial: &mut [Real])
        -> EResult<Point>;
}

/// One element at its nodes. Its history is that of the four points and the amplitudes of the
/// internal modes.
pub(crate) struct Quad<'a, S> {
    g: Geometry,
    section: S,
    /// At rest. Transverse shear and the tie of the normal rotation always follow them.
    moduli: &'a [[Real; 9]; 9],
    second_order: bool,
    /// Strain without stress, if there is any.
    free: Option<FreeStrain>,
}

/// Gradients `[∂x, ∂y]` of the shapes of the nodes and of the internal modes at a point.
struct Slopes {
    nodes: [[Real; 4]; 2],
    modes: [[Real; 2]; 2],
}

impl Slopes {
    /// Gradients of the three displacements.
    fn of(&self, u: &Vector, modes: &Modes) -> [[Real; 2]; 3] {
        std::array::from_fn(|axis| {
            std::array::from_fn(|along| {
                let nodes = self.nodes[along].iter().enumerate();
                let mut sum: Real = nodes.map(|(i, d)| d * u[6 * i + axis]).sum();
                // The modes only move the shell in its plane.
                if axis < 2 {
                    let own = self.modes.iter().enumerate();
                    sum += own
                        .map(|(m, d)| d[along] * modes[2 * m + axis])
                        .sum::<Real>();
                }
                sum
            })
        })
    }

    /// Adds the derivative of the products of gradients to the membrane rows.
    fn add_to(&self, rows: &mut Rows, slopes: &[[Real; 2]; 3]) {
        for (axis, [sx, sy]) in slopes.iter().enumerate() {
            let turned = |dx: Real, dy: Real| [sx * dx, sy * dy, sx * dy + sy * dx];
            for i in 0..4 {
                let parts = turned(self.nodes[0][i], self.nodes[1][i]);
                for (row, part) in rows.nodal.iter_mut().zip(parts) {
                    row[6 * i + axis] += part;
                }
            }
            if axis < 2 {
                for (m, [dx, dy]) in self.modes.iter().enumerate() {
                    for (row, part) in rows.modes.iter_mut().zip(turned(*dx, *dy)) {
                        row[2 * m + axis] += part;
                    }
                }
            }
        }
    }
}

/// The four Gauss points for some amplitudes of the internal modes.
#[derive(Default)]
struct Balance {
    stresses: [[Real; 9]; 4],
    /// Tangent and steady moduli of each point, and the stiffness of the modes with each.
    moduli: [[[[Real; 9]; 9]; 4]; 2],
    internal: [[[Real; 4]; 4]; 2],
    /// Unbalanced force of the modes, and the sum of what balances.
    left: Modes,
    scale: Real,
}

impl Balance {
    fn settled(&self) -> bool {
        self.left.iter().all(|v| v.abs() <= TOLERANCE * self.scale)
    }
}

/// Work of the membrane forces `[Nx, Ny, Nxy]` on two pairs of gradients.
fn work(force: &[Real], [ax, ay]: [Real; 2], [bx, by]: [Real; 2]) -> Real {
    ax * (force[0] * bx + force[2] * by) + ay * (force[2] * bx + force[1] * by)
}

/// Strains that make the stress `row`: the shear across the thickness and the tie of the normal
/// rotation are apart from the rest.
fn coupled(row: usize) -> std::ops::Range<usize> {
    if row < 6 {
        0..6
    } else {
        6..9
    }
}

impl<'a, S: PointSection> Quad<'a, S> {
    pub fn new(g: Geometry, section: S, moduli: &'a [[Real; 9]; 9], second_order: bool) -> Self {
        Self {
            g,
            section,
            moduli,
            second_order,
            free: None,
        }
    }

    /// The same element with a strain that makes no stress: the section only sees the rest.
    pub fn with_free(mut self, free: Option<FreeStrain>) -> Self {
        self.free = free;
        self
    }

    /// Local displacements, less those of the rigid arms that the free strain makes longer.
    fn moved(&self, u_e: &[Real]) -> Vector {
        let mut u = self.g.local_vector(u_e);
        if let Some(free) = &self.free {
            for (u, arm) in u.iter_mut().zip(self.g.longer_arms(free.arm_rate())) {
                *u -= arm;
            }
        }
        u
    }

    /// The part of a strain that makes stress.
    fn stressed(&self, strain: &[Real; 9]) -> [Real; 6] {
        let free = self.free.map_or([0.0; 6], |free| free.components());
        std::array::from_fn(|i| strain[i] - free[i])
    }

    fn state_len(&self) -> usize {
        4 * self.section.state_len() + 4
    }

    fn split<'b>(&self, committed: &'b [Real]) -> EResult<(&'b [Real], Modes)> {
        size(committed, self.state_len())?;
        let (points, modes) = committed.split_at(4 * self.section.state_len());
        let mut start = [0.0; 4];
        start.copy_from_slice(modes);
        Ok((points, start))
    }

    /// Gradients at the points, if they count.
    fn slopes(&self) -> Option<[Slopes; 4]> {
        self.second_order.then(|| {
            let center = self.g.point([0.0, 0.0]);
            self.g.gauss().map(|p| Slopes {
                modes: mode_gradients(&p, &center),
                nodes: p.dx,
            })
        })
    }

    /// Strain `[ε, κ, γ, θz]` of a point and its derivative.
    fn strain<'b>(
        rows: &'b Rows,
        slopes: Option<&Slopes>,
        u: &Vector,
        modes: &Modes,
    ) -> ([Real; 9], Cow<'b, Rows>) {
        let mut strain =
            std::array::from_fn(|i| dot(&rows.nodal[i], u) + dot(&rows.modes[i], modes));
        let Some(slopes) = slopes else {
            return (strain, Cow::Borrowed(rows));
        };
        let own = slopes.of(u, modes);
        for [x, y] in own {
            strain[0] += 0.5 * x * x;
            strain[1] += 0.5 * y * y;
            strain[2] += x * y;
        }
        let mut rows = rows.clone();
        slopes.add_to(&mut rows, &own);
        (strain, Cow::Owned(rows))
    }

    /// Strains `[ε, κ, γ, θz]` of the four points for the accepted history, with the free one.
    fn strains(&self, u_e: &[Real], committed: &[Real]) -> EResult<[[Real; 9]; 4]> {
        size(u_e, 24)?;
        let u = self.moved(u_e);
        let (_, modes) = self.split(committed)?;
        let slopes = self.slopes();
        let rows = Rows::of(&self.g);
        Ok(std::array::from_fn(|i| {
            let slopes = slopes.as_ref().map(|s| &s[i]);
            Self::strain(&rows[i], slopes, &u, &modes).0
        }))
    }

    /// Strains `[ε, κ]` of the four points that make stress, for the accepted history.
    pub fn stressed_strains(&self, u_e: &[Real], committed: &[Real]) -> EResult<[[Real; 6]; 4]> {
        let strains = self.strains(u_e, committed)?;
        Ok(strains.map(|strain| self.stressed(&strain)))
    }

    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]` at the center and the corners, as
    /// `SurfaceElement::recover_surface`, for the accepted history.
    pub fn recover(&self, u_e: &[Real], committed: &[Real]) -> EResult<Vec<SurfacePoint>> {
        let strains = self.strains(u_e, committed)?;
        let (histories, _) = self.split(committed)?;
        let width = self.section.state_len();
        let mut trial = vec![0.0; width];
        let mut sampled = [[0.0; 8]; 4];
        for (i, strain) in strains.iter().enumerate() {
            let own = self.stressed(strain);
            let history = &histories[i * width..][..width];
            let point = self.section.respond(&own, history, &mut trial)?;
            sampled[i][..6].copy_from_slice(&point.force);
            sampled[i][6] = self.elastic(6, strain);
            sampled[i][7] = self.elastic(7, strain);
        }
        spread(&sampled)
    }

    /// Transverse shear force, or moment of the tie of the normal rotation.
    fn elastic(&self, row: usize, strain: &[Real; 9]) -> Real {
        (6..9).map(|j| self.moduli[row][j] * strain[j]).sum()
    }

    /// Force, tangent, and history with the internal modes in balance.
    pub fn respond(&self, u_e: &[Real], committed: &[Real]) -> EResult<ElementResponse> {
        Ok(self.respond_along(u_e, committed, None)?.0)
    }

    /// [`Self::respond`], and the derivative of the force along a change of the free strain.
    pub fn respond_along(
        &self,
        u_e: &[Real],
        committed: &[Real],
        rate: Option<&FreeStrain>,
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        self.condensed(u_e, committed, committed, false, rate)
    }

    /// Stiffness with the steady moduli of the points in the balance that [`Self::respond`]
    /// found, whose history is `trial`.
    pub fn steady_tangent(
        &self,
        u_e: &[Real],
        committed: &[Real],
        trial: &[Real],
    ) -> EResult<DMat> {
        Ok(self.condensed(u_e, committed, trial, true, None)?.0.tangent)
    }

    /// The internal modes start from those of the history `near`.
    fn condensed(
        &self,
        u_e: &[Real],
        committed: &[Real],
        near: &[Real],
        steady: bool,
        rate: Option<&FreeStrain>,
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        size(u_e, 24)?;
        let g = &self.g;
        let u = self.moved(u_e);
        let (histories, _) = self.split(committed)?;
        let (_, mut modes) = self.split(near)?;
        let width = self.section.state_len();
        let gauss = g.gauss();
        let rows = Rows::of(g);
        let slopes = self.slopes();
        let slopes = |i: usize| slopes.as_ref().map(|s| &s[i]);
        let mut trial = vec![0.0; self.state_len()];
        let pull = |stress: &[Real; 9], rows: &Rows, m: usize| -> Real {
            (0..9).map(|i| rows.modes[i][m] * stress[i]).sum()
        };
        let rest = |out: &mut [[Real; 4]; 4], d: &[[Real; 9]; 9], rows: &Rows, area: Real| {
            for (i, (left, d)) in rows.modes.iter().zip(d).enumerate() {
                let mut right = [0.0; 4];
                for (row, d) in rows.modes[coupled(i)].iter().zip(&d[coupled(i)]) {
                    for (sum, v) in right.iter_mut().zip(row) {
                        *sum += d * v;
                    }
                }
                for (line, left) in out.iter_mut().zip(left) {
                    for (sum, right) in line.iter_mut().zip(right) {
                        *sum += area * left * right;
                    }
                }
            }
        };
        let mut at_rest = [[0.0; 4]; 4];
        for (p, rows) in gauss.iter().zip(&rows) {
            rest(&mut at_rest, self.moduli, rows, p.area);
        }
        let mut balance = |modes: &Modes| -> EResult<Balance> {
            let mut out = Balance::default();
            for (i, (p, rows)) in gauss.iter().zip(&rows).enumerate() {
                let (strain, rows) = Self::strain(rows, slopes(i), &u, modes);
                let own = self.stressed(&strain);
                let history = &histories[i * width..][..width];
                let trial = &mut trial[i * width..][..width];
                let point = self.section.respond(&own, history, trial)?;
                let stress = &mut out.stresses[i];
                stress[..6].copy_from_slice(&point.force);
                for (k, stress) in stress.iter_mut().enumerate().skip(6) {
                    *stress = self.elastic(k, &strain);
                }
                for (moduli, own) in out.moduli.iter_mut().zip([point.tangent, point.steady]) {
                    for (row, own) in moduli[i].iter_mut().zip(&own) {
                        row[..6].copy_from_slice(own);
                    }
                    for (row, own) in moduli[i].iter_mut().zip(self.moduli).skip(6) {
                        row[6..].copy_from_slice(&own[6..]);
                    }
                }
                // Of the strains that the displacements give before they cancel.
                let mut noise = [0.0; 3];
                if self.second_order {
                    let size = |row: &Vector| -> Real {
                        row.iter().zip(&u).map(|(r, u)| (r * u).abs()).sum()
                    };
                    let sizes = [0, 1, 2].map(|k| size(&rows.nodal[k]));
                    noise = std::array::from_fn(|k| {
                        let parts = sizes.iter().zip(&self.moduli[k]);
                        parts.map(|(size, d)| ROUNDING * size * d.abs()).sum()
                    });
                }
                for (m, sum) in out.left.iter_mut().enumerate() {
                    *sum -= p.area * pull(stress, &rows, m);
                    let parts = (0..9).map(|k| (rows.modes[k][m] * stress[k]).abs());
                    out.scale += p.area * parts.sum::<Real>();
                    let parts = noise.iter().zip(&rows.modes);
                    let parts = parts.map(|(noise, row)| noise * row[m].abs());
                    out.scale += p.area / TOLERANCE * parts.sum::<Real>();
                }
                for (internal, moduli) in out.internal.iter_mut().zip(&out.moduli) {
                    rest(internal, &moduli[i], &rows, p.area);
                }
                if let Some(slopes) = slopes(i) {
                    for m in 0..2 {
                        for n in 0..2 {
                            let own = p.area * work(stress, slopes.modes[m], slopes.modes[n]);
                            for internal in &mut out.internal {
                                for axis in 0..2 {
                                    internal[2 * m + axis][2 * n + axis] += own;
                                }
                            }
                        }
                    }
                }
            }
            finite(&out.left)?;
            Ok(out)
        };
        let mut found = balance(&modes)?;
        let mut iteration = 0;
        while !found.settled() {
            iteration += 1;
            if iteration > MAX_ITERATIONS {
                return Err(EngineError::new(
                    "ENG-E-0007",
                    "Shell: its internal modes do not balance; use smaller steps.",
                ));
            }
            let right = found.left.map(|v| [v]);
            let [mut tangent, steady] = found.internal;
            if iteration > WITH_TANGENT {
                tangent = steady;
            }
            let change = solve(tangent, right)
                .or_else(|_| solve(steady, right))
                .or_else(|_| solve(at_rest, right))?;
            let change = change.map(|row| row[0]);
            // The work of the unbalanced force along the correction must fall: where cracks
            // close or open it is cut to where that work vanishes.
            let work = dot(&found.left, &change);
            let start = modes;
            let mut part = 1.0;
            for _ in 0..MAX_CUTS {
                modes = std::array::from_fn(|m| start[m] + part * change[m]);
                found = balance(&modes)?;
                let after = dot(&found.left, &change);
                if found.settled() {
                    break;
                }
                if after < -0.5 * work {
                    part *= (work / (work - after)).clamp(0.1, 0.9);
                } else if iteration > WITH_TANGENT && after > 0.5 * work {
                    // Leaves a balance that is not stable, or goes down slowly: farther along.
                    part *= 2.0;
                } else {
                    break;
                }
            }
        }
        let Balance {
            stresses,
            moduli,
            internal,
            ..
        } = found;
        let kind = usize::from(steady);
        let (moduli, internal) = (moduli[kind], internal[kind]);
        trial[4 * width..].copy_from_slice(&modes);

        let mut force = [0.0; 24];
        let mut stiffness: Matrix = [[0.0; 24]; 24];
        let mut coupling = [[0.0; 24]; 4];
        // What the change of the free strain takes away at fixed displacements, and of the modes.
        let (mut less, mut loose) = ([0.0; 24], [0.0; 4]);
        let freed = rate.map_or([0.0; 6], FreeStrain::components);
        for (i, (((p, rows), stress), d)) in gauss
            .iter()
            .zip(&rows)
            .zip(&stresses)
            .zip(&moduli)
            .enumerate()
        {
            let (_, rows) = Self::strain(rows, slopes(i), &u, &modes);
            let db: [Vector; 9] = std::array::from_fn(|i| {
                std::array::from_fn(|k| coupled(i).map(|j| d[i][j] * rows.nodal[j][k]).sum())
            });
            for i in 0..9 {
                for (a, target) in stiffness.iter_mut().enumerate() {
                    let left = rows.nodal[i][a] * p.area;
                    if left != 0.0 {
                        force[a] += left * stress[i];
                        for (sum, right) in target.iter_mut().zip(&db[i]).take(a + 1) {
                            *sum += left * right;
                        }
                    }
                }
                for (m, line) in coupling.iter_mut().enumerate() {
                    let left = rows.modes[i][m] * p.area;
                    for (sum, right) in line.iter_mut().zip(&db[i]) {
                        *sum += left * right;
                    }
                }
            }
            if rate.is_some() {
                for (i, d) in d.iter().enumerate().take(6) {
                    let change = p.area * dot(&d[..6], &freed);
                    for (sum, row) in less.iter_mut().zip(&rows.nodal[i]) {
                        *sum += change * row;
                    }
                    for (sum, row) in loose.iter_mut().zip(&rows.modes[i]) {
                        *sum += change * row;
                    }
                }
            }
            let Some(slopes) = slopes(i) else { continue };
            for j in 0..4 {
                let node = |i: usize| [0, 1].map(|along| slopes.nodes[along][i]);
                for i in j..4 {
                    let own = p.area * work(stress, node(i), node(j));
                    for axis in 0..3 {
                        stiffness[6 * i + axis][6 * j + axis] += own;
                    }
                }
                for (m, mode) in slopes.modes.iter().enumerate() {
                    let own = p.area * work(stress, *mode, node(j));
                    for axis in 0..2 {
                        coupling[2 * m + axis][6 * j + axis] += own;
                    }
                }
            }
        }
        // Where the section softens, the modes keep some of their stiffness at rest.
        let mut follow = solve(internal, coupling);
        for share in [1e-3, 1e-2, 0.1, 1.0, 10.0] {
            if follow.is_ok() {
                break;
            }
            let mut held = internal;
            for (row, steady) in held.iter_mut().zip(&at_rest) {
                for (v, s) in row.iter_mut().zip(steady) {
                    *v += share * s;
                }
            }
            follow = solve(held, coupling);
        }
        let follow = follow?;
        for i in 0..24 {
            for j in 0..=i {
                let less: Real = (0..4).map(|m| coupling[m][i] * follow[m][j]).sum();
                stiffness[i][j] -= less;
                stiffness[j][i] = stiffness[i][j];
            }
        }
        let mut along = vec![];
        if let Some(rate) = rate {
            let arms = g.longer_arms(rate.arm_rate());
            let change: Vector = std::array::from_fn(|i| {
                let modes: Real = (0..4).map(|m| follow[m][i] * loose[m]).sum();
                modes - less[i] - dot(&stiffness[i], &arms)
            });
            along = g.global_vector(&change).to_vec();
            finite(&along)?;
        }
        let force = g.global_vector(&force).to_vec();
        finite(&force)?;
        let tangent = Shell::matrix(&g.global_matrix(&stiffness))?;
        let response = ElementResponse {
            internal_force: force,
            tangent,
            trial_state: trial,
        };
        Ok((response, along))
    }
}
