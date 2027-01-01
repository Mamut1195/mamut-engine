//! Internal equilibrium of the bar, at given displacements of its ends.
use super::damping::{Slowed, Viscous, DAMPING_STATE};
use super::dense::{unbalanced, Equations, Group, APART, BENT, ELASTIC};
use super::{Basic, End, PlasticFrame3D, Sections, Span, ABOUT};
use engine_core::{EResult, Real};
use engine_elements_frame::lobatto::SECTIONS;
use engine_laws::hinge::HINGE_STATE;

/// Three strains per section, by planes.
pub(super) const ACTIONS: usize = 3 * SECTIONS;
/// Start of the rotations of the joints, after N and two moments per plane.
pub(super) const JOINTS: usize = ACTIONS + 5;
/// Unknowns with every joint.
pub(super) const MOST: usize = JOINTS + 4;
/// Error allowed in strains and in forces over the elastic rigidity.
const TOLERANCE: Real = 1e-14;
const ITERATIONS: usize = 100;
const MAX_CUTS: usize = 8;
/// Part of the elastic stiffness that a section keeps in the tangent of the bar once it has
/// lost half: a cracked section without forces is not a mechanism.
const LEAST: Real = 1e-8;
/// Parts of the elastic stiffness to add where the bar has none.
const ADDED: [Real; 6] = [0.0, 1e-4, 1e-3, 1e-2, 0.1, 1.0];

/// Equations of the bar at some unknowns; in internal equilibrium once solved.
pub(super) struct Solved {
    /// Strains of each section or mode, N and the end moments without the span loads, and rotations
    /// of the joints; all scaled.
    pub unknowns: [Real; MOST],
    /// Trial history of the sections and then of the hinges.
    pub history: Vec<Real>,
    /// Equations at that point.
    pub system: Equations,
    /// Derivative of the moment of each joint with respect to the axial force, scaled.
    pub axial: [Real; MOST - JOINTS],
    /// The damping between the hinges, if the bar has it.
    pub slowed: Slowed,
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

    /// Deflection from the chord for each curvature in each plane, over the radius: the arm of
    /// N in units of M.
    fn arms(&self, x: &[Real; MOST]) -> [[Real; 2]; SECTIONS] {
        let scale = self.length / self.radius * (self.length / self.radius);
        let mut out = [[0.0; 2]; SECTIONS];
        for (out, row) in out[1..].iter_mut().zip(&self.basis.bending) {
            for &(j, h) in row.iter().filter(|(_, h)| *h != 0.0) {
                out[0] -= scale * h * x[3 * j + 4];
                out[1] -= scale * h * x[3 * j + 5];
            }
        }
        out
    }

    /// Strains and end actions that satisfy, scaled: at each section and joint, resistance =
    /// equilibrium; along the bar, ∫ strain = `basic`.
    pub(super) fn solve(&self, basic: &Basic, committed: &[Real], span: &Span) -> EResult<Solved> {
        self.check(committed)?;
        self.solve_moving(basic, committed, span, &self.held(committed))
    }

    /// The same with some damping between the hinges.
    pub(super) fn solve_moving(
        &self,
        basic: &Basic,
        committed: &[Real],
        span: &Span,
        viscous: &Viscous,
    ) -> EResult<Solved> {
        self.check(committed)?;
        let mut accepted = [0.0; MOST];
        accepted[..self.unknowns()].copy_from_slice(&committed[..self.unknowns()]);
        self.basis.project(&self.rule, &mut accepted);
        let solve = |x, bent| self.solve_from(basic, (committed, viscous), span, x, bent);
        match solve(accepted, self.second_order) {
            // Far away: first without the moment of the axial force on the deflection.
            Err(_) if self.second_order => solve(solve(accepted, false)?.unknowns, true),
            solved => solved,
        }
    }

