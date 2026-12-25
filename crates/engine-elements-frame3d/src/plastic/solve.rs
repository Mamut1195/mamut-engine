//! Internal equilibrium of the bar, at given displacements of its ends.
use super::dense::{unbalanced, Equations};
use super::{Basic, End, PlasticFrame3D, Span, ABOUT};
use engine_core::{EResult, Real};
use engine_elements_frame::lobatto::SECTIONS;
use engine_laws::hinge::HINGE_STATE;

/// Three strains per section, by planes.
pub(super) const ACTIONS: usize = 3 * SECTIONS;
/// Start of the rotations of the joints, after N and two moments per plane.
const JOINTS: usize = ACTIONS + 5;
/// Error allowed in strains and in forces over the elastic rigidity.
const TOLERANCE: Real = 1e-14;
const ITERATIONS: usize = 100;
const MAX_CUTS: usize = 8;
/// Part of the elastic stiffness that a section keeps in the tangent of the bar once it has
/// lost half: a cracked section without forces is not a mechanism.
const LEAST: Real = 1e-8;
/// Parts of the elastic stiffness to add where the bar has none.
const ADDED: [Real; 6] = [0.0, 1e-4, 1e-3, 1e-2, 0.1, 1.0];

/// Bar in internal equilibrium at some displacements.
pub(super) struct Solved {
    /// Strains of each section, N and the end moments without the span loads, and rotations
    /// of the joints; all scaled.
    pub unknowns: Vec<Real>,
    /// Trial history of the sections and then of the hinges.
    pub history: Vec<Real>,
    /// Factorized equations at that point.
    pub system: Equations,
    /// Derivative of the moment of each joint with respect to the axial force, scaled.
    axial: Vec<Real>,
}

struct Trial {
    history: Vec<Real>,
    system: Equations,
    axial: Vec<Real>,
}

impl PlasticFrame3D {
    pub(super) fn unknowns(&self) -> usize {
        JOINTS + self.joints.len()
    }

    /// N and the end moments of each plane, N and N·m.
    pub(super) fn actions(&self, x: &[Real]) -> [Real; 5] {
        let moment = self.axial * self.radius;
        std::array::from_fn(|i| x[ACTIONS + i] * if i == 0 { self.axial } else { moment })
    }

    /// Deflection from the chord at each section, over L, for the scaled curvatures.
    fn deflections(&self, x: &[Real], plane: usize) -> [Real; SECTIONS] {
        let scale = self.length / self.radius;
        let mut out = [0.0; SECTIONS];
        for (k, row) in self.rule.slopes.iter().enumerate() {
            let terms = row.iter().enumerate();
            let sum: Real = terms.map(|(j, h)| h * x[3 * j + 4 + plane]).sum();
            out[k + 1] = -sum * scale / self.rule.weight[k + 1];
        }
        out
    }

    /// Strains and end actions that satisfy, scaled: at each section and joint, resistance =
    /// equilibrium; along the bar, ∫ strain = `basic`.
    pub(super) fn solve(&self, basic: &Basic, committed: &[Real], span: &Span) -> EResult<Solved> {
        self.check(committed)?;
        let accepted = committed[..self.unknowns()].to_vec();
        let solve = |x, bent| self.solve_from(basic, committed, span, x, bent);
        match solve(accepted.clone(), self.second_order) {
            // Far away: first without the moment of the axial force on the deflection.
            Err(_) if self.second_order => solve(solve(accepted, false)?.unknowns, true),
            solved => solved,
        }
    }

