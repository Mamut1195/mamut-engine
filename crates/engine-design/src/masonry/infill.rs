//! Masonry infill of a frame as a diagonal strut, and what the strut does to the frame.
//!
//! When a frame sways it leaves two corners of the infill and leans on the other two, so the
//! infill works as a compressed diagonal. Its width depends on how stiff the infill is
//! against the column, the λ of Stafford Smith and Carter:
//!
//! - [`Infill::mainstone_width`] gives a narrow strut, for the stiffness of the frame once the
//!   infill has parted from it.
//! - [`Infill::contact_width`] comes from the lengths of contact of Stafford Smith, and gives
//!   a wide one, close to the stiffness at the start.
//!
//! A wide strut attracts more earthquake and a narrow one lets the frame deflect more, so
//! neither is safe for everything.
//!
//! The strut pushes the column away from the joint. [`Infill::seats`] gives where, and
//! [`FixedMember`] the shear and moment there. That shear is what breaks columns beside an
//! infill. For a column free over part of its height only, beside a low wall,
//! [`sway_shear`](crate::capacity::sway_shear) with the free height gives it.
//!
//! ```
//! use engine_design::masonry::infill::*;
//! // Illustrative values: they are not those of any code.
//! let infill = Infill { height: 2.6, length: 4.0, thickness: 0.15, modulus: 1.5e9 };
//! let column = 25e9 * 0.3 * 0.027 / 12.0;
//! let width = infill.mainstone_width(column, 3.0)?;
//! let masonry = InfillMasonry {
//!     compression: 1.2e6, corner: 2e6, cohesion: 0.2e6, friction: 0.4, weight: 0.0,
//!     tension: 0.3e6, shape_factor: 1.5,
//! };
//! let modes = infill.strengths(width, [0.5, 1.0], &masonry)?;
//! let (mode, force) = modes.governing();
//! assert_eq!(mode, StrutMode::Compression);
//! let seat = infill.seats(width)?.column;
//! let push = FixedMember { length: 2.6 }.forces(infill.components(force)[0], [0.0, seat])?;
//! assert!(push.shears[0] > push.shears[1]);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::magnitude;
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Solid panel of masonry that fills a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Infill {
    /// Clear height, m.
    pub height: Real,
    /// Clear length, m.
    pub length: Real,
    /// Thickness, m.
    pub thickness: Real,
    /// Modulus of elasticity along the diagonal, Pa.
    pub modulus: Real,
}

/// Strengths of the infill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InfillMasonry {
    /// Compression along the diagonal, Pa.
    pub compression: Real,
    /// Compression against the frame at the loaded corners, Pa.
    pub corner: Real,
    /// Cohesion of the bed joints, Pa.
    pub cohesion: Real,
    /// Friction coefficient of the bed joints.
    pub friction: Real,
    /// Compression that the infill already carries, N: zero if the frame carries the floors.
    pub weight: Real,
    /// Diagonal tension strength, Pa.
    pub tension: Real,
    /// Largest shear stress in the middle of the panel over the mean one.
    pub shape_factor: Real,
}

/// How a strut fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrutMode {
    /// Crushes along the diagonal.
    Compression,
    /// Crushes where it leans on the frame.
    Corner,
    /// Slides along a bed joint.
    Sliding,
    /// Cracks along the diagonal in the middle of the panel.
    Diagonal,
}

/// Force along the diagonal at which each mode comes, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrutModes {
    /// Compression along the diagonal.
    pub compression: Real,
    /// Crushing at the corners.
    pub corner: Real,
    /// Sliding; `None` when friction alone holds a diagonal that steep.
    pub sliding: Option<Real>,
    /// Diagonal cracking. Many infills still resist more after it.
    pub diagonal: Real,
}

/// Distance from the corner of the panel to where the strut meets each member, m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seats {
    /// Along the column.
    pub column: Real,
    /// Along the beam.
    pub beam: Real,
}

/// Member with both ends fixed: a column between floors, or a beam between columns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedMember {
    /// Clear length, m.
    pub length: Real,
}

/// Shear, N, and moment, N·m, that a load causes at the two ends of a member, as magnitudes.
/// The first end is that from which the load is measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndForces {
    /// Shear at each end.
    pub shears: [Real; 2],
    /// Moment at each end.
    pub moments: [Real; 2],
}

impl Infill {
    /// Length of the diagonal, m.
    pub fn diagonal(&self) -> Real {
        math::hypot(self.height, self.length)
    }

    /// Horizontal and vertical parts of a force along the diagonal, N.
    pub fn components(&self, force: Real) -> [Real; 2] {
        [self.length, self.height].map(|side| force * side / self.diagonal())
    }

