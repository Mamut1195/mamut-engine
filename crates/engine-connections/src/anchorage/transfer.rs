//! How the shear of a base plate reaches the concrete: friction first, then lugs and anchors.
//!
//! Friction takes what it can against the shear, on the same line. Each lug takes its share, in
//! its direction, of what is left, and the anchors the rest, as a rigid plate on springs. The
//! concrete pushes a lug under the plate, and that couple goes back to the plate: it changes the
//! pressure, and with it the friction, so both are solved together.
use super::lug::Lug;
use crate::contact::{Contact, ContactState};
use crate::group::{Elastic, Stiffness};
use crate::model::{Action, Bolt, Point};
use crate::{invalid, not_negative, positive, unsolved};
use engine_core::math;
use engine_core::{EResult, Real};

const MAX_STEPS: usize = 100;

/// Friction between the plate and its support.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Friction {
    /// Shear over compression, with every factor.
    pub coefficient: Real,
    /// Largest shear stress over the area in contact, Pa.
    pub stress: Option<Real>,
}

impl Friction {
    /// Shear that it resists in a state, N.
    pub fn strength(&self, state: &ContactState) -> Real {
        let force = self.coefficient * state.compression;
        let most = self.stress.map(|s| s * state.contact_area);
        most.map_or(force, |most| force.min(most))
    }
}

/// What takes the shear of a base plate.
#[derive(Clone, Debug, PartialEq)]
pub struct Transfer {
    /// Under the plate.
    pub friction: Option<Friction>,
    /// Under the plate, each one with its share.
    pub lugs: Vec<Lug>,
    /// Shear stiffness of each anchor of the contact, N/m; `None` for one that takes no shear.
    /// Only their proportions matter.
    pub anchors: Vec<Option<Real>>,
}

/// Forces that reach the concrete.
#[derive(Clone, Debug, PartialEq)]
pub struct Transferred {
    /// Pressure and tensions, with the couples of the lugs.
    pub state: ContactState,
    /// Load out of the plane that the contact balances, with those couples.
    pub action: Action,
    /// Shear that friction takes, N.
    pub friction: Real,
    /// Shear that friction resists, N.
    pub friction_strength: Real,
    /// Force on each lug, N.
    pub lugs: Vec<Point>,
    /// Shear of each anchor, N.
    pub anchors: Vec<Point>,
    /// Whether some shear, or a moment about z, has nothing that takes it. With friction alone
    /// it is false: compare the shear with `friction_strength`.
    pub unbalanced: bool,
}

impl Transfer {
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, or lugs whose shares take more than
    /// the whole shear.
    pub fn check(&self) -> EResult<()> {
        if let Some(friction) = &self.friction {
            not_negative(friction.coefficient, "friction coefficient")?;
            if let Some(stress) = friction.stress {
                positive(stress, "largest friction stress (Pa)")?;
            }
        }
        for lug in &self.lugs {
            lug.check()?;
        }
        for lug in &self.lugs {
            let [nx, ny] = lug.normal();
            let taken = self.lugs.iter().map(|other| {
                let [ox, oy] = other.normal();
                let along = nx * ox + ny * oy;
                other.share * along * along
            });
            if taken.sum::<Real>() > 1.0 + 1e-9 {
                return Err(invalid(
                    "The shares of the lugs take more than the whole shear in one direction.",
                ));
            }
        }
        for stiffness in self.anchors.iter().flatten() {
            positive(*stiffness, "shear stiffness of the anchor (N/m)")?;
        }
        Ok(())
    }

    /// Forces under an action with its shear and its moment about z.
    ///
    /// # Errors
    /// As [`Self::check`] and [`Contact::state`].
    pub fn solve(&self, contact: &Contact, action: &Action) -> EResult<Transferred> {
        self.check()?;
        action.check()?;
        if self.anchors.len() != contact.anchors().len() {
            return Err(invalid("Say of each anchor whether it takes shear."));
        }
        let [fx, fy, fz] = action.force;
        let [mx, my, mz] = action.moment;
        let shear = math::hypot(fx, fy);
        let lever = self.lugs.iter().fold(0.0, |m: Real, l| m.max(l.arm()));
        let mut couple = [0.0; 2];
        for _ in 0..MAX_STEPS {
            let pushed = Action::out_of_plane(fz, [mx + couple[0], my + couple[1]], action.at);
            let state = contact.state(&pushed)?;
            let strength = self.friction.map_or(0.0, |f| f.strength(&state));
            let friction = strength.min(shear);
            let left = if shear > 0.0 {
                1.0 - friction / shear
            } else {
                0.0
            };
            let rest = [fx * left, fy * left];
            let lugs: Vec<Point> = self
                .lugs
                .iter()
                .map(|lug| {
                    let [nx, ny] = lug.normal();
                    let force = lug.share * (rest[0] * nx + rest[1] * ny);
                    [force * nx, force * ny]
                })
                .collect();
            let next = self.lugs.iter().zip(&lugs).fold([0.0; 2], |sum, (lug, f)| {
                let moment = lug.action(*f).moment;
                [sum[0] + moment[0], sum[1] + moment[1]]
            });
            let change = math::hypot(next[0] - couple[0], next[1] - couple[1]);
            couple = next;
            if change > 1e-11 * shear * lever {
                continue;
            }
            let mut plane = Action {
                force: [rest[0], rest[1], 0.0],
                moment: [0.0, 0.0, mz],
                at: action.at,
            };
            for (lug, f) in self.lugs.iter().zip(&lugs) {
                plane = plane.plus(&Action::in_plane(f.map(|v| -v), lug.at));
            }
            let (anchors, unbalanced) = self.share(contact, &plane, shear)?;
            return Ok(Transferred {
                state,
                action: pushed,
                friction,
                friction_strength: strength,
                lugs,
                anchors,
                unbalanced,
            });
        }
        Err(unsolved(
            "Friction and the couple of the lugs do not settle; give the lugs a smaller share.",
        ))
    }

    /// Shear of each anchor, and whether something is left without support.
    fn share(&self, contact: &Contact, plane: &Action, shear: Real) -> EResult<(Vec<Point>, bool)> {
        let mut found = vec![[0.0; 2]; self.anchors.len()];
        let mut group = Elastic::new();
        let mut own = Vec::new();
        for (i, (anchor, stiffness)) in contact.anchors().iter().zip(&self.anchors).enumerate() {
            if let Some(shear) = stiffness {
                let bolt = Bolt {
                    at: anchor.at,
                    diameter: 1.0,
                    hole: 1.0,
                };
                let stiffness = Stiffness {
                    shear: *shear,
                    axial: *shear,
                };
                group = group.with_bolts(&[bolt], stiffness)?;
                own.push(i);
            }
        }
        let size = math::sqrt(contact.outline_area());
        let force = math::hypot(plane.force[0], plane.force[1]);
        let nothing = 1e-9 * shear;
        let turns = plane.moment[2].abs() > nothing * size;
        if own.is_empty() {
            let alone = self.friction.is_some() && self.lugs.is_empty();
            return Ok((found, turns || (force > nothing && !alone)));
        }
        if own.len() == 1 {
            // One rod holds a force, but no moment.
            let about = plane.about(contact.anchors()[own[0]].at);
            found[own[0]] = [plane.force[0], plane.force[1]];
            return Ok((found, about.moment[2].abs() > nothing * size));
        }
        for (i, f) in own.iter().zip(group.solve(plane)?.bolts) {
            found[*i] = [f[0], f[1]];
        }
        Ok((found, false))
    }
}
