//! One solid element: stiffness, internal force, mass, and loads.
use crate::cell::Cell;
use crate::dense;
use crate::enhanced::{self, strain_column};
use crate::geometry::{self, Point};
use crate::law::{PointLaw, SolidMaterial};
use crate::load::FaceLoad;
use crate::voigt::{dot, times, transposed, Tangent, Voigt};
use crate::{finite, invalid, size, Domain};
use engine_contracts::{DMat, MassKind};
use engine_core::{EResult, EngineError, Real};

/// Fields given at the nodes of an element that strain or stress it from inside. Each has
/// one value per node or is absent.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fields<'a> {
    /// Change of temperature since the body was free of stress, K.
    pub temperature: Option<&'a [Real]>,
    /// Pressure of the water in the pores, Pa. The law gives the effective stress, and the
    /// total one is `effective − pressure` in the three normal components.
    pub pore_pressure: Option<&'a [Real]>,
    /// Effective stress already there with zero displacements, Pa.
    pub initial_stress: Option<&'a [Voigt]>,
}

/// Strain and effective stress at one integration point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointState {
    /// Total strain, including the internal modes of the element.
    pub strain: Voigt,
    /// Effective stress, Pa, tension positive.
    pub stress: Voigt,
    /// Accumulated plastic strain: where it is not zero the material has yielded.
    pub plastic_strain: Real,
}

/// Answer of an element to a trial displacement.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    /// Forces that the nodes must apply to hold the element, N: node, then direction.
    pub internal_force: Vec<Real>,
    /// Derivative of `internal_force`, N/m. Nonsymmetric if the plastic flow is.
    pub tangent: DMat,
    /// History if this trial is accepted.
    pub trial_state: Vec<Real>,
    /// One per integration point, in the order of [`SolidElement::points`].
    pub points: Vec<PointState>,
}

/// Solid element with its nodes and material: usable alone or inside a
/// [`crate::SolidProblem`]. Small displacements.
///
/// Vectors have [`Cell::dim`] components per node: node 1 X, node 1 Y, node 2 X...
#[derive(Clone, Debug)]
pub struct SolidElement {
    cell: Cell,
    domain: Domain,
    coords: Vec<[Real; 3]>,
    law: PointLaw,
    density: Real,
    expansion: Voigt,
    points: Vec<Point>,
    /// Strain per unit of each displacement: `strain[point][dof]`.
    strain: Vec<Vec<Voigt>>,
    /// Strain per unit of each internal mode: `modes[point][mode]`.
    modes: Vec<Vec<Voigt>>,
    /// Elastic stiffness of the internal modes, row-major.
    elastic_modes: Vec<Real>,
}

