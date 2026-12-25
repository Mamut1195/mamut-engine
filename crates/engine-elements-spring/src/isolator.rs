//! Seismic isolators under a building: rubber, with or without a lead core, and pendulums that
//! slide on a dish.
//!
//! The axis is vertical, along global Z, and the first node is the lower one; with one node, the
//! lower end is the ground. Both horizontal directions work together. With `h` the height, `t`
//! the rotation of the axis, a part of that of each end, and Δ the relative displacements:
//!
//! `d = [Δx − h·ty, Δy + h·tx]` and `e = Δz + Δx·ty − Δy·tx − h·(tx² + ty²)/2`.
//!
//! The forces are the derivatives of the energy in `d` and `e`, so the element is in equilibrium
//! with its height and with the moment of the weight on the displacement, which can be large.
//!
//! - Rubber: `V = k·d`. With lead, a part in parallel, stiffness `initial − k`, yields when its
//!   force reaches `strength` in any direction.
//! - Pendulum: the dish raises the weight P by `d²/2R`, which gives `V = P·d/R`, and friction
//!   opposes the motion with up to `friction·P`. It does not pull: when it lifts there is no
//!   force. The coefficient of friction does not change with the speed or the pressure.
//!
//! Vertically it is elastic. History is the horizontal displacement that has yielded or slid.
//! Own derivation in `provenance/ENG-ANL-018.md`.

use crate::{finite, invalid, vector};
use engine_contracts::{
    Element, ElementCtx, ElementOutput, ElementResponse, IsolatorState, MassKind, MemberLoad,
    StationResult,
};
use engine_core::math;
use engine_core::{ContractId, Dim, Dof, EResult, Real};
use engine_linalg::DMat;

const DOFS: [Dof; 6] = [Dof::Ux, Dof::Uy, Dof::Uz, Dof::Rx, Dof::Ry, Dof::Rz];

/// What resists horizontally.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IsolatorKind {
    /// Elastic rubber.
    Rubber {
        /// Horizontal stiffness, N/m.
        stiffness: Real,
    },
    /// Rubber with a core that yields.
    LeadRubber {
        /// Stiffness after yielding, N/m.
        stiffness: Real,
        /// Stiffness before yielding, N/m; greater than the other one.
        initial_stiffness: Real,
        /// Force at zero displacement of a wide cycle, N.
        strength: Real,
    },
    /// Slider on a spherical dish.
    FrictionPendulum {
        /// Radius of the motion, m.
        radius: Real,
        /// Coefficient of friction.
        friction: Real,
        /// Stiffness before sliding, N/m.
        initial_stiffness: Real,
    },
}

/// Data of an [`Isolator`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsolatorParams {
    /// Horizontal behavior.
    pub kind: IsolatorKind,
    /// Stiffness in compression, N/m.
    pub vertical_stiffness: Real,
    /// Stiffness in tension, N/m. A pendulum has none.
    pub tension_stiffness: Real,
    /// Part of the moment of the weight on the displacement, and of the shear on the height,
    /// that the lower end takes: 0.5 for rubber, 1 for a dish below, 0 for a dish above.
    pub moment_at_bottom: Real,
}

/// Element `isolator`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Isolator {
    params: IsolatorParams,
    grounded: bool,
}

/// Forces and the pieces of the tangent at one displacement.
struct Trial {
    tilt: [Real; 2],
    slide: [Real; 2],
    axial: Real,
    shear: [Real; 2],
    /// Derivative of the shear along the displacement, without the change of the axial force.
    stiffness: [[Real; 2]; 2],
    /// Derivative of the axial force, and of the elongation of the contact along `slide`.
    vertical: Real,
    rise: [Real; 2],
    elongation: Real,
    yielded: [Real; 2],
}