    /// Relative stiffness λ of Stafford Smith and Carter, 1/m: `(E t sin 2θ / (4 EI h))^¼`,
    /// from the bending stiffness of a column in the plane of the frame, N·m².
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn relative_stiffness(&self, column: Real) -> EResult<Real> {
        self.check()?;
        positive(column, "bending stiffness of the column (N·m²)")?;
        Ok(self.lambda(column, self.height))
    }

    /// Strut width of Mainstone, m: `0.175 (λ H)^−0.4` times the diagonal, with the height `H`
    /// of the column between beam axes. Up to a third of the diagonal, the width of Holmes,
    /// for columns too stiff for a formula fitted to usual frames.
    ///
    /// # Errors
    /// As [`Self::relative_stiffness`].
    pub fn mainstone_width(&self, column: Real, column_height: Real) -> EResult<Real> {
        let relative =
            self.relative_stiffness(column)? * positive(column_height, "column height (m)")?;
        Ok((0.175 * math::powf(relative, -0.4)).min(1.0 / 3.0) * self.diagonal())
    }

    /// Lengths along which the infill leans on the column and on the beam, m, of Stafford
    /// Smith: `π/(2λ)`, and `π/λ` with the beam in place of the column. They take the bending
    /// stiffness of each, N·m², and stop at the sides of the panel.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn contact_lengths(&self, column: Real, beam: Real) -> EResult<[Real; 2]> {
        self.check()?;
        positive(column, "bending stiffness of the column (N·m²)")?;
        positive(beam, "bending stiffness of the beam (N·m²)")?;
        Ok([
            (PI / (2.0 * self.lambda(column, self.height))).min(self.height),
            (PI / self.lambda(beam, self.length)).min(self.length),
        ])
    }

    /// Strut width from the contact lengths, m: half their hypotenuse, because the stress is
    /// not uniform across it.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn contact_width(&self, column: Real, beam: Real) -> EResult<Real> {
        let [along_column, along_beam] = self.contact_lengths(column, beam)?;
        Ok(math::hypot(along_column, along_beam) / 2.0)
    }

    /// Horizontal force that moves the top of a hinged frame 1 m with a strut of this width,
    /// N/m: `E w t cos²θ / d`. The members of the frame are taken as rigid.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn lateral_stiffness(&self, width: Real) -> EResult<Real> {
        self.check()?;
        positive(width, "strut width (m)")?;
        let diagonal = self.diagonal();
        let cosine = self.length / diagonal;
        Ok(self.modulus * width * self.thickness * cosine * cosine / diagonal)
    }

    /// Force along the diagonal at which each mode comes.
    ///
    /// The strut has `width`, m, and leans on `contact` lengths of column and beam, m, with
    /// uniform stress. A joint slides when the horizontal part passes its cohesion and the
    /// friction of the vertical part, which the frame returns as compression. The crack in the
    /// middle comes from the mean stresses of the panel; the horizontal compression, which
    /// delays it, is left out.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strengths(
        &self,
        width: Real,
        contact: [Real; 2],
        masonry: &InfillMasonry,
    ) -> EResult<StrutModes> {
        self.check()?;
        positive(width, "strut width (m)")?;
        for (length, side) in contact.into_iter().zip([self.height, self.length]) {
            if positive(length, "contact length (m)")? > side {
                return Err(invalid("The contact lengths cannot pass the panel."));
            }
        }
        positive(masonry.compression, "compression strength (Pa)")?;
        positive(masonry.corner, "corner strength (Pa)")?;
        magnitude(masonry.cohesion, "cohesion (Pa)")?;
        magnitude(masonry.friction, "friction coefficient")?;
        magnitude(masonry.weight, "compression of the infill (N)")?;
        positive(masonry.tension, "diagonal tension strength (Pa)")?;
        if positive(masonry.shape_factor, "shape factor")? < 1.0 {
            return Err(invalid(
                "The shape factor is at least 1: the largest shear stress over the mean.",
            ));
        }
        let [c, s] = self.components(1.0);
        let area = self.length * self.thickness;
        let pushed = c - masonry.friction * s;
        let held = masonry.cohesion * area + masonry.friction * masonry.weight;
        // τ² = f (f + σ) with τ = b R c / A and σ = (W + R s) / A: a quadratic in R.
        let f = masonry.tension * area;
        let shear = masonry.shape_factor * c;
        let half = f * s / 2.0;
        let root = math::sqrt(half * half + shear * shear * f * (f + masonry.weight));
        Ok(StrutModes {
            compression: masonry.compression * width * self.thickness,
            corner: masonry.corner * self.thickness * (contact[0] / c).min(contact[1] / s),
            sliding: (pushed > 0.0).then(|| held / pushed),
            diagonal: (half + root) / (shear * shear),
        })
    }

    /// Where a strut of this width meets the column and the beam when it is drawn from edge to
    /// edge of the panel, m: the captive length of FEMA 356.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, or a strut as wide as a side.
    pub fn seats(&self, width: Real) -> EResult<Seats> {
        self.check()?;
        if positive(width, "strut width (m)")? >= self.height.min(self.length) {
            return Err(invalid(
                "The strut is as wide as the panel: it needs a narrower one.",
            ));
        }
        let tilt = math::atan2(self.height, self.length);
        let turn = math::asin(width / self.diagonal());
        // tan θ = (h − w/cos θ) / L for the column, and h / (L − w/sin θ) for the beam.
        Ok(Seats {
            column: width / math::cos(tilt - turn),
            beam: width / math::sin(tilt + turn),
        })
    }

    fn lambda(&self, bending: Real, side: Real) -> Real {
        let diagonal = self.diagonal();
        let sine = 2.0 * self.height * self.length / (diagonal * diagonal);
        let ratio = self.modulus * self.thickness * sine / (4.0 * bending * side);
        math::sqrt(math::sqrt(ratio))
    }

    fn check(&self) -> EResult<()> {
        positive(self.height, "infill height (m)")?;
        positive(self.length, "infill length (m)")?;
        positive(self.thickness, "infill thickness (m)")?;
        positive(self.modulus, "infill modulus (Pa)").map(|_| ())
    }
}