impl SolidElement {
    /// Checks the shape and prepares the element. `coords` in m, in the order of [`Cell`].
    /// ENG-E-0010 for a folded element or a material that does not fit the domain.
    pub fn new(
        cell: Cell,
        domain: Domain,
        coords: &[[Real; 3]],
        material: &SolidMaterial,
    ) -> EResult<Self> {
        geometry::check(cell, domain, coords)?;
        material.check()?;
        let points = geometry::points(cell, domain, coords, &cell.stress_rule())?;
        let strain = points
            .iter()
            .map(|p| {
                p.grad
                    .iter()
                    .zip(&p.n)
                    .flat_map(|(&grad, n)| {
                        (0..cell.dim())
                            .map(move |axis| strain_column(axis, grad, n * p.inverse_radius))
                    })
                    .collect()
            })
            .collect();
        let modes = enhanced::modes(cell, coords, &points);
        let mut element = Self {
            cell,
            domain,
            coords: coords.to_vec(),
            law: PointLaw::new(&material.law, domain)?,
            density: material.density,
            expansion: material.expansion,
            points,
            strain,
            modes,
            elastic_modes: Vec::new(),
        };
        element.elastic_modes = element.modes_matrix(&element.elastic_tangents());
        Ok(element)
    }
    fn elastic_tangents(&self) -> Vec<Tangent> {
        vec![self.law.elastic; self.points.len()]
    }
    /// Shape of the element.
    pub fn cell(&self) -> Cell {
        self.cell
    }
    /// Length of the displacement and force vectors.
    pub fn n_dofs(&self) -> usize {
        self.cell.n_nodes() * self.cell.dim()
    }
    /// Position in m of each integration point and the volume in m³ that it stands for.
    pub fn points(&self) -> impl Iterator<Item = ([Real; 3], Real)> + '_ {
        self.points.iter().map(|p| (p.position, p.volume))
    }
    /// Integration points with their interpolation.
    pub(crate) fn samples(&self) -> &[Point] {
        &self.points
    }
    /// The same element with the strength of its material divided by a factor; None if the
    /// material has none.
    pub(crate) fn weakened(&self, factor: Real) -> EResult<Option<Self>> {
        Ok(self.law.weakened(factor)?.map(|law| Self {
            law,
            ..self.clone()
        }))
    }
    /// Elastic strain of an effective stress, for energies.
    pub(crate) fn elastic_strain(&self, stress: &Voigt) -> Voigt {
        self.law.elastic_strain(stress)
    }
    /// Volume of the element, m³; of the whole ring if axisymmetric.
    pub fn volume(&self) -> Real {
        self.points.iter().map(|p| p.volume).sum()
    }
    /// Forces at the nodes if no two terms of [`Response::internal_force`] cancelled: a
    /// residual much smaller than this is rounding. Plastic strain does not count: in a
    /// collapse it grows without end, and its rounding would pass for equilibrium.
    pub(crate) fn uncancelled(&self, points: &[PointState]) -> Vec<Real> {
        let largest = |v: &Voigt| v.iter().fold(0.0, |m: Real, x| m.max(x.abs()));
        let modulus = (0..6).fold(0.0, |m: Real, i| m.max(self.law.elastic[i][i]));
        let mut out = vec![0.0; self.n_dofs()];
        for ((columns, p), state) in self.strain.iter().zip(&self.points).zip(points) {
            // A shear strain is up to √3 times the accumulated one.
            let elastic = largest(&state.strain) - 2.0 * state.plastic_strain;
            let stress = largest(&state.stress).max(modulus * elastic);
            for (o, column) in out.iter_mut().zip(columns) {
                *o += largest(column) * stress * p.volume;
            }
        }
        out
    }
    fn n_modes(&self) -> usize {
        self.modes[0].len()
    }
    /// Exact length of the history.
    pub fn state_len(&self) -> usize {
        self.n_modes() + self.points.len() * self.law.state_len
    }
    /// History before any load.
    pub fn initial_state(&self) -> Vec<Real> {
        let mut state = vec![0.0; self.n_modes()];
        for _ in &self.points {
            state.extend(self.law.initial_state());
        }
        state
    }

    /// Checks the nodal fields and turns them into the strain at each point that causes no
    /// stress, and the pore pressure.
    fn sources(&self, fields: &Fields<'_>) -> EResult<Vec<(Voigt, Real)>> {
        let nodes = self.cell.n_nodes();
        for (name, field) in [
            ("Temperature", fields.temperature),
            ("Pore pressure", fields.pore_pressure),
        ] {
            if let Some(values) = field {
                size(values.len(), nodes, name)?;
                finite(values, name)?;
            }
        }
        if let Some(values) = fields.initial_stress {
            size(values.len(), nodes, "Initial stress")?;
            finite(values.as_flattened(), "Initial stress")?;
        }
        Ok(self
            .points
            .iter()
            .map(|p| {
                let at =
                    |values: &[Real]| -> Real { values.iter().zip(&p.n).map(|(v, n)| v * n).sum() };
                let mut free = [0.0; 6];
                if let Some(values) = fields.temperature {
                    let change = at(values);
                    free = self.expansion.map(|a| a * change);
                }
                if let Some(values) = fields.initial_stress {
                    let stress = std::array::from_fn(|c| {
                        values.iter().zip(&p.n).map(|(v, n)| v[c] * n).sum()
                    });
                    for (free, e) in free.iter_mut().zip(self.law.elastic_strain(&stress)) {
                        *free -= e;
                    }
                }
                (free, fields.pore_pressure.map_or(0.0, at))
            })
            .collect())
    }

    /// Internal force, tangent, and trial history for the TOTAL displacements `u`, from the
    /// COMMITTED history. Does not change the committed one.
    /// ENG-E-0007 if the internal modes find no equilibrium: apply the load in more steps.
    pub fn respond(
        &self,
        u: &[Real],
        committed: &[Real],
        fields: &Fields<'_>,
    ) -> EResult<Response> {
        size(u.len(), self.n_dofs(), "Displacements")?;
        finite(u, "Displacements")?;
        size(committed.len(), self.state_len(), "History")?;
        let sources = self.sources(fields)?;
        let compatible: Vec<Voigt> = self
            .strain
            .iter()
            .map(|columns| combine(columns, u))
            .collect();
        let start = &committed[..self.n_modes()];
        let trial = self.balance(&compatible, &sources, start, committed)?;

        let n = self.n_dofs();
        let mut force = vec![0.0; n];
        for ((columns, p), (point, (_, pore))) in self
            .strain
            .iter()
            .zip(&self.points)
            .zip(trial.points.iter().zip(&sources))
        {
            let mut total = point.stress;
            total[..3].iter_mut().for_each(|s| *s -= pore);
            for (f, column) in force.iter_mut().zip(columns) {
                *f += dot(column, &total) * p.volume;
            }
        }
        finite(&force, "Internal force")?;
        let tangent = self.condensed(&trial.tangents)?;
        let mut trial_state = trial.modes;
        trial_state.extend(trial.histories);
        Ok(Response {
            internal_force: force,
            tangent: DMat::new(n, n, tangent)?,
            trial_state,
            points: trial.points,
        })
    }

    /// Evaluates the law at every point for some amounts of the internal modes.
    fn evaluate(
        &self,
        compatible: &[Voigt],
        sources: &[(Voigt, Real)],
        modes: Vec<Real>,
        committed: &[Real],
    ) -> EResult<Trial> {
        let len = self.law.state_len;
        let histories = &committed[self.n_modes()..];
        let mut trial = Trial {
            histories: vec![0.0; histories.len()],
            points: Vec::with_capacity(self.points.len()),
            tangents: Vec::with_capacity(self.points.len()),
            residual: vec![0.0; modes.len()],
            modes,
        };
        for (i, p) in self.points.iter().enumerate() {
            let internal = combine(&self.modes[i], &trial.modes);
            let free = &sources[i].0;
            let mut strain: Voigt =
                std::array::from_fn(|c| compatible[i][c] + internal[c] - free[c]);
            let range = i * len..(i + 1) * len;
            let response = self.law.respond(
                &mut strain,
                &histories[range.clone()],
                &mut trial.histories[range],
            )?;
            for (r, mode) in trial.residual.iter_mut().zip(&self.modes[i]) {
                *r += dot(mode, &response.stress) * p.volume;
            }
            trial.points.push(PointState {
                strain: std::array::from_fn(|c| strain[c] + free[c]),
                stress: response.stress,
                plastic_strain: response.plastic_strain,
            });
            trial.tangents.push(response.tangent);
        }
        Ok(trial)
    }

    /// Finds the internal modes for which the stress does no work on them. The effective
    /// stress enters, not the total: water at rest then causes none.
    fn balance(
        &self,
        compatible: &[Voigt],
        sources: &[(Voigt, Real)],
        start: &[Real],
        committed: &[Real],
    ) -> EResult<Trial> {
        let m = self.n_modes();
        let mut trial = self.evaluate(compatible, sources, start.to_vec(), committed)?;
        if m == 0 {
            return Ok(trial);
        }
        // Resolution of the residual: rounding of strains of the size of the given ones.
        let strain_size = compatible
            .iter()
            .chain(sources.iter().map(|s| &s.0))
            .fold(0.0, |m: Real, e| e.iter().fold(m, |m, v| m.max(v.abs())));
        let floor: Vec<Real> = (0..m)
            .map(|a| {
                let work: Real = self
                    .modes
                    .iter()
                    .zip(&self.points)
                    .map(|(row, p)| {
                        let load = times(&self.law.elastic, &row[a]);
                        load.iter().map(|v| v.abs()).sum::<Real>() * p.volume
                    })
                    .sum();
                1e-15 * work * strain_size
            })
            .collect();
        let measure = |trial: &Trial| -> Real {
            (0..m)
                .map(|a| {
                    let work: Real = self
                        .modes
                        .iter()
                        .zip(&self.points)
                        .zip(&trial.points)
                        .map(|((row, p), s)| {
                            (0..6)
                                .map(|c| (row[a][c] * s.stress[c]).abs())
                                .sum::<Real>()
                                * p.volume
                        })
                        .sum();
                    let excess = (trial.residual[a].abs() - floor[a]).max(0.0);
                    if excess == 0.0 {
                        0.0
                    } else {
                        excess / work
                    }
                })
                .fold(0.0, Real::max)
        };
        let mut error = measure(&trial);
        // Share of the elastic stiffness added to the tangent. A perfectly plastic element may
        // leave a mode without stiffness: a trace keeps the step defined and does not move
        // the solution. It grows while the search goes around in circles.
        let mut share = STABILIZER;
        let (mut lowest, mut stalled) = (error, 0);
        for _ in 0..MODE_ITERATIONS {
            if error <= 1e-12 || (error <= 1e-9 && stalled > 0) {
                return Ok(trial);
            }
            let current = self.modes_matrix(&trial.tangents);
            let mut matrix: Vec<Real> = current
                .iter()
                .zip(&self.elastic_modes)
                .map(|(c, e)| c + share * e)
                .collect();
            let mut step = trial.residual.clone();
            if !dense::solve(&mut matrix, m, &mut step, 1) {
                share = (10.0 * share).max(0.01);
                continue;
            }
            // Negative where the flow, not being associated, lets the strain localize: only
            // the bare tangent leads to the balance there, and the elastic share away from it.
            let work = work_of(&step, &trial.residual);
            // Along the step the work of the residual falls and changes sign at the balance;
            // its size may grow on the way, so it does not decide.
            let mut fraction = 1.0;
            let mut next;
            loop {
                let modes = trial
                    .modes
                    .iter()
                    .zip(&step)
                    .map(|(a, s)| a - fraction * s)
                    .collect();
                next = self.evaluate(compatible, sources, modes, committed)?;
                let now = work_of(&step, &next.residual);
                if work <= 0.0 || now >= -0.5 * work || fraction < 1e-2 {
                    break;
                }
                fraction *= (work / (work - now)).clamp(0.1, 0.7);
            }
            if fraction < 1e-2 && share < LEAST_SHARE {
                // Almost no stiffness: the step is too long to learn anything from it.
                share = LEAST_SHARE;
                continue;
            }
            trial = next;
            error = measure(&trial);
            if error < 0.5 * lowest {
                (lowest, stalled) = (error, 0);
                share = (0.1 * share).max(STABILIZER);
            } else {
                stalled += 1;
                if stalled % 6 == 0 {
                    share = match share {
                        s if s < 0.01 => 0.01,
                        s if s < 0.5 => 10.0 * s,
                        _ => LEAST_SHARE,
                    };
                }
            }
        }
        if error <= 1e-7 {
            return Ok(trial);
        }
        Err(unbalanced())
    }

    /// `Σ modesᵀ D modes`, row-major.
    fn modes_matrix(&self, tangents: &[Tangent]) -> Vec<Real> {
        self.work(tangents, &self.modes, &self.modes)
    }
    /// `Σ aᵀ D b` over the points, row-major.
    fn work(&self, tangents: &[Tangent], a: &[Vec<Voigt>], b: &[Vec<Voigt>]) -> Vec<Real> {
        let cols = b[0].len();
        let mut out = vec![0.0; a[0].len() * cols];
        if out.is_empty() {
            return out;
        }
        for (i, p) in self.points.iter().enumerate() {
            let rows = transposed(&tangents[i]);
            for (left, line) in a[i].iter().zip(out.chunks_exact_mut(cols)) {
                let load = times(&rows, left).map(|v| v * p.volume);
                for (right, value) in b[i].iter().zip(line) {
                    *value += dot(&load, right);
                }
            }
        }
        out
    }
    /// Stiffness of the nodes with the internal modes eliminated.
    fn condensed(&self, tangents: &[Tangent]) -> EResult<Vec<Real>> {
        let n = self.n_dofs();
        let m = self.n_modes();
        let mut k = self.work(tangents, &self.strain, &self.strain);
        if m > 0 {
            let left = self.work(tangents, &self.strain, &self.modes);
            let mut right = self.work(tangents, &self.modes, &self.strain);
            let mut matrix = self.modes_matrix(tangents);
            for (m, e) in matrix.iter_mut().zip(&self.elastic_modes) {
                *m += STABILIZER * e;
            }
            if !dense::solve(&mut matrix, m, &mut right, n) {
                return Err(EngineError::new(
                    "ENG-E-0006",
                    "Solid element: its internal modes have no stiffness.",
                ));
            }
            for i in 0..n {
                for a in 0..m {
                    let factor = left[i * m + a];
                    for j in 0..n {
                        k[i * n + j] -= factor * right[a * n + j];
                    }
                }
            }
        }
        finite(&k, "Stiffness")?;
        Ok(k)
    }

    /// Elastic stiffness, N/m, exactly symmetric.
    pub fn stiffness(&self) -> EResult<DMat> {
        let n = self.n_dofs();
        let mut k = self.condensed(&self.elastic_tangents())?;
        for i in 0..n {
            for j in 0..i {
                let mean = 0.5 * (k[i * n + j] + k[j * n + i]);
                k[i * n + j] = mean;
                k[j * n + i] = mean;
            }
        }
        DMat::new(n, n, k)
    }

    /// Mass, kg. The diagonal one keeps the proportions of the diagonal of the consistent
    /// one and the total mass, so every node has a positive share.
    pub fn mass(&self, kind: MassKind) -> EResult<DMat> {
        let unit = interpolation_product(self.cell, self.domain, &self.coords, kind)?;
        let (nodes, dim, n) = (self.cell.n_nodes(), self.cell.dim(), self.n_dofs());
        let mut m = vec![0.0; n * n];
        for i in 0..nodes {
            for j in 0..nodes {
                for axis in 0..dim {
                    m[(i * dim + axis) * n + j * dim + axis] = self.density * unit[i * nodes + j];
                }
            }
        }
        finite(&m, "Mass")?;
        DMat::new(n, n, m)
    }

    /// Nodal forces of a constant force per volume, N/m³. The weight under a gravity
    /// `g` is `density · g`.
    pub fn body_load(&self, force_per_volume: [Real; 3]) -> EResult<Vec<Real>> {
        finite(&force_per_volume, "Force per volume")?;
        let dim = self.cell.dim();
        let mut f = vec![0.0; self.n_dofs()];
        for p in geometry::points(self.cell, self.domain, &self.coords, &self.cell.full_rule())? {
            for (i, n) in p.n.iter().enumerate() {
                for axis in 0..dim {
                    f[i * dim + axis] += n * p.volume * force_per_volume[axis];
                }
            }
        }
        finite(&f, "Body load")?;
        Ok(f)
    }
    /// Nodal forces of the own weight under a global acceleration, m/s²: a gravity of
    /// `[0, -9.81, 0]` weighs downward in two dimensions and `[0, 0, -9.81]` in three.
    pub fn self_weight(&self, acceleration: [Real; 3]) -> EResult<Vec<Real>> {
        finite(&acceleration, "Acceleration")?;
        self.body_load(acceleration.map(|a| a * self.density))
    }
    /// Nodal forces of a load on the face with index `face` in [`Cell::faces`].
    pub fn face_load(&self, face: usize, load: &FaceLoad) -> EResult<Vec<Real>> {
        let nodes = face_nodes(self.cell, face)?;
        load.check(nodes.len())?;
        let coords: Vec<_> = nodes.iter().map(|&i| self.coords[i]).collect();
        let points = match load {
            FaceLoad::Hydrostatic { level, .. } => {
                geometry::face_points_below(self.domain, &coords, *level)
            }
            _ => geometry::face_points(self.domain, &coords),
        };
        let dim = self.cell.dim();
        let mut f = vec![0.0; self.n_dofs()];
        for point in points {
            let force = load.force(&point, self.domain.vertical());
            for (&node, n) in nodes.iter().zip(&point.n) {
                for axis in 0..dim {
                    f[node * dim + axis] += n * force[axis];
                }
            }
        }
        finite(&f, "Face load")?;
        Ok(f)
    }
}