impl Isolator {
    /// Isolator between two nodes, or from the ground if `grounded`.
    ///
    /// # Errors
    /// ENG-E-0008 for nonfinite values; ENG-E-0010 for a stiffness, strength, or radius that is
    /// not positive, an initial stiffness that is not greater than the final one, a pendulum
    /// that pulls, or a part of the moment outside `[0, 1]`.
    pub fn new(params: IsolatorParams, grounded: bool) -> EResult<Self> {
        let positive = |value: Real, name: &str| {
            if finite(value, name)? > 0.0 {
                Ok(())
            } else {
                Err(invalid(&format!("Isolator: {name} must be positive.")))
            }
        };
        positive(params.vertical_stiffness, "vertical_stiffness")?;
        if finite(params.tension_stiffness, "tension_stiffness")? < 0.0 {
            return Err(invalid("Isolator: tension_stiffness must not be negative."));
        }
        if !(0.0..=1.0).contains(&finite(params.moment_at_bottom, "moment_at_bottom")?) {
            return Err(invalid("Isolator: moment_at_bottom goes from 0 to 1."));
        }
        match params.kind {
            IsolatorKind::Rubber { stiffness } => positive(stiffness, "stiffness")?,
            IsolatorKind::LeadRubber {
                stiffness,
                initial_stiffness,
                strength,
            } => {
                positive(stiffness, "stiffness")?;
                positive(initial_stiffness, "initial_stiffness")?;
                positive(strength, "strength")?;
                if initial_stiffness <= stiffness {
                    return Err(invalid(
                        "Isolator: initial_stiffness must exceed stiffness, which is the one after yielding.",
                    ));
                }
            }
            IsolatorKind::FrictionPendulum {
                radius,
                friction,
                initial_stiffness,
            } => {
                positive(radius, "radius")?;
                positive(initial_stiffness, "initial_stiffness")?;
                if finite(friction, "friction")? < 0.0 {
                    return Err(invalid("Isolator: friction must not be negative."));
                }
                if params.tension_stiffness != 0.0 {
                    return Err(invalid(
                        "Isolator: a pendulum lifts instead of pulling; leave out tension_stiffness.",
                    ));
                }
            }
        }
        Ok(Self { params, grounded })
    }

    /// Data given.
    pub fn params(&self) -> &IsolatorParams {
        &self.params
    }

    fn height(&self, ctx: &ElementCtx<'_>) -> EResult<Real> {
        if ctx.dim != Dim::D3 {
            return Err(invalid("Isolator: it needs D3 nodes."));
        }
        self.check_place(ctx.coords)
    }

    /// Height, m, between these ends. ENG-E-0010 unless the second one is above the first one,
    /// or if there are not as many as nodes.
    pub fn check_place(&self, coords: &[[Real; 3]]) -> EResult<Real> {
        for point in coords {
            vector(point, 3, "Coordinates (m)")?;
        }
        let [low, high] = match coords {
            [_] if self.grounded => return Ok(0.0),
            [low, high] if !self.grounded => [low, high],
            _ => return Err(invalid("Isolator: it needs one or two nodes.")),
        };
        let height = high[2] - low[2];
        let aside = math::hypot(high[0] - low[0], high[1] - low[1]);
        if height < 0.0 || aside > 1e-6 * (1.0 + height) {
            return Err(invalid(
                "Isolator: its second node goes above the first one, on the same vertical.",
            ));
        }
        Ok(height)
    }

    /// Relative displacement and rotation of the axis.
    fn relative(&self, u: &[Real]) -> ([Real; 3], [Real; 2]) {
        let part = self.params.moment_at_bottom;
        let (low, high) = if self.grounded {
            ([0.0; 6].as_slice(), u)
        } else {
            u.split_at(6)
        };
        let moved = std::array::from_fn(|i| high[i] - low[i]);
        let turned = [3, 4].map(|i| part * low[i] + (1.0 - part) * high[i]);
        (moved, turned)
    }

