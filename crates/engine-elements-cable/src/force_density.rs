//! Shape of a net from its force densities.
//!
//! The force density of a branch is its force over its length, `q = F/l`. With the densities
//! given, equilibrium is linear in the positions (Schek): `Cᵀ Q C x = p − Cᵀ Q C_f x_f`, one
//! system for the three axes. Imposed lengths or forces make it nonlinear in `q`; the change of
//! `q` is then the least one, relative to its start, that satisfies the linearized conditions.
//!
//! Good to find a shape. It says nothing of the material: [`Form::unstressed_length`] gives the
//! length to cut, and the net then goes to [`network`](crate::network).
use crate::vector::{add, dot, finite_vector, norm, scale, sub, Vector};
use crate::{finite, invalid, positive};
use engine_core::{EResult, EngineError, Real};
use engine_linalg::{DMat, LinAlgBackend, SparseMatrix, SymFactorization, SymMatrix, Triplet};

/// Joint of the net sought.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Joint {
    /// Held at a position, m.
    Fixed([Real; 3]),
    /// Free, with a load, N.
    Free([Real; 3]),
}

/// Condition on one branch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Length between its joints, m.
    Length(Real),
    /// Force, N, positive in tension.
    Force(Real),
    /// Length without force, m, of a branch with this axial stiffness, N.
    Unstressed {
        /// Length without force, m.
        length: Real,
        /// Axial stiffness, N.
        ea: Real,
    },
}

/// Net whose shape is sought.
#[derive(Clone, Debug, PartialEq)]
pub struct ForceDensityNet {
    joints: Vec<Joint>,
    branches: Vec<[usize; 2]>,
    /// Row of each free joint.
    rows: Vec<Option<usize>>,
    free: usize,
}

/// Shape in equilibrium.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    /// Position of every joint, m.
    pub positions: Vec<[Real; 3]>,
    /// Force density of every branch, N/m.
    pub densities: Vec<Real>,
    /// Length of every branch, m.
    pub lengths: Vec<Real>,
    /// Force of every branch, N, positive in tension.
    pub forces: Vec<Real>,
}

impl Form {
    /// Length without force of a branch of axial stiffness `ea` N, m.
    pub fn unstressed_length(&self, branch: usize, ea: Real) -> EResult<Real> {
        positive(ea, "Axial stiffness of the branch (N)")?;
        let (Some(length), Some(force)) = (self.lengths.get(branch), self.forces.get(branch))
        else {
            return Err(invalid("Form: the branch does not exist."));
        };
        let stretch = positive(1.0 + force / ea, "One plus the strain of the branch")?;
        Ok(length / stretch)
    }
}

impl ForceDensityNet {
    /// Checks the joints and the branches, each between two different joints.
    pub fn new(joints: Vec<Joint>, branches: Vec<[usize; 2]>) -> EResult<Self> {
        let mut joined = vec![false; joints.len()];
        for (i, &[a, b]) in branches.iter().enumerate() {
            if a == b || a.max(b) >= joints.len() {
                return Err(invalid(format!(
                    "Branch {i}: it must join two different joints of the net."
                )));
            }
            joined[a] = true;
            joined[b] = true;
        }
        let mut free = 0;
        let mut rows = Vec::with_capacity(joints.len());
        for (i, joint) in joints.iter().enumerate() {
            rows.push(match *joint {
                Joint::Fixed(position) => {
                    finite_vector(position, "Position of a joint (m)")?;
                    None
                }
                Joint::Free(load) => {
                    finite_vector(load, "Load of a joint (N)")?;
                    if !joined[i] {
                        return Err(invalid(format!("Joint {i}: it is free and has no branch.")));
                    }
                    free += 1;
                    Some(free - 1)
                }
            });
        }
        if free == 0 {
            return Err(invalid("Force density: at least one joint must be free."));
        }
        Ok(Self {
            joints,
            branches,
            rows,
            free,
        })
    }

    /// Shape for the given densities, N/m, one per branch.
    ///
    /// `ENG-E-0006` if they do not hold every joint, as when they add up to zero around one.
    pub fn form<B: LinAlgBackend>(&self, backend: &mut B, densities: &[Real]) -> EResult<Form> {
        Ok(self.solve(backend, densities)?.0)
    }