/// Share of the elastic stiffness added to that of the internal modes.
const STABILIZER: Real = 1e-9;
/// Least share of the elastic stiffness once a search of the modes has had trouble: it bounds the
/// step where the tangent is zero.
const LEAST_SHARE: Real = 1e-5;
/// Iterations allowed to balance the internal modes.
const MODE_ITERATIONS: usize = 200;

/// Laws evaluated for some amounts of the internal modes.
struct Trial {
    modes: Vec<Real>,
    /// Work of the stress on each mode, N·m; zero at the solution.
    residual: Vec<Real>,
    histories: Vec<Real>,
    points: Vec<PointState>,
    tangents: Vec<Tangent>,
}

fn unbalanced() -> EngineError {
    EngineError::new(
        "ENG-E-0007",
        "Solid element: its internal modes do not converge; apply the load in more steps.",
    )
}
fn work_of(step: &[Real], residual: &[Real]) -> Real {
    step.iter().zip(residual).map(|(s, r)| s * r).sum()
}
fn combine(columns: &[Voigt], amounts: &[Real]) -> Voigt {
    let mut out = [0.0; 6];
    for (column, amount) in columns.iter().zip(amounts) {
        for (o, c) in out.iter_mut().zip(column) {
            *o += c * amount;
        }
    }
    out
}