    fn solve_from(
        &self,
        basic: &Basic,
        committed: &[Real],
        span: &Span,
        mut x: Vec<Real>,
        bent: bool,
    ) -> EResult<Solved> {
        let equations = |x: &[Real]| self.equations(basic, committed, span, x, bent);
        let stiffened = |i: &usize| *i < ACTIONS || *i >= JOINTS;
        let rows: Vec<usize> = (0..self.unknowns()).filter(stiffened).collect();
        let mut trial = equations(&x)?;
        let mut before = trial.system.norm();
        for iteration in 0..ITERATIONS {
            if before <= TOLERANCE {
                for i in 0..ACTIONS {
                    let diagonal = trial.system.at(i, i);
                    if *diagonal < 0.5 * self.rest_stiffness(i) {
                        *diagonal += LEAST;
                    }
                }
                trial.system.factorize()?;
                return Ok(Solved {
                    unknowns: x,
                    history: trial.history,
                    system: trial.system,
                    axial: trial.axial,
                });
            }
            // Work that the unbalanced forces do on the correction. While they do some, the
            // energy of the bar decreases; past its minimum they oppose the correction. A
            // cracked or crushed section may give no stiffness, or a negative one: then part
            // of the elastic stiffness is added.
            let (mut step, mut first) = (vec![0.0; x.len()], 0.0);
            for part in ADDED {
                let mut stiffer = trial.system.clone();
                if part > 0.0 {
                    for &i in &rows {
                        *stiffer.at(i, i) += part;
                    }
                }
                let solvable = stiffer.factorize().is_ok();
                if solvable {
                    step = stiffer.solve(&stiffer.residual);
                    first = self.work(&trial.system, &step);
                }
                if solvable && (first >= 0.0 || iteration == 0) {
                    break;
                }
            }
            let (from, size) = (x, first.abs());
            let (mut part, mut low, mut high) = (1.0, (0.0, size), None);
            let mut cut = 0;
            loop {
                x = from.iter().zip(&step).map(|(x, s)| x + part * s).collect();
                trial = equations(&x)?;
                before = trial.system.norm();
                let work = self.work(&trial.system, &step);
                // The first correction brings the displacements of the ends.
                let enough = work.abs() <= 0.1 * size || (part == 1.0 && work.abs() <= 0.9 * size);
                if iteration == 0 || enough || before <= TOLERANCE || cut == MAX_CUTS {
                    break;
                }
                if work < 0.0 {
                    high = Some((part, work));
                } else {
                    low = (part, work);
                }
                part = match high {
                    // Zero of the line between both, away from the ends.
                    Some((end, against)) => {
                        low.0 + (end - low.0) * (low.1 / (low.1 - against)).clamp(0.1, 0.9)
                    }
                    // Softening drives the correction as much as at the start.
                    None => 2.0 * part,
                };
                cut += 1;
            }
            if !before.is_finite() {
                break;
            }
        }
        Err(unbalanced())
    }

    /// Scaled elastic stiffness of a strain of a section.
    fn rest_stiffness(&self, i: usize) -> Real {
        1.0 / self.flexibility[i % 3][i % 3]
    }

    /// Σ weight · residual · step over the strains of the sections and the joints.
    fn work(&self, system: &Equations, step: &[Real]) -> Real {
        let terms = system.residual.iter().zip(step).enumerate();
        terms
            .map(|(i, (r, s))| match i {
                i if i < ACTIONS => self.rule.weight[i / 3] * r * s,
                i if i < JOINTS => 0.0,
                _ => r * s,
            })
            .sum()
    }

    fn equations(
        &self,
        basic: &Basic,
        committed: &[Real],
        span: &Span,
        x: &[Real],
        bent: bool,
    ) -> EResult<Trial> {
        let (ea, r, l) = (self.axial, self.radius, self.length);
        let (n, one) = (self.unknowns(), self.section_start());
        let mut history = vec![0.0; committed.len() - n];
        let mut system = Equations::new(n, !bent);
        for (i, strain) in basic.strain.iter().enumerate() {
            let scale = if i == 0 { 1.0 } else { r };
            system.residual[ACTIONS + i] = strain * scale / l - span.missed[i];
        }
        let deflections = if bent {
            [0, 1].map(|plane| self.deflections(x, plane))
        } else {
            [[0.0; SECTIONS]; 2]
        };
        let axial = x[ACTIONS] + span.mean / ea;
        let scales = [1.0, r, r];
        for k in 0..SECTIONS {
            let e = 3 * k;
            let (sum, tangent) = self.section(
                k,
                [x[e], x[e + 1] / r, x[e + 2] / r],
                &committed[n + k * one..n + (k + 1) * one],
                &mut history[k * one..(k + 1) * one],
            )?;
            let (weight, at) = (self.rule.weight[k], self.rule.position[k]);
            system.residual[e] = x[ACTIONS] + (span.sections[k][0] - sum[0]) / ea;
            *system.at(e, ACTIONS) = -1.0;
            *system.at(ACTIONS, e) = weight;
            system.residual[ACTIONS] -= weight * x[e];
            for i in 0..3 {
                for j in 0..3 {
                    *system.at(e + i, e + j) = tangent[i][j] / (ea * scales[i] * scales[j]);
                }
            }
            for (plane, deflection) in deflections.iter().enumerate() {
                let (c, first) = (e + 1 + plane, ACTIONS + 1 + 2 * plane);
                // Deflection over the radius: the arm of N in units of M.
                let arm = deflection[k] * l / r;
                system.residual[c] = (at - 1.0) * x[first]
                    + at * x[first + 1]
                    + axial * arm
                    + (span.sections[k][1 + plane] - sum[1 + plane]) / (ea * r);
                for (column, value) in [(ACTIONS, arm), (first, at - 1.0), (first + 1, at)] {
                    *system.at(c, column) = -value;
                    *system.at(column, c) = weight * value;
                }
                system.residual[first] -= weight * (at - 1.0) * x[c];
                system.residual[first + 1] -= weight * at * x[c];
                // ½ ∫ w′² = −½ Σ weight·w·κ, so its derivative is that of the arm.
                system.residual[ACTIONS] -= weight * 0.5 * arm * x[c];
            }
        }
        if bent {
            let scale = axial * (l / r) * (l / r);
            for (i, row) in self.rule.slopes.iter().enumerate() {
                for (j, slope) in row.iter().enumerate() {
                    for plane in 0..2 {
                        let value = scale * slope / self.rule.weight[i + 1];
                        *system.at(3 * i + 4 + plane, 3 * j + 4 + plane) += value;
                    }
                }
            }
        }
        for (plane, shear) in self.shear.into_iter().enumerate() {
            let first = ACTIONS + 1 + 2 * plane;
            for i in [first, first + 1] {
                system.residual[i] -= shear * (x[first] + x[first + 1]);
                *system.at(i, first) += shear;
                *system.at(i, first + 1) += shear;
            }
        }
        let mut slopes = vec![0.0; self.joints.len()];
        self.joints(committed, span, x, &mut system, &mut history, &mut slopes)?;
        Ok(Trial {
            history,
            system,
            axial: slopes,
        })
    }