    /// Shape whose branches satisfy the conditions, from the initial `densities`.
    ///
    /// The densities change as little as possible in relation to their first values, which must
    /// not be zero. Conditions hold within `tolerance` of their value.
    ///
    /// `ENG-E-0006` if the conditions depend on one another, and `ENG-E-0007` if they cannot be
    /// met in `max_iterations`.
    pub fn form_with<B: LinAlgBackend>(
        &self,
        backend: &mut B,
        densities: &[Real],
        conditions: &[(usize, Target)],
        tolerance: Real,
        max_iterations: u32,
    ) -> EResult<Form> {
        positive(tolerance, "Tolerance of the conditions")?;
        if densities.contains(&0.0) {
            return Err(invalid("Force density: the initial ones must not be zero."));
        }
        for (branch, target) in conditions {
            if *branch >= self.branches.len() {
                return Err(invalid("Force density: a condition on a missing branch."));
            }
            match target {
                Target::Length(v) => positive(*v, "Imposed length (m)")?,
                Target::Force(v) if *v == 0.0 => {
                    return Err(invalid("Force density: an imposed force must not be zero."))
                }
                Target::Force(v) => finite(*v, "Imposed force (N)")?,
                Target::Unstressed { length, ea } => {
                    positive(*length, "Imposed unstressed length (m)")?;
                    positive(*ea, "Axial stiffness of the branch (N)")?
                }
            };
        }
        let mut q = densities.to_vec();
        let (mut form, mut factors) = self.solve(backend, &q)?;
        let mut errors = misfit(&form, conditions);
        for _ in 0..max_iterations {
            let worst = crate::vector::greatest(&errors);
            if worst <= tolerance {
                return Ok(form);
            }
            let slopes = self.slopes(&form, factors.as_ref(), conditions)?;
            let step = least_change(backend, &slopes, &errors, densities)?;
            let mut part = 1.0;
            let next = loop {
                let trial: Vec<Real> = q.iter().zip(&step).map(|(q, d)| q + part * d).collect();
                if let Ok((form, factors)) = self.solve(backend, &trial) {
                    let errors = misfit(&form, conditions);
                    // Not a number compares false, so that it is rejected too.
                    if crate::vector::greatest(&errors) < worst
                        && errors.iter().all(|e| e.is_finite())
                    {
                        break Some((trial, form, factors, errors));
                    }
                }
                part *= 0.5;
                if part < 1e-6 {
                    break None;
                }
            };
            let Some((trial, now, new, missing)) = next else {
                break;
            };
            (q, form, factors, errors) = (trial, now, new, missing);
        }
        if crate::vector::greatest(&errors) <= tolerance {
            return Ok(form);
        }
        Err(EngineError::new(
            "ENG-E-0007",
            "Force density: the conditions were not met; check that they are compatible, or \
             start from other densities.",
        ))
    }

    fn solve<B: LinAlgBackend>(
        &self,
        backend: &mut B,
        densities: &[Real],
    ) -> EResult<(Form, Box<dyn SymFactorization>)> {
        if densities.len() != self.branches.len() {
            return Err(invalid("Force density: one is needed for each branch."));
        }
        let mut entries = Vec::new();
        let mut side = vec![[0.0; 3]; self.free];
        for (joint, row) in self.joints.iter().zip(&self.rows) {
            if let (Joint::Free(load), Some(row)) = (joint, row) {
                side[*row] = *load;
            }
        }
        for (&q, &[a, b]) in densities.iter().zip(&self.branches) {
            finite(q, "Force density (N/m)")?;
            for (from, to) in [(a, b), (b, a)] {
                let Some(row) = self.rows[from] else { continue };
                entries.push(Triplet {
                    row,
                    col: row,
                    value: q,
                });
                match (self.joints[to], self.rows[to]) {
                    (_, Some(col)) if col < row => entries.push(Triplet {
                        row,
                        col,
                        value: -q,
                    }),
                    (Joint::Fixed(position), _) => {
                        side[row] = add(side[row], scale(position, q));
                    }
                    _ => {}
                }
            }
        }
        let lower = SparseMatrix::from_triplets(self.free, self.free, &entries)?;
        let factors = backend.factorize(&SymMatrix::from_lower(lower)?)?;
        let mut x = DMat::new(self.free, 3, side.into_iter().flatten().collect())?;
        factors.solve_in_place(&mut x)?;
        let positions: Vec<Vector> = (self.joints.iter().zip(&self.rows))
            .map(|(joint, row)| match (joint, row) {
                (Joint::Fixed(position), _) => *position,
                (_, Some(row)) => std::array::from_fn(|axis| x.values()[3 * row + axis]),
                _ => [0.0; 3],
            })
            .collect();
        let lengths: Vec<Real> = (self.branches.iter())
            .map(|&[a, b]| norm(sub(positions[b], positions[a])))
            .collect();
        let forces = lengths.iter().zip(densities).map(|(l, q)| l * q).collect();
        let form = Form {
            positions,
            densities: densities.to_vec(),
            lengths,
            forces,
        };
        Ok((form, factors))
    }

