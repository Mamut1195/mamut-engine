//! Crack that opens from a face of a section without tensile strength.
use super::actions::{combine, Action, Cause, Loading, Total};
use super::section::{Face, Section};
use crate::finite;
use engine_core::{EResult, Real};
use engine_geo::footing::{Contact, Load, Plan, Pressure};

/// Steps of the search for the crack along the section.
const STEPS: usize = 4096;
/// Crack over the length of the section that is only rounding.
const ROUNDING: Real = 1e-12;

/// Open part of a section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crack {
    /// Face where it opens.
    pub face: Face,
    /// Length of the crack from that face, m.
    pub length: Real,
    /// Length in compression, m.
    pub compressed: Real,
    /// Uplift with the water in the crack, not factored; it replaces that of
    /// [`Section::actions`].
    pub uplift: Option<Action>,
    /// Factored sum with that uplift.
    pub total: Total,
    /// Largest effective stress, at the other face, Pa.
    pub max_stress: Real,
}

/// Result of [`Section::crack`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cracking {
    /// All the section is in compression.
    Closed,
    /// The crack stops at this length.
    Open(Crack),
    /// No length is in balance: the crack goes through and the dam turns over or floats.
    Through,
}

impl Section {
    /// How far the section opens from the face that is in tension, with the effective stress in a
    /// straight line, no tension, and the water of the crack as
    /// [`CrackWater`](super::CrackWater) says. The crack grows from the face, so if several
    /// lengths are in balance the answer is the shortest.
    ///
    /// `actions` are those of [`Section::actions`] with the same loading. The factors must be those
    /// of the whole check, as the crack depends on them.
    ///
    /// # Errors
    /// Those of [`Section::actions`] and of [`combine`].
    pub fn crack(
        &self,
        loading: &Loading,
        actions: &[Action],
        factor: impl Fn(Cause) -> Real,
    ) -> EResult<Cracking> {
        self.check(loading)?;
        let mut dry = actions.to_vec();
        dry.retain(|a| a.cause != Cause::Uplift);
        let dry = combine(&dry, &factor)?;
        let length = self.length();
        let state = |tip: Real, side: Face| -> EResult<(Option<Action>, Total)> {
            let uplift = self.uplift(loading, tip, side)?;
            let mut total = dry;
            if let Some(u) = &uplift {
                let water = combine(std::slice::from_ref(u), &factor)?;
                total.horizontal += water.horizontal;
                total.vertical += water.vertical;
                total.moment += water.moment;
            }
            Ok((uplift, total))
        };
        // Crack that the forces ask for, minus the one that lets the water in, over the length.
        let excess = |tip: Real, side: Face| -> EResult<Real> {
            let r = self.resultant(&state(tip, side)?.1)?;
            let compressed = r.from_downstream.map_or(0.0, |a| {
                let far = if side == Face::Upstream {
                    a
                } else {
                    length - a
                };
                3.0 * far / length
            });
            Ok(1.0 - compressed - tip)
        };
        let mut side = Face::Upstream;
        if excess(0.0, side)? <= ROUNDING {
            side = Face::Downstream;
            if excess(0.0, side)? <= ROUNDING {
                return Ok(Cracking::Closed);
            }
        }
        let mut low = 0.0;
        for i in 1..STEPS {
            let mut high = i as Real / STEPS as Real;
            if excess(high, side)? > 0.0 {
                low = high;
                continue;
            }
            // The drains can make a jump here; the bracket closes on it or on the root.
            for _ in 0..60 {
                let middle = (low + high) / 2.0;
                if excess(middle, side)? > 0.0 {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            let (uplift, total) = state(high, side)?;
            return Ok(match self.pressed(&total)? {
                Some(pressure) => {
                    let compressed = pressure.contact_fraction * length;
                    Cracking::Open(Crack {
                        face: side,
                        length: length - compressed,
                        compressed,
                        uplift,
                        total,
                        max_stress: pressure.max,
                    })
                }
                None => Cracking::Through,
            });
        }
        Ok(Cracking::Through)
    }

    /// Contact without tension, as that of a footing as long as the section and 1 m wide.
    fn pressed(&self, total: &Total) -> EResult<Option<Pressure>> {
        let normal = self.resultant(total)?.normal;
        let plan = Plan::rectangle(self.length(), 1.0, [-self.length() / 2.0, 0.0], 0.0)?;
        // The origin is the downstream end and x goes toward it.
        let contact = plan.contact(Load {
            n: normal,
            mx: 0.0,
            my: -finite(total.moment, "moment on the section (N·m/m)")?,
            about: [0.0, 0.0],
        })?;
        Ok(match contact {
            Contact::Pressed(pressure) => Some(pressure),
            Contact::NoEquilibrium(_) => None,
        })
    }
}
