//! Shear that a wall or a pier resists in its plane, by mode of failure.
//!
//! - **Sliding** along a bed joint: cohesion over the length still compressed, plus friction.
//!   Stresses in that length are a triangle, as in elastic masonry without tension.
//! - **Diagonal** cracking, of Turnšek and Čačovič: the principal tension in the middle of the
//!   wall reaches the strength of masonry.
//! - **Toe crushing**: the resultant moves toward one end until masonry crushes under it.
//! - **Rocking**: the same with masonry that never crushes, so the wall turns about its corner.
//!
//! The least one governs. Toe crushing never exceeds rocking; they come close when the
//! compression is small, and then the wall rocks. Codes that reduce the modes by different
//! factors apply them with [`Modes::scaled`] before asking which one governs.
//!
//! The formulas are for a rectangular wall. One with flanges resists more bending: use
//! [`super::bending`] and divide its moment by the shear span.
//!
//! ```
//! use engine_design::masonry::pier::*;
//! // Illustrative values: they are not those of any code.
//! let pier = Pier { length: 1.2, thickness: 0.25, height: 2.0, ends: Ends::Fixed };
//! let masonry = Masonry {
//!     joint: Joint { cohesion: 0.4e6, friction: 0.7, limit: None },
//!     tension: 0.15e6,
//!     shape_factor: shape_factor(2.0 / 1.2)?,
//!     crushing: 3e6,
//! };
//! let modes = pier.modes(&Axial { top: 60e3, weight: 11e3 }, &masonry)?;
//! let (mode, strength) = modes.governing();
//! assert_eq!(mode, Mode::ToeCrushing);
//! assert!(strength < modes.rocking && modes.rocking < modes.diagonal);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::magnitude;
use crate::section::SectionStrength;
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// How a wall bends in its plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ends {
    /// Both ends keep their rotation: the wall fails with both at their strength.
    Fixed,
    /// Distance from the base to where the moment is zero, m: the height of a cantilever, less
    /// with some restraint at the top, and more in the lower story of a tall wall. It is
    /// negative when the moment from above opposes the shear and leaves that place below.
    Span(Real),
}

/// Rectangular wall, or pier between two openings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pier {
    /// Length in plan, m.
    pub length: Real,
    /// Thickness, m.
    pub thickness: Real,
    /// Height, m.
    pub height: Real,
    /// How it bends.
    pub ends: Ends,
}

/// Compression of a wall, N, centered in its length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axial {
    /// At its top; negative when something lifts it.
    pub top: Real,
    /// Own weight, which adds to it down to the base.
    pub weight: Real,
}

/// Bed joint that slides by the law of Coulomb.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    /// Shear strength without compression, Pa. Zero gives what is left once it has slid.
    pub cohesion: Real,
    /// Friction coefficient.
    pub friction: Real,
    /// Largest shear stress over the compressed length, Pa, as when the units crack.
    pub limit: Option<Real>,
}

/// Masonry for shear in the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Masonry {
    /// Its bed joints.
    pub joint: Joint,
    /// Diagonal tension strength, Pa.
    pub tension: Real,
    /// Largest shear stress in the middle section over the mean one; see [`shape_factor`].
    pub shape_factor: Real,
    /// Uniform stress of the compressed block at the toe, Pa.
    pub crushing: Real,
}

/// A mode of failure in the plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Slides along a bed joint.
    Sliding,
    /// Cracks along its diagonal.
    Diagonal,
    /// Crushes at the toe.
    ToeCrushing,
    /// Turns about its corner.
    Rocking,
    /// Reaches the bending strength of its bars and masonry.
    Flexure,
}

/// Shear of each mode of a wall without bars, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Modes {
    /// Sliding.
    pub sliding: Real,
    /// Diagonal cracking.
    pub diagonal: Real,
    /// Toe crushing.
    pub toe_crushing: Real,
    /// Rocking.
    pub rocking: Real,
}

