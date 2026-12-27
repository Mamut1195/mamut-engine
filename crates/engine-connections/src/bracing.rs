//! Brace with a gusset plate at a beam and a column: uniform force method.
//!
//! Three pieces are in equilibrium: gusset, beam, and column. The method divides the brace
//! force so that the forces between gusset and beam, gusset and column, and beam and column
//! make no moment. Thornton (1991) proposed it for gussets whose sizes meet one condition
//! ([`Gusset::uniform_length`]); Muir (2008) removed it, and that form is the one here. When
//! the condition is met, both agree.
//!
//! The brace goes up and away from the column, and its axis passes through the point where
//! those of the beam and the column meet. x goes away from the column and y up. Any other
//! position is a mirror of this one.
use crate::model::Action;
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::FRAC_PI_2;

/// Gusset plate between a beam and a column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gusset {
    /// Half the depth of the beam, m.
    pub beam: Real,
    /// Half the depth of the column, m; zero for a connection to the web of a column.
    pub column: Real,
    /// From the column face to the center of the joint between gusset and beam, m.
    pub along_beam: Real,
    /// From the beam flange to the center of the joint between gusset and column, m.
    pub along_column: Real,
}

/// Forces in the three joints. Each action is that of the gusset, or of the beam, on the
/// other piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GussetForces {
    /// Of the gusset on the beam, at the center of their joint.
    pub on_beam: Action,
    /// Of the gusset on the column, at the center of their joint.
    pub on_column: Action,
    /// Of the beam on the column, at the column face and the beam axis, only from the brace.
    pub beam_on_column: Action,
    /// Largest moment that these forces leave in the column, between the beam axis and the
    /// joint with the gusset, N·m.
    pub column_moment: Real,
}

impl GussetForces {
    /// Adds what the beam itself brings to its joint with the column: the shear at its end, N,
    /// positive when the beam pushes the column down, and its axial force, N, tension positive.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn with_beam(mut self, shear: Real, axial: Real) -> EResult<Self> {
        let force = &mut self.beam_on_column.force;
        force[0] += finite(axial, "axial force of the beam (N)")?;
        force[1] -= finite(shear, "shear of the beam (N)")?;
        Ok(self)
    }
}

impl Gusset {
    /// Forces for a brace in tension (positive) or compression, N, at an `angle` from the
    /// vertical, rad.
    ///
    /// `shift` is a vertical force, N, moved from the joint of the gusset with the beam to that
    /// with the column, for a beam whose end already has much shear. It leaves a moment
    /// between gusset and beam.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for sizes that are not positive or an angle outside 0 to
    /// π/2.
    pub fn uniform(&self, brace: Real, angle: Real, shift: Real) -> EResult<GussetForces> {
        self.check(angle)?;
        finite(brace, "brace force (N)")?;
        finite(shift, "force moved to the column (N)")?;
        let (s, c) = math::sin_cos(angle);
        let (horizontal, vertical) = (brace * s, brace * c);
        // The column, about the point where it meets the beam axis.
        let column_h = vertical * self.column / (self.beam + self.along_column);
        let beam_h = horizontal - column_h;
        // The beam, about the point where it meets the column face.
        let free_v = beam_h * self.beam / self.along_beam;
        let beam_v = free_v - shift;
        let column_v = vertical - beam_v;
        let face = self.column;
        let on_beam = Action {
            force: [beam_h, beam_v, 0.0],
            // Positive turns the beam as the moved force did.
            moment: [0.0, 0.0, shift * self.along_beam],
            at: [face + self.along_beam, self.beam],
        };
        let above = column_v * face;
        let below = beam_v * face;
        Ok(GussetForces {
            on_beam,
            on_column: Action::in_plane(
                [column_h, column_v],
                [face, self.beam + self.along_column],
            ),
            // The axial force of the beam balances the horizontal force on the column.
            beam_on_column: Action::in_plane([-column_h, beam_v], [face, 0.0]),
            column_moment: above.abs().max(below.abs()),
        })
    }

    /// Length `along_beam` that meets the condition of the original method, m:
    /// `(beam + along_column) tan(angle) − column`. A joint with this center leaves the column
    /// without moment at the top of the beam.
    ///
    /// # Errors
    /// As [`Self::uniform`].
    pub fn uniform_length(&self, angle: Real) -> EResult<Real> {
        self.check(angle)?;
        Ok((self.beam + self.along_column) * math::tan(angle) - self.column)
    }

    fn check(&self, angle: Real) -> EResult<()> {
        positive(self.beam, "half depth of the beam (m)")?;
        not_negative(self.column, "half depth of the column (m)")?;
        positive(self.along_beam, "center of the joint with the beam (m)")?;
        not_negative(self.along_column, "center of the joint with the column (m)")?;
        if positive(angle, "brace angle (rad)")? >= FRAC_PI_2 {
            return Err(invalid(
                "The brace angle goes from the vertical, between 0 and π/2 rad.",
            ));
        }
        Ok(())
    }
}
