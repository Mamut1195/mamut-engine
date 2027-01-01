//! Viscous damping of the elastic part of a bar between its plastic hinges.
//!
//! The bar is a solid of Kelvin and Voigt, in series with the hinges: each one resists the
//! elastic moment of its end and that of the damping together, so their sum never passes the
//! strength. The damping follows the velocity of the bar without the plastic rotation of the
//! step. Derivation: `provenance/ENG-ELM-017.md`.
use super::solve::{Solved, ACTIONS, JOINTS, MOST};
use super::{invalid, Basic, End, PlasticFrame3D, Span, ABOUT};
use crate::{finite, Matrix};
use engine_core::{EResult, Real};

/// Actions of the damping that the history keeps: N, and the end moments of each plane.
pub(super) const DAMPING_STATE: usize = 5;

/// Damping of a bar: its stiffness without hinges by a time.
#[derive(Clone)]
pub(super) struct Damping {
    /// Of the strains of [`Basic`] to N and the end moments, by that time: N·s/m, N·m·s.
    viscosity: [[Real; 5]; 5],
}

/// The damping while the bar is solved.
#[derive(Clone, Copy, Default)]
pub(super) struct Viscous {
    /// Its actions if the hinges do not turn.
    still: [Real; 5],
    /// What the actions lose for a unit plastic rotation at each end, N·m/rad.
    lost: [[Real; 5]; 5],
}

impl Viscous {
    /// Axial force of the damping, which no hinge changes.
    pub fn axial(&self) -> Real {
        self.still[0]
    }
}

/// What [`PlasticFrame3D::dampen`] finds.
#[derive(Clone, Copy, Default)]
pub(super) struct Slowed {
    /// Actions of the damping.
    pub actions: [Real; 5],
    /// Their derivatives with respect to the unknown N and the rotation of each joint, scaled.
    pub along: [[Real; 1 + MOST - JOINTS]; 5],
    /// The same for the axial force of the damping itself, per N.
    pushed: [Real; 5],
}

/// A hinge at some rotations.
pub(super) struct Turned {
    pub end: usize,
    /// Place of its first joint.
    pub first: usize,
    /// Plastic rotation in the step in each plane.
    pub rotation: [Real; 2],
    /// Its derivatives with respect to the scaled rotations of both planes, and to N.
    pub along: [[Real; 2]; 2],
    pub axial: [Real; 2],
}

impl PlasticFrame3D {
    /// Same bar with a viscous damping of `time` seconds by its stiffness at rest. The matrix
    /// `time · K` is of the caller: [`Element::respond_moving`] gives what the plastic rotation of
    /// the hinges takes away from it. ENG-E-0010 for a negative time or fibers, which yield too.
    ///
    /// [`Element::respond_moving`]: engine_contracts::Element::respond_moving
    pub fn with_damping(mut self, time: Real) -> EResult<Self> {
        if finite(time, "Damping (s)")? < 0.0 {
            return Err(invalid("Hinged bar: its damping must not be negative."));
        }
        if matches!(self.sections, super::Sections::Fibers(_)) {
            return Err(invalid(
                "Hinged bar: only an elastic bar has a damping without its plastic part.",
            ));
        }
        let still = self.basic(&[0.0; 12]);
        let mut rest = self.solve(&still, &self.first_state(), &Span::NONE)?;
        self.factorize(&mut rest)?;
        let columns = self.columns(&rest);
        let viscosity = std::array::from_fn(|i| {
            std::array::from_fn(|j| time * 0.5 * (columns[i][j] + columns[j][i]))
        });
        self.damping = Some(Damping { viscosity });
        Ok(self)
    }

    /// The damping of an accepted history, which does not change.
    pub(super) fn held(&self, committed: &[Real]) -> Viscous {
        let mut out = Viscous::default();
        if self.damping.is_some() {
            let from = committed.len() - DAMPING_STATE;
            out.still.copy_from_slice(&committed[from..]);
        }
        out
    }

    /// The damping of a step that lasts `step`, with the velocity of `rate`.
    pub(super) fn moving(&self, damping: &Damping, rate: &Basic, step: Real) -> Viscous {
        let times = |row: &[Real; 5]| row.iter().zip(rate.strain).map(|(c, e)| c * e).sum();
        Viscous {
            still: damping.viscosity.each_ref().map(times),
            lost: damping.viscosity.map(|row| row.map(|c| c / step)),
        }
    }