/// What concrete ties and bars add to a wall. The caller gives each term, because how much of
/// a tie or a bar works as masonry cracks is empirical.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reinforcement {
    /// Bending strength of its section at the base and at the top with their compression, N·m.
    pub moments: [Real; 2],
    /// Shear of the vertical ties across the diagonal crack, N.
    pub ties: Real,
    /// Shear of the horizontal bars across the diagonal crack, N.
    pub horizontal: Real,
    /// Shear of ties and bars across a joint that slides, N.
    pub dowels: Real,
    /// Largest diagonal strength, N, as when the masonry between cracks crushes.
    pub limit: Option<Real>,
}

/// Shear of each mode of a wall with bars or concrete ties, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReinforcedModes {
    /// Sliding, with the dowels.
    pub sliding: Real,
    /// Shear that cracks the masonry along its diagonal, without help.
    pub cracking: Real,
    /// Diagonal strength, with ties and horizontal bars and up to the limit.
    pub diagonal: Real,
    /// Bending strength.
    pub flexure: Real,
}

/// What ties and bars add to a wall whose bending strength changes with its compression.
#[derive(Clone, Copy, Debug)]
pub struct Strengthening<'a> {
    /// Section of the wall, with its length along local y and its own reduction; without it the
    /// masonry bends alone.
    pub section: Option<&'a SectionStrength>,
    /// As in [`Reinforcement`].
    pub ties: Real,
    /// As in [`Reinforcement`].
    pub horizontal: Real,
    /// As in [`Reinforcement`].
    pub dowels: Real,
    /// As in [`Reinforcement`].
    pub limit: Option<Real>,
}

/// Shear of a wall by mode, with the factor of each one.
#[derive(Clone, Debug, PartialEq)]
pub struct Strengths {
    /// Each mode that the wall has, and its strength, N.
    pub modes: Vec<(Mode, Real)>,
    /// Shear that cracks the masonry along its diagonal, without help or factor, N.
    pub cracking: Real,
}

impl Strengths {
    /// The mode with the least strength, and that strength, N.
    pub fn governing(&self) -> (Mode, Real) {
        let first = (Mode::Sliding, Real::INFINITY);
        let modes = self.modes.iter();
        modes.fold(
            first,
            |least, mode| if mode.1 < least.1 { *mode } else { least },
        )
    }
}

impl Joint {
    /// The same joint for a crack in steps, of Mann and Müller: bed joints slide while head
    /// joints open, and the units turn between them. `interlock` is twice the height of a unit
    /// over its length. The result goes with the mean stresses of the whole length.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn stepped(&self, interlock: Real) -> EResult<Self> {
        self.check()?;
        let share = 1.0 / (1.0 + self.friction * positive(interlock, "interlock")?);
        Ok(Self {
            cohesion: self.cohesion * share,
            friction: self.friction * share,
            limit: self.limit,
        })
    }

    fn check(&self) -> EResult<()> {
        magnitude(self.cohesion, "cohesion (Pa)")?;
        magnitude(self.friction, "friction coefficient")?;
        self.limit.map_or(Ok(()), |s| {
            positive(s, "shear stress limit (Pa)").map(|_| ())
        })
    }

    /// Shear at which a section with a compression slides, with the moment of that shear at a
    /// distance `span`.
    fn strength(&self, pier: &Pier, compression: Real, span: Real) -> Real {
        let slides = pier.shear_on_compressed(self.cohesion, self.friction, compression, span);
        let least = self.limit.map_or(slides, |stress| {
            slides.min(pier.shear_on_compressed(stress, 0.0, compression, span))
        });
        least.max(0.0)
    }
}

/// Shape factor of a wall by its height over its length: 1, a uniform shear stress, up to 1,
/// and 1.5, a parabola, from 1.5, with the ratio itself between them.
///
/// It is the usual rule for the strength of Turnšek and Čačovič. In low walls it can be
/// unsafe, because their stress is not uniform either.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a ratio that is not finite and positive.
pub fn shape_factor(ratio: Real) -> EResult<Real> {
    Ok(positive(ratio, "height over length")?.clamp(1.0, 1.5))
}

