//! Forces of the concrete ties of a confined wall once its masonry cracks along the diagonal.
//!
//! A cracked panel only works in compression along its diagonal. The wall is then a truss: one
//! strut of masonry from corner to corner of each panel between two vertical ties, the vertical
//! ties, and the horizontal ones at the floors. The struts share the shear by the length of their
//! panels, as a floor that pushes evenly along the wall, so all of them lift by the same force
//! `q h`, with the shear per length `q` between the end ties and the height `h` of the panel.
//!
//! A horizontal cut crosses the vertical ties and the struts. With the axial force shared among
//! the ties by the length of wall beside each one, and the moment taken by the two end ties,
//! equilibrium leaves in each tie what the cut gives to its line plus the lift of the strut that
//! starts at its upper end and of the one that ends at its lower end. So the tension of an end
//! tie is that of the moment at the far level: the strut carries it along the whole panel.
//!
//! A strut has some width, and part of it can land on the tie and not beside it. The compression
//! of a tie is that of its end with all the lift of the strut there, an upper bound: at the foot
//! of the compressed end, that of the moment and the axial force of the base.
//!
//! ```
//! use engine_design::masonry::confinement::Confinement;
//! use engine_design::masonry::demand::SectionForces;
//! // A wall of one panel, 2.5 m high, with its ties 2 m apart, at its base.
//! let wall = Confinement::new(vec![-1.0, 1.0], 2.5)?;
//! let base = SectionForces { compression: 40e3, shear: 60e3, moment: -150e3 };
//! let found = wall.cracked(&base, 0.0)?;
//! // M / b − N / 2 pulls the left tie, and the strut lands on the right one.
//! assert!((found.ties[0].axial - (75e3 - 20e3)).abs() < 1e-9);
//! assert!((found.ties[1].axial - (-75e3 - 20e3 + 60e3 * 2.5 / 2.0)).abs() < 1e-9);
//! // With the strut on it, its foot takes M / b + N / 2.
//! assert!((found.ties[1].compression - (75e3 + 20e3)).abs() < 1e-9);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::demand::SectionForces;
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Vertical ties of a wall between two horizontal ones.
#[derive(Clone, Debug, PartialEq)]
pub struct Confinement {
    /// From the middle of the wall, m, growing.
    ties: Vec<Real>,
    height: Real,
}

/// Forces of a vertical tie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TieForces {
    /// Between its ends, N, positive in tension.
    pub axial: Real,
    /// At the end where a strut meets it, with all the lift of the strut, N; negative when it is
    /// still in tension there.
    pub compression: Real,
    /// What the struts that land at its lower and at its upper end leave there, N.
    pub lifts: [Real; 2],
    /// Largest horizontal push of a strut on one of its ends, N.
    pub push: Real,
}

/// Forces of a panel between two ties.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelForces {
    /// Horizontal part of its strut, N. It is also the tension of the horizontal tie at the
    /// corner where the strut starts, and where it ends.
    pub shear: Real,
    /// Vertical part of its strut, N.
    pub lift: Real,
    /// Compression along its strut, N.
    pub strut: Real,
}

/// Forces of a cracked wall, from its start to its end.
#[derive(Clone, Debug, PartialEq)]
pub struct CrackedForces {
    /// One per vertical tie.
    pub ties: Vec<TieForces>,
    /// One per panel.
    pub panels: Vec<PanelForces>,
}

impl Confinement {
    /// Ties at some distances from the middle of the wall, m, in growing order, in a panel with a
    /// height, m, between the axes of the horizontal ties.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, fewer than two ties, or ties that
    /// are not in order.
    pub fn new(ties: Vec<Real>, height: Real) -> EResult<Self> {
        positive(height, "height between horizontal ties (m)")?;
        for tie in &ties {
            finite(*tie, "place of a tie (m)")?;
        }
        if ties.len() < 2 {
            return Err(invalid("A confined wall needs a tie at each end."));
        }
        if ties.windows(2).any(|pair| pair[1] <= pair[0]) {
            return Err(invalid(
                "The ties go in order along the wall, each one in its own place.",
            ));
        }
        Ok(Self { ties, height })
    }

    /// Lengths of the panels between the axes of their ties, m.
    pub fn lengths(&self) -> impl Iterator<Item = Real> + '_ {
        self.ties.windows(2).map(|pair| pair[1] - pair[0])
    }

    /// Forces of the cracked wall that balance those of a horizontal section.
    ///
    /// `position` is that of the section in the panel, from 0 at its lower end to 1 at the upper
    /// one. A positive shear pushes the lower part of the wall toward its end, and a positive
    /// moment pulls that end.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn cracked(&self, forces: &SectionForces, position: Real) -> EResult<CrackedForces> {
        self.toward(forces, position, forces.shear >= 0.0)
    }

    /// [`Self::cracked`] with the struts of a shear toward the end of the wall, or toward its
    /// start, whatever the sign of that of the section: one against them gives struts that pull.
    /// So every force is linear in those of the section. The real pull of a tie is the largest of
    /// both senses, and its real push between its ends, the least one.
    ///
    /// # Errors
    /// Those of [`Self::cracked`].
    pub fn toward(
        &self,
        forces: &SectionForces,
        position: Real,
        end: bool,
    ) -> EResult<CrackedForces> {
        let axial = -finite(forces.compression, "compression of the section (N)")?;
        let shear = finite(forces.shear, "shear of the section (N)")?;
        let moment = finite(forces.moment, "moment of the section (N·m)")?;
        if !(0.0..=1.0).contains(&finite(position, "place of the section")?) {
            return Err(invalid("The section goes from 0 to 1 of the panel."));
        }
        let last = self.ties.len() - 1;
        let (first, last_tie) = (self.ties[0], self.ties[last]);
        let between = last_tie - first;
        // The axial force shared by length has its resultant half way between the end ties.
        let couple = (moment - axial * (first + last_tie) / 2.0) / between;
        // Adding zero turns −0 into 0.
        let size = if end { shear } else { -shear } + 0.0;
        let panels: Vec<_> = self
            .lengths()
            .map(|length| {
                let own = size * length / between;
                PanelForces {
                    shear: own,
                    lift: size * self.height / between,
                    strut: own * math::hypot(length, self.height) / length,
                }
            })
            .collect();
        let ties = (0..=last).map(|i| {
            let before = i
                .checked_sub(1)
                .map(|b| (self.ties[i] - self.ties[b], panels[b]));
            let after = (i < last).then(|| (self.ties[i + 1] - self.ties[i], panels[i]));
            let beside = [before, after].into_iter().flatten();
            let tributary: Real = beside.clone().map(|(length, _)| length / 2.0).sum();
            let mut line = axial * tributary / between;
            if i == 0 {
                line -= couple;
            } else if i == last {
                line += couple;
            }
            // The strut of a positive shear goes down toward the end of the wall.
            let (starts, ends) = if end {
                (after, before)
            } else {
                (before, after)
            };
            let lift = |strut: Option<(Real, PanelForces)>| strut.map_or(0.0, |s| s.1.lift);
            let lifts = [lift(ends), lift(starts)];
            let axial = line + position * lifts[1] + (1.0 - position) * lifts[0];
            TieForces {
                axial,
                compression: size * self.height / between - axial,
                lifts,
                push: beside.map(|(_, p)| p.shear).fold(0.0, Real::max),
            }
        });
        Ok(CrackedForces {
            ties: ties.collect(),
            panels,
        })
    }
}