/// Local nodes of a face, or ENG-E-0010.
pub(crate) fn face_nodes(cell: Cell, face: usize) -> EResult<&'static [usize]> {
    cell.faces().get(face).copied().ok_or_else(|| {
        invalid(format!(
            "{cell:?} has faces 0 to {}, not {face}.",
            cell.faces().len() - 1
        ))
    })
}

/// `∫ Ni Nj dV` per node, m³, or its diagonal version with the same total.
pub(crate) fn interpolation_product(
    cell: Cell,
    domain: Domain,
    coords: &[[Real; 3]],
    kind: MassKind,
) -> EResult<Vec<Real>> {
    let nodes = cell.n_nodes();
    let mut m = vec![0.0; nodes * nodes];
    let mut total = 0.0;
    for p in geometry::points(cell, domain, coords, &cell.full_rule())? {
        total += p.volume;
        for i in 0..nodes {
            for j in 0..nodes {
                m[i * nodes + j] += p.n[i] * p.n[j] * p.volume;
            }
        }
    }
    if kind == MassKind::Lumped {
        let trace: Real = (0..nodes).map(|i| m[i * nodes + i]).sum();
        for i in 0..nodes {
            for j in 0..nodes {
                m[i * nodes + j] *= if i == j { total / trace } else { 0.0 };
            }
        }
    }
    Ok(m)
}