    fn solve_from(
        &self,
        basic: &Basic,
        (committed, viscous): (&[Real], &Viscous),
        span: &Span,
        x: [Real; MOST],
        bent: bool,
    ) -> EResult<Solved> {
        let mut trial = Solved {
            unknowns: x,
            history: vec![0.0; committed.len() - self.unknowns()],
            system: Equations::new(&self.constant, self.unknowns(), self.groups(bent)),
            axial: [0.0; MOST - JOINTS],
            slowed: Slowed::default(),
        };
        let from = (committed, viscous);
        self.equations(basic, from, span, bent, &mut trial)?;
        let mut before = trial.system.norm();
        for iteration in 0..ITERATIONS {
            if before <= TOLERANCE {
                return Ok(trial);
            }
            // Work that the unbalanced forces do on the correction. While they do some, the
            // energy of the bar decreases; past its minimum they oppose the correction. A
            // cracked or crushed section may give no stiffness, or a negative one: then part
            // of the elastic stiffness is added.
            let (mut step, mut first) = ([0.0; MOST], 0.0);
            for part in ADDED {
                let solvable = trial.system.factorize(part).is_ok();
                if solvable {
                    step = trial.system.solve(&trial.system.residual);
                    first = self.work(&trial.system, &step);
                }
                if solvable && (first >= 0.0 || iteration == 0) {
                    break;
                }
            }
            let (start, size) = (trial.unknowns, first.abs());
            let (mut part, mut low, mut high) = (1.0, (0.0, size), None);
            let mut cut = 0;
            loop {
                for (x, (from, step)) in trial.unknowns.iter_mut().zip(start.iter().zip(&step)) {
                    *x = from + part * step;
                }
                self.equations(basic, from, span, bent, &mut trial)?;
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

    /// Factorizes the equations of a bar in equilibrium, for its tangent.
    pub(super) fn factorize(&self, solved: &mut Solved) -> EResult<()> {
        for i in 0..ACTIONS {
            let diagonal = solved.system.at(i, i);
            if *diagonal < 0.5 * self.rest_stiffness(i) {
                *diagonal += LEAST;
            }
        }
        solved.system.factorize(0.0)
    }

    /// History that a bar in equilibrium leaves, with the strains of its sections.
    pub(super) fn history(&self, solved: &Solved) -> Vec<Real> {
        let mut unknowns = solved.unknowns;
        self.basis.expand(&mut unknowns);
        [&unknowns[..self.unknowns()], &solved.history].concat()
    }

    /// Scaled elastic stiffness of a strain of a section.
    fn rest_stiffness(&self, i: usize) -> Real {
        1.0 / self.flexibility[i % 3][i % 3]
    }

    /// Σ weight · residual · step over the strains of the sections and the joints.
    fn work(&self, system: &Equations, step: &[Real; MOST]) -> Real {
        let terms = system.residual.iter().zip(step).enumerate();
        terms
            .map(|(i, (r, s))| match i {
                i if i < ACTIONS && i % 3 == 0 => self.rule.weight[i / 3] * r * s,
                i if i < ACTIONS => self.basis.weight[i / 3] * r * s,
                i if i < JOINTS => 0.0,
                _ => r * s,
            })
            .sum()
    }

    fn groups(&self, bent: bool) -> &'static [Group] {
        match (&self.sections, bent) {
            (Sections::Elastic(_), _) => &ELASTIC,
            (Sections::Fibers(_), false) => &APART,
            (Sections::Fibers(_), true) => &BENT,
        }
    }

    /// Coefficients of the equations that do not change with the unknowns: equilibrium,
    /// shear, joints, and the sections if they are elastic.
    pub(super) fn constants(&self) -> Vec<[Real; MOST]> {
        let (ea, r) = (self.axial, self.radius);
        let mut matrix = vec![[0.0; MOST]; MOST];
        for k in 0..SECTIONS {
            let e = 3 * k;
            matrix[e][ACTIONS] = -1.0;
            matrix[ACTIONS][e] = self.rule.weight[k];
            if let Sections::Elastic([axial, first, second]) = self.sections {
                for (i, rigidity) in [axial / ea, first / ea / r / r, second / ea / r / r]
                    .into_iter()
                    .enumerate()
                {
                    matrix[e + i][e + i] = rigidity;
                }
            }
            for plane in 0..2 {
                let (c, first) = (e + 1 + plane, ACTIONS + 1 + 2 * plane);
                for (end, value) in self.basis.arms[k].into_iter().enumerate() {
                    matrix[c][first + end] = -value;
                    matrix[first + end][c] = self.basis.weight[k] * value;
                }
            }
        }
        for (plane, shear) in self.shear.into_iter().enumerate() {
            let first = ACTIONS + 1 + 2 * plane;
            for i in [first, first + 1] {
                matrix[i][first] += shear;
                matrix[i][first + 1] += shear;
            }
        }
        for (joint, &(plane, end)) in self.joints.iter().enumerate() {
            let (row, action) = (JOINTS + joint, ACTIONS + 1 + 2 * plane + end);
            matrix[row][action] = -side(end);
            matrix[action][row] = side(end);
            matrix[action][action] -= self.own[end][plane];
        }
        matrix
    }

    /// Writes the equations at the unknowns of `trial`, and the history that they leave.
    fn equations(
        &self,
        basic: &Basic,
        (committed, viscous): (&[Real], &Viscous),
        span: &Span,
        bent: bool,
        trial: &mut Solved,
    ) -> EResult<()> {
        let (ea, r, l) = (self.axial, self.radius, self.length);
        let (n, one) = (self.unknowns(), self.section_start());
        let Solved {
            unknowns: x,
            history,
            system,
            axial: slopes,
            slowed,
        } = trial;
        let x = &*x;
        for (i, strain) in basic.strain.iter().enumerate() {
            let scale = if i == 0 { 1.0 } else { r };
            system.residual[ACTIONS + i] = strain * scale / l - span.missed[i];
        }
        let none = [[0.0; 2]; SECTIONS];
        let (arms, bows) = if bent {
            // −½ ∫ w′² of the free deflection alone.
            let [first, second] = span.bow;
            let slenderness = l / r;
            let shorter = slenderness * slenderness * (first * first + second * second) / 24.0;
            system.residual[ACTIONS] += shorter;
            (self.arms(x), span.bent)
        } else {
            (none, none)
        };
        let (force, moment) = (1.0 / ea, 1.0 / (ea * r));
        let axial = x[ACTIONS] + span.mean / ea;
        let scales = [1.0, r, r];
        let fibers = matches!(self.sections, Sections::Fibers(_));
        for k in 0..SECTIONS {
            let e = 3 * k;
            // N and moments of the section, scaled.
            let resisted = if fibers {
                let (sum, tangent) = self.section(
                    k,
                    [x[e], x[e + 1] / r, x[e + 2] / r],
                    &committed[n + k * one..n + (k + 1) * one],
                    &mut history[k * one..(k + 1) * one],
                )?;
                for i in 0..3 {
                    for j in 0..3 {
                        *system.at(e + i, e + j) = tangent[i][j] / (ea * scales[i] * scales[j]);
                    }
                }
                [sum[0] * force, sum[1] * moment, sum[2] * moment]
            } else {
                [e, e + 1, e + 2].map(|i| self.constant[i][i] * x[i])
            };
            let (weight, [near, far]) = (self.basis.weight[k], self.basis.arms[k]);
            system.residual[e] = x[ACTIONS] + span.sections[k][0] * force - resisted[0];
            system.residual[ACTIONS] -= self.rule.weight[k] * x[e];
            for (plane, (arm, bow)) in arms[k].into_iter().zip(bows[k]).enumerate() {
                let arm = arm + bow;
                let (c, first) = (e + 1 + plane, ACTIONS + 1 + 2 * plane);
                system.residual[c] = near * x[first]
                    + far * x[first + 1]
                    + axial * arm
                    + span.sections[k][1 + plane] * moment
                    - resisted[1 + plane];
                *system.at(c, ACTIONS) = -arm;
                *system.at(ACTIONS, c) = weight * arm;
                system.residual[first] -= weight * near * x[c];
                system.residual[first + 1] -= weight * far * x[c];
                // ½ ∫ w′² = −½ Σ weight·w·κ, so its derivative is that of the arm. The free
                // curvature joins each one twice: with its deflection and with that of x.
                system.residual[ACTIONS] -= weight * 0.5 * (arm + bow) * x[c];
            }
        }
        if bent {
            let scale = axial * (l / r) * (l / r);
            for (i, row) in self.basis.bending.iter().enumerate() {
                for plane in 0..2 {
                    let at = 3 * i + 4 + plane;
                    let own = if fibers {
                        *system.at(at, at)
                    } else {
                        self.constant[at][at]
                    };
                    for &(j, h) in row.iter().filter(|(_, h)| *h != 0.0) {
                        let own = if i == j { own } else { 0.0 };
                        *system.at(at, 3 * j + 4 + plane) = own + scale * h;
                    }
                }
            }
        }
        for (plane, shear) in self.shear.into_iter().enumerate() {
            let first = ACTIONS + 1 + 2 * plane;
            for i in [first, first + 1] {
                system.residual[i] -= shear * (x[first] + x[first + 1]);
            }
        }
        self.joints(
            (committed, viscous),
            span,
            x,
            system,
            (history, slopes, slowed),
        )
    }

    /// Adds the rotations of the released ends and of the hinges.
    fn joints(
        &self,
        (committed, viscous): (&[Real], &Viscous),
        span: &Span,
        x: &[Real; MOST],
        system: &mut Equations,
        (history, slopes, slowed): (&mut [Real], &mut [Real], &mut Slowed),
    ) -> EResult<()> {
        let (ea, r, l) = (self.axial, self.radius, self.length);
        let (slenderness, moment) = (l / r, 1.0 / (ea * r));
        let (turn, slant) = (slenderness * moment, 1.0 / r);
        for (joint, &(plane, end)) in self.joints.iter().enumerate() {
            let (row, action) = (JOINTS + joint, ACTIONS + 1 + 2 * plane + end);
            system.residual[row] = side(end) * x[action];
            system.residual[action] -= side(end) * x[row] - self.own[end][plane] * x[action];
        }
        let mut at = SECTIONS * self.section_start();
        let mut turned = Vec::new();
        for (end, kind) in self.ends.iter().enumerate() {
            let End::Hinge(hinge) = kind else { continue };
            let found = self.joints.iter().position(|j| *j == (0, end));
            let first = found.unwrap_or_default();
            let stiffness = self.stiff[end];
            let mut rotation = [0.0; 2];
            for (plane, (axis, sign)) in ABOUT.into_iter().enumerate() {
                rotation[axis] = sign * x[JOINTS + first + plane] * slenderness;
            }
            let start = self.unknowns() + at;
            let mut state = [0.0; HINGE_STATE];
            state.copy_from_slice(&committed[start..start + HINGE_STATE]);
            let axial = x[ACTIONS] * ea + span.sections[end * (SECTIONS - 1)][0] + viscous.axial();
            let response = hinge.respond(stiffness, rotation, axial, &state)?;
            history[at..at + HINGE_STATE].copy_from_slice(&response.trial_state);
            at += HINGE_STATE;
            for (plane, (axis, sign)) in ABOUT.into_iter().enumerate() {
                let row = JOINTS + first + plane;
                system.residual[row] -= sign * response.moment[axis] * moment;
                if self.damping.is_some() {
                    // It joins both hinges, and adds to what is here.
                    for column in JOINTS..JOINTS + self.joints.len() {
                        *system.at(row, column) = 0.0;
                    }
                }
                for (other, (column, turned)) in ABOUT.into_iter().enumerate() {
                    let k = sign * turned * response.stiffness[axis][column];
                    *system.at(row, JOINTS + first + other) = k * turn;
                }
                let slope = sign * response.axial[axis] * slant;
                *system.at(row, ACTIONS) = slope;
                slopes[first + plane] = slope;
            }
            if self.damping.is_some() {
                let step = [0, 1].map(|axis| response.trial_state[axis] - state[axis]);
                turned.push(self.turned((end, first), step, &response));
            }
        }
        if self.damping.is_none() {
            return Ok(());
        }
        *slowed = self.dampen(viscous, &turned);
        history[at..at + DAMPING_STATE].copy_from_slice(&slowed.actions);
        for hinge in &turned {
            for plane in 0..2 {
                let (row, own) = (JOINTS + hinge.first + plane, self.own[hinge.end][plane]);
                let action = 1 + 2 * plane + hinge.end;
                let (side, felt) = (side(hinge.end), slowed.actions[action] * moment);
                system.residual[row] += side * felt;
                // What the elastic stiffness of the hinge turns is not of the bar.
                system.residual[ACTIONS + action] += own * felt;
                let joints = JOINTS..JOINTS + self.joints.len();
                let columns = std::iter::once(ACTIONS).chain(joints);
                for (column, slope) in columns.zip(slowed.along[action]) {
                    *system.at(row, column) -= side * slope * moment;
                    *system.at(ACTIONS + action, column) =
                        self.constant[ACTIONS + action][column] - own * slope * moment;
                }
            }
        }
        Ok(())
    }

    /// Right side of the equations for the change of the loads `rate`.
    pub(super) fn load_change(&self, solved: &Solved, span: &Span, rate: &Span) -> [Real; MOST] {
        let (ea, r) = (self.axial, self.radius);
        let mut change = [0.0; MOST];
        for (k, forces) in rate.sections.iter().enumerate() {
            change[3 * k] = forces[0] / ea;
        }
        let arms = if self.second_order {
            self.arms(&solved.unknowns)
        } else {
            [[0.0; 2]; SECTIONS]
        };
        for (k, (forces, arm)) in rate.sections.iter().zip(arms).enumerate() {
            for plane in 0..2 {
                let arm = arm[plane] + span.bent[k][plane];
                change[3 * k + 1 + plane] = (forces[1 + plane] / r + rate.mean * arm) / ea;
            }
        }
        for (value, missed) in change[ACTIONS..].iter_mut().zip(rate.missed) {
            *value = -missed;
        }
        if self.second_order {
            let axial = solved.unknowns[ACTIONS] + span.mean / ea;
            for (k, bent) in rate.bent.into_iter().enumerate() {
                for (plane, arm) in bent.into_iter().enumerate() {
                    let c = 3 * k + 1 + plane;
                    change[c] += axial * arm;
                    change[ACTIONS] -= self.basis.weight[k] * arm * solved.unknowns[c];
                }
            }
            let slenderness = self.length / r;
            let bows = span.bow.iter().zip(rate.bow).map(|(now, more)| now * more);
            change[ACTIONS] += slenderness * slenderness * bows.sum::<Real>() / 12.0;
        }
        for (joint, &(_, end)) in self.joints.iter().enumerate() {
            let axial = rate.sections[end * (SECTIONS - 1)][0] / ea;
            change[JOINTS + joint] = -solved.axial[joint] * axial;
        }
        change
    }
}

/// Sign of the moment on the positive face of an end.
pub(super) fn side(end: usize) -> Real {
    if end == 0 {
        -1.0
    } else {
        1.0
    }
}