    fn trial(&self, height: Real, u: &[Real], committed: &[Real]) -> EResult<Trial> {
        vector(u, 6 * self.n_nodes(), "Displacements of the isolator")?;
        vector(committed, 2, "Accepted history of the isolator")?;
        let ([x, y, z], tilt) = self.relative(u);
        let slide = [x - height * tilt[1], y + height * tilt[0]];
        let mut elongation =
            z + x * tilt[1] - y * tilt[0] - 0.5 * height * (tilt[0] * tilt[0] + tilt[1] * tilt[1]);
        let mut rise = [0.0; 2];
        if let IsolatorKind::FrictionPendulum { radius, .. } = self.params.kind {
            elongation -= (slide[0] * slide[0] + slide[1] * slide[1]) / (2.0 * radius);
            rise = slide.map(|d| -d / radius);
        }
        let vertical = if elongation > 0.0 {
            self.params.tension_stiffness
        } else {
            self.params.vertical_stiffness
        };
        let axial = vertical * elongation;
        // Elastic part, and what yields or slides, in parallel with it.
        let (elastic, initial, limit) = match self.params.kind {
            IsolatorKind::Rubber { stiffness } => (stiffness, 0.0, 0.0),
            IsolatorKind::LeadRubber {
                stiffness,
                initial_stiffness,
                strength,
            } => (stiffness, initial_stiffness - stiffness, strength),
            IsolatorKind::FrictionPendulum {
                friction,
                initial_stiffness,
                ..
            } => (0.0, initial_stiffness, friction * (-axial).max(0.0)),
        };
        let force = [0, 1].map(|i| initial * (slide[i] - committed[i]));
        let size = math::hypot(force[0], force[1]);
        let (mut own, mut tangent) = (force, [[initial, 0.0], [0.0, initial]]);
        let mut yielded = [committed[0], committed[1]];
        if size > limit {
            let along = force.map(|f| f / size);
            own = along.map(|a| limit * a);
            yielded = [0, 1].map(|i| slide[i] - own[i] / initial);
            let across = initial * limit / size;
            tangent = [0, 1].map(|i| {
                [0, 1].map(|j| across * (Real::from(u8::from(i == j)) - along[i] * along[j]))
            });
        }
        for (i, row) in tangent.iter_mut().enumerate() {
            row[i] += elastic;
        }
        Ok(Trial {
            tilt,
            slide,
            axial: finite(axial, "Axial force of the isolator")?,
            shear: [0, 1].map(|i| own[i] + elastic * slide[i]),
            stiffness: tangent,
            vertical,
            rise,
            elongation,
            yielded,
        })
    }

    /// Derivatives of `slide` and of the elongation along Δx, Δy, Δz, tx, and ty.
    fn shapes(height: Real, moved: [Real; 3], trial: &Trial) -> [[Real; 5]; 3] {
        let slide = [[1.0, 0.0, 0.0, 0.0, -height], [0.0, 1.0, 0.0, height, 0.0]];
        let [tx, ty] = trial.tilt;
        let mut axial = [
            ty,
            -tx,
            1.0,
            -moved[1] - height * tx,
            moved[0] - height * ty,
        ];
        for (rise, row) in trial.rise.iter().zip(&slide) {
            for (value, s) in axial.iter_mut().zip(row) {
                *value += rise * s;
            }
        }
        [slide[0], slide[1], axial]
    }

    /// Coefficients of the end displacements in Δx, Δy, Δz, tx, and ty.
    fn map(&self) -> Vec<[Real; 5]> {
        let part = self.params.moment_at_bottom;
        let end = |sign: Real, share: Real| {
            let mut rows = vec![[0.0; 5]; 6];
            for (i, row) in rows.iter_mut().take(3).enumerate() {
                row[i] = sign;
            }
            rows[3][3] = share;
            rows[4][4] = share;
            rows
        };
        let mut rows = if self.grounded {
            Vec::new()
        } else {
            end(-1.0, part)
        };
        rows.extend(end(1.0, 1.0 - part));
        rows
    }

    /// Forces on Δx, Δy, Δz, tx, and ty.
    fn forces(shapes: &[[Real; 5]; 3], trial: &Trial) -> [Real; 5] {
        let along = [trial.shear[0], trial.shear[1], trial.axial];
        std::array::from_fn(|i| (0..3).map(|a| shapes[a][i] * along[a]).sum())
    }

    fn end_forces(&self, forces: &[Real; 5]) -> Vec<Real> {
        let rows = self.map();
        rows.iter()
            .map(|row| row.iter().zip(forces).map(|(a, f)| a * f).sum())
            .collect()
    }
}