    /// Adds the rotations of the released ends and of the hinges.
    fn joints(
        &self,
        committed: &[Real],
        span: &Span,
        x: &[Real],
        system: &mut Equations,
        history: &mut [Real],
        slopes: &mut [Real],
    ) -> EResult<()> {
        let (ea, r, l) = (self.axial, self.radius, self.length);
        let moment = ea * r;
        for (joint, &(plane, end)) in self.joints.iter().enumerate() {
            let (row, action) = (JOINTS + joint, ACTIONS + 1 + 2 * plane + end);
            // Moment on the positive face of the end.
            let side = if end == 0 { -1.0 } else { 1.0 };
            system.residual[row] = side * x[action];
            *system.at(row, action) = -side;
            system.residual[action] -= side * x[row];
            *system.at(action, row) = side;
        }
        let mut at = SECTIONS * self.section_start();
        for (end, kind) in self.ends.iter().enumerate() {
            let End::Hinge(hinge) = kind else { continue };
            let found = self.joints.iter().position(|j| *j == (0, end));
            let first = found.unwrap_or_default();
            let stiffness = self.stiff[end];
            let mut rotation = [0.0; 2];
            for (plane, (axis, sign)) in ABOUT.into_iter().enumerate() {
                rotation[axis] = sign * x[JOINTS + first + plane] * l / r;
            }
            let start = self.unknowns() + at;
            let mut state = [0.0; HINGE_STATE];
            state.copy_from_slice(&committed[start..start + HINGE_STATE]);
            let axial = x[ACTIONS] * ea + span.sections[end * (SECTIONS - 1)][0];
            let response = hinge.respond(stiffness, rotation, axial, &state)?;
            history[at..at + HINGE_STATE].copy_from_slice(&response.trial_state);
            at += HINGE_STATE;
            for (plane, (axis, sign)) in ABOUT.into_iter().enumerate() {
                let (row, action) = (JOINTS + first + plane, ACTIONS + 1 + 2 * plane + end);
                system.residual[row] -= sign * response.moment[axis] / moment;
                for (other, (column, turned)) in ABOUT.into_iter().enumerate() {
                    let k = sign * turned * response.stiffness[axis][column];
                    *system.at(row, JOINTS + first + other) += k * l / r / moment;
                }
                let slope = sign * response.axial[axis] * ea / moment;
                *system.at(row, ACTIONS) += slope;
                slopes[first + plane] = slope;
                // The elastic rotation of the hinge is not of the bar.
                let own = moment / stiffness[axis] * r / l;
                system.residual[action] += own * x[action];
                *system.at(action, action) -= own;
            }
        }
        Ok(())
    }

    /// Right side of the equations for the change of the loads `rate`.
    pub(super) fn load_change(&self, solved: &Solved, rate: &Span) -> Vec<Real> {
        let (ea, r) = (self.axial, self.radius);
        let mut change = vec![0.0; self.unknowns()];
        for (k, forces) in rate.sections.iter().enumerate() {
            change[3 * k] = forces[0] / ea;
        }
        for plane in 0..2 {
            let deflections = if self.second_order {
                self.deflections(&solved.unknowns, plane)
            } else {
                [0.0; SECTIONS]
            };
            for (k, forces) in rate.sections.iter().enumerate() {
                let bent = rate.mean * deflections[k] * self.length;
                change[3 * k + 1 + plane] = (forces[1 + plane] + bent) / (ea * r);
            }
        }
        for (value, missed) in change[ACTIONS..].iter_mut().zip(rate.missed) {
            *value = -missed;
        }
        for (joint, &(_, end)) in self.joints.iter().enumerate() {
            let axial = rate.sections[end * (SECTIONS - 1)][0] / ea;
            change[JOINTS + joint] = -solved.axial[joint] * axial;
        }
        change
    }
}
