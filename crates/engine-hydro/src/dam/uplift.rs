//! Water pressure in the section, with drains and with a crack from upstream.
use super::actions::{Action, Cause, Gather, Loading};
use super::section::{Face, Section};
use crate::numeric::GAUSS_2;
use crate::{finite, invalid, not_negative};
use engine_core::{EResult, Real};

/// Water pressure in the section. It goes in a straight line from the headwater at the upstream
/// end to the tailwater at the downstream one, broken at the drains, and acts on the whole
/// section; to count part of it, give [`Cause::Uplift`] a factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Uplift {
    /// Line of drains, if it counts.
    pub drain: Option<Drain>,
    /// What the water does in a crack.
    pub crack: CrackWater,
}

/// Line of drains across the section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drain {
    /// Where it crosses the section, `x` in m.
    pub x: Real,
    /// Level where it lets the water out, m: that of the gallery.
    pub outlet: Real,
    /// Part of the head above the outlet, or above the tailwater if it is higher, that the
    /// drains take away, in `[0, 1]`.
    pub effectiveness: Real,
}

/// Water pressure in a crack that opens from upstream. In one from downstream it is that of the
/// tailwater, and the drains count while the crack does not reach them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrackWater {
    /// All the water of the face reaches the tip. A crack that passes the drains leaves them
    /// useless.
    Full,
    /// All the water of the face as far as the drains; past them, what the drains leave. Only for
    /// drains proven to work with the crack open.
    FullToDrains,
    /// The pressure from before the crack: for a crack that lasts an instant, in an earthquake.
    Unchanged,
}

/// A stretch of the section with a linear head: fractions of the length and levels, m.
#[derive(Clone, Copy, Debug)]
struct Stretch {
    from: Real,
    to: Real,
    heads: [Real; 2],
}

impl Section {
    /// Water levels at the ends: no lower than the section, where the pressure is zero.
    fn end_heads(&self, loading: &Loading) -> [Real; 2] {
        let level = |water: Option<Real>, end: Real| water.map_or(end, |w| w.max(end));
        [
            level(loading.headwater, self.upstream[1]),
            level(loading.tailwater, self.downstream[1]),
        ]
    }

    /// Checks the drains, and gives their place as a fraction of the section.
    pub(super) fn drain_place(&self, loading: &Loading) -> EResult<Option<Real>> {
        let Some(drain) = loading.uplift.and_then(|u| u.drain) else {
            return Ok(None);
        };
        finite(drain.outlet, "level of the outlet of the drains (m)")?;
        if not_negative(drain.effectiveness, "effectiveness of the drains")? > 1.0 {
            return Err(invalid(
                "Dam: the effectiveness of the drains must be in [0, 1].",
            ));
        }
        let (a, b) = (self.upstream[0], self.downstream[0]);
        let s = (finite(drain.x, "x of the drains (m)")? - a) / (b - a);
        if !(s > 0.0 && s < 1.0) {
            return Err(invalid(format!(
                "Dam: the drains must cross the section, between x = {a} and x = {b} m; leave them \
                 out where they do not."
            )));
        }
        Ok(Some(s))
    }

    /// Heads along the section with a crack up to the fraction `tip`, from `side`.
    fn stretches(
        &self,
        loading: &Loading,
        uplift: &Uplift,
        drain: Option<Real>,
        tip: Real,
        side: Face,
    ) -> Vec<Stretch> {
        let [headwater, tailwater] = self.end_heads(loading);
        // From the face that opens to the other one; at the end it is turned around.
        let turned = side == Face::Downstream;
        let [up, down] = if turned {
            [tailwater, headwater]
        } else {
            [headwater, tailwater]
        };
        let drain = drain.map(|at| if turned { 1.0 - at } else { at });
        let tip = if uplift.crack == CrackWater::Unchanged {
            0.0
        } else {
            tip
        };
        let line = |from: Real, to: Real, a: Real, b: Real| {
            if turned {
                Stretch {
                    from: 1.0 - to,
                    to: 1.0 - from,
                    heads: [b, a],
                }
            } else {
                Stretch {
                    from,
                    to,
                    heads: [a, b],
                }
            }
        };
        let plain = vec![line(0.0, tip, up, up), line(tip, 1.0, up, down)];
        let (Some(at), Some(data)) = (drain, uplift.drain) else {
            return plain;
        };
        let outlet = data.outlet.max(tailwater);
        // Head left where it would be `head` without drains; they take nothing below the outlet.
        let left = |head: Real| {
            if head > outlet {
                outlet + (1.0 - data.effectiveness) * (head - outlet)
            } else {
                head
            }
        };
        if tip <= at {
            let head = left(down + (up - down) * (1.0 - at) / (1.0 - tip));
            vec![
                line(0.0, tip, up, up),
                line(tip, at, up, head),
                line(at, 1.0, head, down),
            ]
        } else if uplift.crack == CrackWater::FullToDrains {
            let head = left(up);
            vec![
                line(0.0, at, up, up),
                line(at, tip, head, head),
                line(tip, 1.0, head, down),
            ]
        } else {
            plain
        }
    }

    /// Uplift with a crack from `side` as long as a fraction of the section; `None` if it does not count.
    pub(super) fn uplift(
        &self,
        loading: &Loading,
        tip: Real,
        side: Face,
    ) -> EResult<Option<Action>> {
        let Some(uplift) = &loading.uplift else {
            return Ok(None);
        };
        let drain = self.drain_place(loading)?;
        let mut gather = Gather::new(self, Cause::Uplift);
        let [tx, ty] = self.along();
        let length = self.length();
        for stretch in self.stretches(loading, uplift, drain, tip, side) {
            let Stretch { from, to, heads } = stretch;
            let depth = |t: Real| {
                heads[0] + (heads[1] - heads[0]) * t - self.point(from + (to - from) * t)[1]
            };
            // Cut where the pressure would be suction, as under a gallery outlet below the base.
            let (a, b) = (depth(0.0), depth(1.0));
            let (start, end) = match (a >= 0.0, b >= 0.0) {
                (true, true) => (0.0, 1.0),
                (true, false) => (0.0, a / (a - b)),
                (false, true) => (a / (a - b), 1.0),
                (false, false) => continue,
            };
            for (node, weight) in GAUSS_2 {
                let t = start + (end - start) * node;
                let force = loading.water_unit_weight
                    * depth(t)
                    * (to - from)
                    * (end - start)
                    * length
                    * weight;
                gather.force(self.point(from + (to - from) * t), -ty * force, -tx * force);
            }
        }
        gather.finish().map(Some)
    }

    /// Uplift pressure at both ends, Pa; zero if it does not count.
    pub(super) fn end_uplift(&self, loading: &Loading) -> [Real; 2] {
        if loading.uplift.is_none() {
            return [0.0; 2];
        }
        let [up, down] = self.end_heads(loading);
        [
            loading.water_unit_weight * (up - self.upstream[1]),
            loading.water_unit_weight * (down - self.downstream[1]),
        ]
    }
}