impl Element for Isolator {
    fn kind(&self) -> &'static str {
        "isolator"
    }

    fn contract(&self) -> ContractId {
        ContractId::new("element", 1, 0)
    }

    fn n_nodes(&self) -> usize {
        if self.grounded {
            1
        } else {
            2
        }
    }

    fn dofs_per_node(&self) -> &'static [Dof] {
        &DOFS
    }

    /// The friction changes with the axial force, which the tangent leaves out: with a very
    /// stiff vertical it would not be positive.
    fn symmetrized(&self) -> bool {
        matches!(self.params.kind, IsolatorKind::FrictionPendulum { friction, .. } if friction > 0.0)
    }

    fn state_len(&self) -> usize {
        2
    }

    fn initial_state(&self) -> Vec<Real> {
        vec![0.0; 2]
    }

    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse> {
        let height = self.height(ctx)?;
        let trial = self.trial(height, u_e, committed)?;
        let shapes = Self::shapes(height, self.relative(u_e).0, &trial);
        let forces = Self::forces(&shapes, &trial);
        let mut tangent = [[0.0; 5]; 5];
        for (i, row) in tangent.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                *value = trial.vertical * shapes[2][i] * shapes[2][j];
                for (a, stiffness) in trial.stiffness.iter().enumerate() {
                    for (b, k) in stiffness.iter().enumerate() {
                        *value += k * shapes[a][i] * shapes[b][j];
                    }
                    // Of the rise on the dish.
                    if let IsolatorKind::FrictionPendulum { radius, .. } = self.params.kind {
                        *value -= trial.axial / radius * shapes[a][i] * shapes[a][j];
                    }
                }
            }
        }
        // Second derivatives of the elongation: Δx·ty − Δy·tx − h·t²/2.
        for (i, j, value) in [(0, 4, 1.0), (1, 3, -1.0)] {
            tangent[i][j] += value * trial.axial;
            tangent[j][i] += value * trial.axial;
        }
        for i in [3, 4] {
            tangent[i][i] -= height * trial.axial;
        }
        let map = self.map();
        let n = map.len();
        let mut values = vec![0.0; n * n];
        for (p, a) in map.iter().enumerate() {
            for (q, b) in map.iter().enumerate().take(p + 1) {
                let mut sum = 0.0;
                for (i, left) in a.iter().enumerate().filter(|(_, v)| **v != 0.0) {
                    for (j, right) in b.iter().enumerate() {
                        sum += left * tangent[i][j] * right;
                    }
                }
                // Both halves from one sum, so that rounding does not tell them apart.
                values[n * p + q] = finite(sum, "Tangent of the isolator")?;
                values[n * q + p] = sum;
            }
        }
        let tangent = DMat::new(n, n, values)?;
        Ok(ElementResponse {
            internal_force: self.end_forces(&forces),
            tangent,
            trial_state: trial.yielded.to_vec(),
        })
    }

    fn mass(&self, ctx: &ElementCtx<'_>, _kind: MassKind) -> EResult<Option<DMat>> {
        self.height(ctx).map(|_| None)
    }

    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
    ) -> EResult<Option<DMat>> {
        self.height(ctx).map(|_| None)
    }

    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>> {
        self.height(ctx)?;
        crate::loads::validate(load)?;
        Ok(vec![0.0; 6 * self.n_nodes()])
    }

    /// End forces in the global DOFs of the nodes. The stations have `N` along Z, `Vy` along X,
    /// and `Vz` along Y.
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput> {
        for load in loads {
            crate::loads::validate(load)?;
        }
        let height = self.height(ctx)?;
        let trial = self.trial(height, u_e, committed)?;
        let shapes = Self::shapes(height, self.relative(u_e).0, &trial);
        let forces = Self::forces(&shapes, &trial);
        let part = self.params.moment_at_bottom;
        let stations = stations.iter().map(|&position| {
            finite(position, "Station x/L")?;
            let moment = |value: Real| (position - part) * value;
            Ok(StationResult {
                position,
                forces_local: [
                    forces[2],
                    forces[0],
                    forces[1],
                    0.0,
                    moment(forces[3]),
                    moment(forces[4]),
                ],
            })
        });
        Ok(ElementOutput {
            stations: stations.collect::<EResult<Vec<_>>>()?,
            end_forces_local: self.end_forces(&forces),
        })
    }

    fn isolator_state(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Option<IsolatorState>> {
        let trial = self.trial(self.height(ctx)?, u_e, committed)?;
        // Along the axis of the isolator, with the push of the dish.
        let force = [0, 1].map(|i| trial.shear[i] + trial.axial * trial.rise[i]);
        Ok(Some(IsolatorState {
            displacement: trial.slide,
            force,
            axial_force: trial.axial,
            elongation: trial.elongation,
        }))
    }
}