impl Pier {
    /// Shear of each mode with a compression.
    ///
    /// Bending and sliding are checked at both ends, and cracking in the middle of the height.
    /// A wall with more compression than it resists has no strength in bending, and one that
    /// is lifted only keeps what is left of its diagonal strength.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn modes(&self, axial: &Axial, masonry: &Masonry) -> EResult<Modes> {
        self.check()?;
        finite(axial.top, "compression at the top (N)")?;
        magnitude(axial.weight, "weight of the wall (N)")?;
        masonry.joint.check()?;
        positive(masonry.tension, "diagonal tension strength (Pa)")?;
        positive(masonry.crushing, "crushing stress (Pa)")?;
        if positive(masonry.shape_factor, "shape factor")? < 1.0 {
            return Err(invalid(
                "The shape factor is at least 1: the largest shear stress over the mean.",
            ));
        }
        let forces = [axial.top + axial.weight, axial.top];
        let area = self.length * self.thickness;
        let mean = (forces[0] + forces[1]) / 2.0 / area;
        let toe = |n: Real| {
            let n = n.max(0.0);
            let block = n / (masonry.crushing * self.thickness);
            (n * (self.length - block) / 2.0).max(0.0)
        };
        let sliding = self
            .spans()
            .into_iter()
            .zip(forces)
            .map(|(span, n)| masonry.joint.strength(self, n, span));
        Ok(Modes {
            sliding: sliding.fold(Real::INFINITY, Real::min),
            diagonal: area * masonry.tension / masonry.shape_factor
                * math::sqrt((1.0 + mean / masonry.tension).max(0.0)),
            toe_crushing: self.shear(forces.map(toe)),
            rocking: self.shear(forces.map(|n| n.max(0.0) * self.length / 2.0)),
        })
    }

    /// Shear of each mode with ties or bars, from the modes of its masonry.
    ///
    /// The clamping of the vertical bars on a joint is not counted.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn reinforced(&self, plain: &Modes, added: &Reinforcement) -> EResult<ReinforcedModes> {
        self.check()?;
        for value in [plain.sliding, plain.diagonal] {
            magnitude(value, "strength of the masonry (N)")?;
        }
        for moment in added.moments {
            magnitude(moment, "bending strength (N·m)")?;
        }
        magnitude(added.ties, "shear of the ties (N)")?;
        magnitude(added.horizontal, "shear of the horizontal bars (N)")?;
        magnitude(added.dowels, "shear of the dowels (N)")?;
        let diagonal = plain.diagonal + added.ties + added.horizontal;
        Ok(ReinforcedModes {
            sliding: plain.sliding + added.dowels,
            cracking: plain.diagonal,
            diagonal: match added.limit {
                Some(limit) => diagonal.min(positive(limit, "limit of the diagonal strength (N)")?),
                None => diagonal,
            },
            flexure: self.shear(added.moments),
        })
    }

    /// Shear of each mode with its factor, plain or strengthened.
    ///
    /// `factors` are those of [`Modes::scaled`]. With a section, its bending takes the place of
    /// toe crushing and rocking, in the direction where it is weaker and without another
    /// factor, because the section has its own.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strengths(
        &self,
        axial: &Axial,
        masonry: &Masonry,
        factors: [Real; 4],
        added: Option<&Strengthening<'_>>,
    ) -> EResult<Strengths> {
        let plain = self.modes(axial, masonry)?;
        let scaled = plain.scaled(factors)?;
        let mut modes = vec![
            (Mode::Sliding, scaled.sliding),
            (Mode::Diagonal, scaled.diagonal),
            (Mode::ToeCrushing, scaled.toe_crushing),
            (Mode::Rocking, scaled.rocking),
        ];
        if let Some(added) = added {
            let mut moments = [0.0; 2];
            if let Some(section) = added.section {
                for (moment, n) in moments
                    .iter_mut()
                    .zip([axial.top + axial.weight, axial.top])
                {
                    *moment = weaker(section, n)?;
                }
            }
            let all = Reinforcement {
                moments,
                ties: added.ties,
                horizontal: added.horizontal,
                dowels: added.dowels,
                limit: added.limit,
            };
            let all = self.reinforced(&plain, &all)?;
            modes[0].1 = all.sliding * factors[0];
            modes[1].1 = all.diagonal * factors[1];
            if added.section.is_some() {
                modes.truncate(2);
                modes.push((Mode::Flexure, all.flexure));
            }
        }
        Ok(Strengths {
            modes,
            cracking: plain.diagonal,
        })
    }

    fn check(&self) -> EResult<()> {
        positive(self.length, "wall length (m)")?;
        positive(self.thickness, "wall thickness (m)")?;
        positive(self.height, "wall height (m)")?;
        match self.ends {
            Ends::Fixed => Ok(()),
            Ends::Span(span) => finite(span, "shear span (m)").map(|_| ()),
        }
    }

    /// Distance from the base and from the top to where the moment is zero.
    fn spans(&self) -> [Real; 2] {
        match self.ends {
            Ends::Fixed => [self.height / 2.0; 2],
            Ends::Span(span) => [span.abs(), (self.height - span).abs()],
        }
    }

    /// Shear that takes the base and the top to these moments.
    fn shear(&self, [base, top]: [Real; 2]) -> Real {
        match self.ends {
            Ends::Fixed => (base + top) / self.height,
            Ends::Span(_) => {
                let [low, high] = self.spans();
                let at = |moment: Real, span: Real| {
                    if span > 0.0 {
                        moment / span
                    } else {
                        Real::INFINITY
                    }
                };
                at(base, low).min(at(top, high))
            }
        }
    }

    /// Shear V = c t L′ + μ N, where L′ is the length that V leaves compressed.
    fn shear_on_compressed(&self, stress: Real, friction: Real, n: Real, span: Real) -> Real {
        let (length, flow) = (self.length, stress * self.thickness);
        let whole = flow * length + friction * n;
        if whole * span <= n * length / 6.0 {
            return whole;
        }
        // L′ = 3 (L/2 − V span / N).
        let cracked = n * (1.5 * flow * length + friction * n) / (n + 3.0 * flow * span);
        if cracked * span < n * length / 2.0 {
            cracked
        } else {
            friction * n
        }
    }
}