    /// Derivatives of the relative conditions with respect to the densities, by rows.
    fn slopes(
        &self,
        form: &Form,
        factors: &dyn SymFactorization,
        conditions: &[(usize, Target)],
    ) -> EResult<Vec<Vec<Real>>> {
        // Displacement of the joints that lengthens each branch by its unit force.
        let mut unit = vec![0.0; self.free * conditions.len()];
        for (c, (branch, _)) in conditions.iter().enumerate() {
            let [a, b] = self.branches[*branch];
            for (joint, sign) in [(a, -1.0), (b, 1.0)] {
                if let Some(row) = self.rows[joint] {
                    unit[row * conditions.len() + c] = sign;
                }
            }
        }
        let mut moved = DMat::new(self.free, conditions.len(), unit)?;
        factors.solve_in_place(&mut moved)?;
        let along = |branch: usize| -> Vector {
            let [a, b] = self.branches[branch];
            sub(form.positions[b], form.positions[a])
        };
        let mut out = Vec::with_capacity(conditions.len());
        for (c, &(branch, target)) in conditions.iter().enumerate() {
            let at = |joint: usize| {
                self.rows[joint].map_or(0.0, |row| moved.values()[row * conditions.len() + c])
            };
            let length = form.lengths[branch];
            if length == 0.0 {
                return Err(invalid(
                    "Force density: a branch with a condition has no length; change the initial \
                     densities.",
                ));
            }
            let direction = scale(along(branch), 1.0 / length);
            let row = (0..self.branches.len()).map(|k| {
                let [a, b] = self.branches[k];
                let longer = -(at(b) - at(a)) * dot(&direction, &along(k));
                let own = if k == branch { length } else { 0.0 };
                let stronger = own + form.densities[branch] * longer;
                match target {
                    Target::Length(value) => longer / value,
                    Target::Force(value) => stronger / value,
                    Target::Unstressed { length: value, ea } => {
                        let stretch = 1.0 + form.forces[branch] / ea;
                        (longer * stretch - length * stronger / ea) / (stretch * stretch * value)
                    }
                }
            });
            out.push(row.collect());
        }
        Ok(out)
    }
}

/// Relative errors of the conditions.
fn misfit(form: &Form, conditions: &[(usize, Target)]) -> Vec<Real> {
    let error = |&(branch, target): &(usize, Target)| {
        let (length, force) = (form.lengths[branch], form.forces[branch]);
        match target {
            Target::Length(value) => length / value - 1.0,
            Target::Force(value) => force / value - 1.0,
            Target::Unstressed { length: value, ea } => length / (1.0 + force / ea) / value - 1.0,
        }
    };
    conditions.iter().map(error).collect()
}

/// `−W Jᵀ (J W Jᵀ)⁻¹ e`, with `W` the squares of the first densities.
fn least_change<B: LinAlgBackend>(
    backend: &mut B,
    slopes: &[Vec<Real>],
    errors: &[Real],
    densities: &[Real],
) -> EResult<Vec<Real>> {
    let n = slopes.len();
    let scaled: Vec<Vec<Real>> = slopes
        .iter()
        .map(|row| row.iter().zip(densities).map(|(s, q)| s * q).collect())
        .collect();
    let products = (0..n * n).map(|i| dot(&scaled[i / n], &scaled[i % n]));
    let matrix = DMat::new(n, n, products.collect())?;
    let side = DMat::new(n, 1, errors.iter().map(|e| -e).collect())?;
    let weights = backend.solve_dense(&matrix, &side)?;
    Ok((0..densities.len())
        .map(|k| {
            let sum: Real = (scaled.iter().zip(weights.values()))
                .map(|(row, w)| row[k] * w)
                .sum();
            densities[k] * sum
        })
        .collect())
}