impl StrutModes {
    /// Each mode times its factor, in the order compression, corner, sliding, and diagonal.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for factors that are not finite and positive.
    pub fn scaled(&self, factors: [Real; 4]) -> EResult<Self> {
        for factor in factors {
            positive(factor, "factor of a mode")?;
        }
        Ok(Self {
            compression: self.compression * factors[0],
            corner: self.corner * factors[1],
            sliding: self.sliding.map(|force| force * factors[2]),
            diagonal: self.diagonal * factors[3],
        })
    }

    /// The mode with the least force, and that force along the diagonal, N.
    pub fn governing(&self) -> (StrutMode, Real) {
        let mut least = (StrutMode::Compression, self.compression);
        let others = [
            (StrutMode::Corner, Some(self.corner)),
            (StrutMode::Sliding, self.sliding),
            (StrutMode::Diagonal, Some(self.diagonal)),
        ];
        for (mode, force) in others {
            if let Some(force) = force.filter(|force| *force < least.1) {
                least = (mode, force);
            }
        }
        least
    }
}

impl FixedMember {
    /// End forces of a transverse `force`, N, uniform between two distances from the first
    /// end, m; the same distance twice is a point load. They add to those of the frame.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a load outside the member.
    pub fn forces(&self, force: Real, [from, to]: [Real; 2]) -> EResult<EndForces> {
        let l = positive(self.length, "member length (m)")?;
        magnitude(force, "force (N)")?;
        magnitude(from, "start of the load (m)")?;
        if finite(to, "end of the load (m)")? < from || to > l {
            return Err(invalid(
                "The load goes from its start to its end, inside the member.",
            ));
        }
        // Point loads at the two points of Gauss: exact, because each force is a cubic.
        let (middle, reach) = ((from + to) / 2.0, (to - from) / (2.0 * math::sqrt(3.0)));
        let mut sum = [0.0; 4];
        for a in [middle - reach, middle + reach] {
            let (x, y) = (a / l, 1.0 - a / l);
            let parts = [
                y * y * (1.0 + 2.0 * x),
                x * x * (1.0 + 2.0 * y),
                a * y * y,
                l * x * x * y,
            ];
            for (total, part) in sum.iter_mut().zip(parts) {
                *total += force * part / 2.0;
            }
        }
        Ok(EndForces {
            shears: [sum[0], sum[1]],
            moments: [sum[2], sum[3]],
        })
    }

    /// Shear, N, and moment, N·m, that the load of [`Self::forces`] causes at a distance from
    /// the first end, m. The shear is what the part after the section does to the one before it,
    /// positive toward where the load pushes, and is the slope of the moment, which is positive
    /// when it stretches that side. Beyond the ends, in the joints, the shear stays.
    ///
    /// # Errors
    /// As [`Self::forces`].
    pub fn inside(&self, force: Real, load: [Real; 2], at: Real) -> EResult<[Real; 2]> {
        let ends = self.forces(force, load)?;
        let [from, to] = load;
        let passed = (finite(at, "position (m)")? - from).max(0.0);
        let (pushed, arm) = if at < to {
            let share = passed / (to - from);
            (force * share, passed / 2.0)
        } else {
            (force, at - (from + to) / 2.0)
        };
        // A point load acts on what is after it.
        let pushed = if at > from { pushed } else { 0.0 };
        Ok([
            ends.shears[0] - pushed,
            ends.shears[0] * at - ends.moments[0] - pushed * arm,
        ])
    }
}