/// Moment that a section resists in the plane of the wall with a compression, toward the end
/// where it is less.
fn weaker(section: &SectionStrength, compression: Real) -> EResult<Real> {
    let mut least = Real::INFINITY;
    for toward in [1.0, -1.0] {
        let point = section.moment_strength(-compression, [0.0, toward])?;
        least = least.min(point.map_or(0.0, |p| (toward * p.force[2]).max(0.0)));
    }
    Ok(least)
}

/// The least strength; the first of two equal ones.
fn governing<const M: usize>(modes: [(Mode, Real); M]) -> (Mode, Real) {
    let mut least = modes[0];
    for mode in modes {
        if mode.1 < least.1 {
            least = mode;
        }
    }
    least
}

impl Modes {
    /// Each mode times its factor, in the order sliding, diagonal, toe crushing, and rocking.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for factors that are not finite and positive.
    pub fn scaled(&self, factors: [Real; 4]) -> EResult<Self> {
        for factor in factors {
            positive(factor, "factor of a mode")?;
        }
        Ok(Self {
            sliding: self.sliding * factors[0],
            diagonal: self.diagonal * factors[1],
            toe_crushing: self.toe_crushing * factors[2],
            rocking: self.rocking * factors[3],
        })
    }

    /// The mode with the least strength, and that strength, N.
    pub fn governing(&self) -> (Mode, Real) {
        governing([
            (Mode::Sliding, self.sliding),
            (Mode::Diagonal, self.diagonal),
            (Mode::ToeCrushing, self.toe_crushing),
            (Mode::Rocking, self.rocking),
        ])
    }
}

impl ReinforcedModes {
    /// The mode with the least strength, and that strength, N.
    pub fn governing(&self) -> (Mode, Real) {
        governing([
            (Mode::Sliding, self.sliding),
            (Mode::Diagonal, self.diagonal),
            (Mode::Flexure, self.flexure),
        ])
    }
}