    /// The damping with these plastic rotations.
    pub(super) fn dampen(&self, viscous: &Viscous, hinges: &[Turned]) -> Slowed {
        let mut out = Slowed {
            actions: viscous.still,
            ..Slowed::default()
        };
        for hinge in hinges {
            for plane in 0..2 {
                let strain = 1 + 2 * plane + hinge.end;
                for (i, row) in viscous.lost.iter().enumerate() {
                    let lost = super::solve::side(hinge.end) * row[strain];
                    out.actions[i] -= lost * hinge.rotation[plane];
                    out.pushed[i] -= lost * hinge.axial[plane];
                    out.along[i][0] -= lost * hinge.axial[plane] * self.axial;
                    for other in 0..2 {
                        out.along[i][1 + hinge.first + other] -= lost * hinge.along[plane][other];
                    }
                }
            }
        }
        out
    }

    /// Changes of the damping with the unknowns.
    fn slowed(slowed: &Slowed, change: &[Real; MOST]) -> [Real; 5] {
        slowed.along.map(|row| {
            let joints = row[1..].iter().zip(&change[JOINTS..]);
            row[0] * change[ACTIONS] + joints.map(|(d, x)| d * x).sum::<Real>()
        })
    }

    /// Whether the hinges turn: if not, the damping is that of the whole bar.
    pub(super) fn turns(solved: &Solved) -> bool {
        let Slowed { along, pushed, .. } = &solved.slowed;
        along.iter().flatten().chain(pushed).any(|v| *v != 0.0)
    }

    /// What the plastic rotations take away from `viscosity · velocity`, over the nodes, and
    /// what all of the damping adds to the tangent besides that matrix, for velocities that
    /// change `rate` by displacement.
    pub(super) fn loss(
        &self,
        damping: &Damping,
        [basic, plain]: [&Basic; 2],
        (viscous, solved): (&Viscous, &Solved),
        rate: Real,
    ) -> ([Real; 12], Matrix) {
        let (slowed, moment) = (&solved.slowed, self.axial * self.radius);
        let over = |shape: &[[Real; 12]; 5], values: [Real; 5]| -> [Real; 12] {
            std::array::from_fn(|i| shape.iter().zip(values).map(|(b, v)| b[i] * v).sum())
        };
        let less = std::array::from_fn(|i| slowed.actions[i] - viscous.still[i]);
        let mut extra = [[0.0; 12]; 12];
        let mut add = |actions: [Real; 5], less: [Real; 5], along: &[Real; 12], factor: Real| {
            let (left, right) = (over(&basic.shape, actions), over(&plain.shape, less));
            for (i, row) in extra.iter_mut().enumerate() {
                for (value, b) in row.iter_mut().zip(along) {
                    *value += factor * (left[i] + right[i]) * b;
                }
            }
        };
        for (j, (bent, straight)) in basic.shape.iter().zip(&plain.shape).enumerate() {
            let unit = if j == 0 { 1.0 } else { self.radius } / self.length;
            let change = solved.system.actions_for(j, unit);
            add([0.0; 5], Self::slowed(slowed, &change), bent, 1.0);

            // A velocity changes the moments that the hinges feel.
            let own = damping.viscosity.map(|row| row[j]);
            let pushed: [Real; 5] = std::array::from_fn(|i| own[i] + slowed.pushed[i] * own[0]);
            let mut right = [0.0; MOST];
            for (joint, &(plane, end)) in self.joints.iter().enumerate() {
                if !matches!(self.ends[end], End::Hinge(_)) {
                    continue;
                }
                let action = 1 + 2 * plane + end;
                right[JOINTS + joint] = super::solve::side(end) * pushed[action] / moment
                    - solved.axial[joint] * own[0] / self.axial;
                right[ACTIONS + action] = self.own[end][plane] * pushed[action] / moment;
            }
            let change = solved.system.solve(&right);
            let found = Self::slowed(slowed, &change);
            let less = std::array::from_fn(|i| pushed[i] - own[i] + found[i]);
            add(self.actions(&change), less, straight, rate);
        }
        let extra =
            std::array::from_fn(|i| std::array::from_fn(|j| 0.5 * (extra[i][j] + extra[j][i])));
        (over(&plain.shape, less), extra)
    }

    /// Plastic rotation of a hinge since its accepted history, from its moments.
    pub(super) fn turned(
        &self,
        (end, first): (usize, usize),
        step: [Real; 2],
        response: &engine_laws::hinge::HingeResponse,
    ) -> Turned {
        let slenderness = self.length / self.radius;
        let stiffness = self.stiff[end];
        let plane = |of: &dyn Fn(usize, Real) -> Real| ABOUT.map(|(axis, sign)| of(axis, sign));
        Turned {
            end,
            first,
            rotation: plane(&|axis, sign| sign * step[axis]),
            axial: plane(&|axis, sign| -sign * response.axial[axis] / stiffness[axis]),
            along: ABOUT.map(|(axis, sign)| {
                ABOUT.map(|(other, turned)| {
                    let whole = if axis == other { 1.0 } else { 0.0 };
                    let kept = response.stiffness[axis][other] / stiffness[axis];
                    sign * turned * (whole - kept) * slenderness
                })
            }),
        }
    }
}
