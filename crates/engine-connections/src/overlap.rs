//! Two branches of a tube joint of which one lands in part on the other.
//!
//! The walls of the branch on top work whole beside the chord and only in part where they find a
//! soft face: that of the chord at one end, and that of the other branch at the other one. Those
//! effective widths, and from what overlap each wall counts, come from tests, and the caller
//! gives them. The rest is equilibrium.
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::{FRAC_PI_4, PI};

/// Branch of an [`Overlap`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlapBranch {
    /// Across the chord and in the plane of the joint, m. A round one has its diameter twice.
    pub size: [Real; 2],
    /// Whether it is round.
    pub round: bool,
    /// Of its walls, m.
    pub thickness: Real,
    /// From the chord, always from the same end of it, rad.
    pub angle: Real,
    /// Axial stress that its walls resist, Pa.
    pub stress: Real,
    /// Part of its width that works on the face of the chord, m.
    pub effective: Real,
}

impl OverlapBranch {
    /// Along the chord, m.
    fn foot(&self) -> Real {
        self.size[1] / math::sin(self.angle)
    }

    /// Part of the outline of a square that the circle inside it has.
    fn shape(&self) -> Real {
        if self.round {
            FRAC_PI_4
        } else {
            1.0
        }
    }

    /// Axial force of the whole branch at its stress, N.
    fn whole(&self) -> Real {
        let [b, h] = self.size;
        let outline = self.shape() * (2.0 * (b + h) - 4.0 * self.thickness);
        outline * self.thickness * self.stress
    }

    fn check(&self) -> EResult<()> {
        let [across, along] = self.size;
        positive(across, "branch across the chord (m)")?;
        positive(along, "branch in the plane of the joint (m)")?;
        if self.round && across != along {
            return Err(invalid("A round branch has its diameter in both sizes."));
        }
        let t = positive(self.thickness, "thickness of the branch (m)")?;
        if 2.0 * t >= across.min(along) {
            return Err(invalid("The walls of a branch leave no hole inside it."));
        }
        if positive(self.angle, "angle of the branch (rad)")? >= PI {
            return Err(invalid(
                "The angle of a branch goes from 0 to π rad, from the chord.",
            ));
        }
        positive(self.stress, "stress of the branch (Pa)")?;
        if not_negative(self.effective, "effective width (m)")? > across {
            return Err(invalid("The effective width is at most the whole one."));
        }
        Ok(())
    }
}

/// Two branches that overlap, in their order along the chord.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overlap {
    /// Both.
    pub branches: [OverlapBranch; 2],
    /// Which one lands on the other.
    pub over: usize,
    /// That both feet share on the chord, m.
    pub length: Real,
    /// Part of the width of the branch on top that works on the other one, m.
    pub between: Real,
    /// Overlap, over the foot of the branch on top, from which its two side walls work whole.
    pub full_sides: Real,
    /// Overlap from which its wall on the chord works whole.
    pub full_width: Real,
}

impl Overlap {
    /// Checks the sizes.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, or an overlap longer than the foot of
    /// the branch on top or than that of the other one.
    pub fn check(&self) -> EResult<()> {
        self.branches[0].check()?;
        self.branches[1].check()?;
        if self.over > 1 {
            return Err(invalid("The branch on top is 0 or 1."));
        }
        let [top, below] = self.sorted();
        let least = top.foot().min(below.foot());
        if positive(self.length, "overlap (m)")? > least * (1.0 + 1e-9) {
            return Err(invalid(
                "The overlap is longer than the foot of a branch on the chord; check it and the angles.",
            ));
        }
        if not_negative(self.between, "effective width (m)")? > top.size[0] {
            return Err(invalid("The effective width is at most the whole one."));
        }
        positive(self.full_sides, "overlap that makes the sides work whole")?;
        positive(self.full_width, "overlap that makes a wall work whole")?;
        Ok(())
    }

    fn sorted(&self) -> [&OverlapBranch; 2] {
        [&self.branches[self.over], &self.branches[1 - self.over]]
    }

    /// Overlap over the foot of the branch on top.
    pub fn ratio(&self) -> Real {
        self.length / self.sorted()[0].foot()
    }

    /// Axial force that each branch resists, N, in their order. The one below uses no more of its
    /// section than the one on top does, because part of the force of this one passes by it.
    ///
    /// # Errors
    /// As [`Self::check`], and `ENG-E-0010` for walls that do not work.
    pub fn strengths(&self) -> EResult<[Real; 2]> {
        self.check()?;
        let [top, below] = self.sorted();
        let ratio = self.ratio() * (1.0 + 1e-12);
        let sides = 2.0 * top.size[1] * (ratio / self.full_sides).min(1.0);
        let on_chord = if ratio >= self.full_width {
            top.size[0]
        } else {
            top.effective
        };
        let works = sides + on_chord + self.between - 4.0 * top.thickness;
        let works = top.shape() * positive(works, "walls of the branch that work (m)")?;
        let strength = works * top.thickness * top.stress;
        let other = strength / top.whole() * below.whole();
        Ok(if self.over == 0 {
            [strength, other]
        } else {
            [other, strength]
        })
    }

    /// Force along the chord that the walls of both branches take to its face, N, at a shear
    /// `stresses` of each one, Pa, in their order. The walls of the branch below across the chord
    /// count `hidden` times their effective width: 1 if the one that the other branch hides is not
    /// welded, and 2 if it is.
    ///
    /// # Errors
    /// As [`Self::check`], and for stresses that are not positive.
    pub fn seam(&self, stresses: [Real; 2], hidden: Real) -> EResult<Real> {
        self.check()?;
        for stress in stresses {
            positive(stress, "shear stress of a branch (Pa)")?;
        }
        positive(hidden, "walls across the chord that count")?;
        let [top, below] = self.sorted();
        let part = |branch: &OverlapBranch, stress: Real, width: Real| {
            branch.shape() * width * branch.thickness * stress / math::sin(branch.angle)
        };
        let ratio = self.ratio() * (1.0 + 1e-12);
        let (first, second) = if ratio >= 1.0 {
            // The chord only holds the branch below.
            (0.0, below.size[0] + below.effective)
        } else {
            (
                (1.0 - ratio) * 2.0 * top.size[1] + top.effective,
                hidden * below.effective,
            )
        };
        Ok(part(top, stresses[self.over], first)
            + part(below, stresses[1 - self.over], 2.0 * below.size[1] + second))
    }

    /// What the axial forces of the branches, tension positive, N, put together on the face of
    /// the chord at the middle of their common foot: force normal to it, N, and moment along the
    /// chord, N·m, positive when it pulls the end of the second branch.
    ///
    /// # Errors
    /// As [`Self::check`].
    pub fn on_face(&self, forces: [Real; 2]) -> EResult<[Real; 2]> {
        self.check()?;
        let feet = self.branches.map(|b| b.foot());
        let whole = feet[0] + feet[1] - self.length;
        let normal = [0, 1].map(|i| forces[i] * math::sin(self.branches[i].angle));
        finite(normal[0] + normal[1], "forces of the branches (N)")?;
        let places = [(feet[0] - whole) / 2.0, (whole - feet[1]) / 2.0];
        Ok([
            normal[0] + normal[1],
            normal[0] * places[0] + normal[1] * places[1],
        ])
    }

    /// Length of the common foot of both branches on the chord, m.
    pub fn foot(&self) -> Real {
        self.branches[0].foot() + self.branches[1].foot() - self.length
    }
}
