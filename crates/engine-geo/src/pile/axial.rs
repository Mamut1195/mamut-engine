//! Load against settlement of a pile that shortens, by load transfer (Coyle and Reese 1966).
//!
//! With `w` the settlement of the pile, `Q` its force, positive in compression, and `s` the
//! settlement of the ground beside it, all downward,
//!
//! `EA·dw/dz = −Q`, `dQ/dz = weight − U·t(w − s)`, `Q(toe) = Qtoe(w − s)`
//!
//! The settlement of the toe fixes everything: the equations are integrated up from it to the
//! head by the fourth-order Runge-Kutta rule. So a curve that softens after its peak is no
//! trouble, and the load-settlement curve is followed past its own peak. For a load at the head,
//! [`Pile::under_load`] looks for the toe settlement that gives it.
//!
//! A settlement of the ground gives negative friction, and the neutral plane is where pile and
//! ground settle the same.
//!
//! The [`TzCurve`]s hold for one depth. Along a [`Span`] the resistance goes in a straight line
//! from that of the curve at its top to that at its bottom, both at the settlement of the pile
//! there. Beyond the table a curve goes on along its last segment, so give it a plateau.
//!
//! Each depth answers on its own: the settlement that a pile causes in the ground around, and so
//! in its neighbours, is not in the curves. For a group see [`block`](super::block).
use super::check::{finite, invalid, non_negative, positive};
use crate::tz::{qz::QzCurve, TzCurve};
use engine_core::{EResult, Real};

/// Length of pile between two depths with its ground.
#[derive(Clone, Copy, Debug)]
pub struct Span<'a> {
    /// Length, m.
    pub length: Real,
    /// Steps of the integration, from 1 to 4096.
    pub steps: usize,
    /// Axial stiffness EA, N.
    pub stiffness: Real,
    /// Perimeter in contact with the ground, m.
    pub perimeter: Real,
    /// Weight of the pile less the water it displaces, N/m; zero to leave it out.
    pub weight: Real,
    /// Friction at the top and at the bottom; `None` for a length without contact.
    pub friction: Option<[&'a TzCurve; 2]>,
    /// Settlement of the ground at the top and at the bottom, m.
    pub ground_settlement: [Real; 2],
}

/// Pile with its spans from the head down, and the curve of its toe, which moves relative to the
/// ground at the bottom of the last span.
#[derive(Clone, Debug)]
pub struct Pile<'a> {
    spans: Vec<Span<'a>>,
    toe: &'a QzCurve,
}

/// State of the pile at a depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Station {
    /// Depth, m.
    pub depth: Real,
    /// Force, N, positive in compression.
    pub force: Real,
    /// Settlement of the pile, m.
    pub settlement: Real,
    /// Unit friction, Pa, positive when it holds the pile up.
    pub friction: Real,
}

/// Forces and settlements along the pile.
#[derive(Clone, Debug, PartialEq)]
pub struct Transfer {
    /// Load on the head, N, positive downward.
    pub head_load: Real,
    /// Settlement of the head, m.
    pub head_settlement: Real,
    /// Force at the toe, N.
    pub toe_load: Real,
    /// Settlement of the toe, m.
    pub toe_settlement: Real,
    /// Depth, m, where friction changes from hanging on the pile to holding it, if it does.
    pub neutral_plane: Option<Real>,
    /// From the head to the toe. Where two spans meet there is one station of each.
    pub stations: Vec<Station>,
}

impl Transfer {
    /// Station with the largest compression; [`Self::stations`] is never empty.
    #[must_use]
    pub fn largest_force(&self) -> Station {
        let mut largest = self.stations[0];
        for &station in &self.stations {
            if station.force > largest.force {
                largest = station;
            }
        }
        largest
    }
}

impl<'a> Pile<'a> {
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for no spans, steps outside
    /// `1..=4096`, a length, stiffness, or perimeter that is not positive, or a negative weight.
    pub fn new(spans: Vec<Span<'a>>, toe: &'a QzCurve) -> EResult<Self> {
        if spans.is_empty() {
            return Err(invalid("give at least one span."));
        }
        let mut length = 0.0;
        for span in &spans {
            length = finite(
                length + positive(span.length, "span length (m)")?,
                "pile length (m)",
            )?;
            positive(span.stiffness, "axial stiffness EA (N)")?;
            positive(span.perimeter, "perimeter (m)")?;
            non_negative(span.weight, "weight of the pile (N/m)")?;
            for value in span.ground_settlement {
                finite(value, "settlement of the ground (m)")?;
            }
            if !(1..=4096).contains(&span.steps) {
                return Err(invalid("a span takes from 1 to 4096 steps."));
            }
        }
        Ok(Self { spans, toe })
    }

    fn toe_ground(&self) -> Real {
        self.spans[self.spans.len() - 1].ground_settlement[1]
    }

    /// State of the whole pile when its toe settles this much, m; negative when it is pulled up.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn at_toe_settlement(&self, toe_settlement: Real) -> EResult<Transfer> {
        let mut stations = Vec::new();
        let (toe_load, head) = self.climb(toe_settlement, Some(&mut stations))?;
        stations.reverse();
        Ok(Transfer {
            head_load: head[1],
            head_settlement: head[0],
            toe_load,
            toe_settlement,
            neutral_plane: self.neutral_plane(&stations),
            stations,
        })
    }

    /// Points of the load-settlement curve, one for each settlement of the toe.
    ///
    /// # Errors
    /// Those of [`Self::at_toe_settlement`].
    pub fn curve(&self, toe_settlements: &[Real]) -> EResult<Vec<Transfer>> {
        toe_settlements
            .iter()
            .map(|&settlement| self.at_toe_settlement(settlement))
            .collect()
    }

    /// State under a load on the head, N, positive downward and negative when it pulls.
    ///
    /// The toe settles from zero in growing steps, each 1.2 times the one before, until the load
    /// is reached. With curves that soften there may be several states with the same load; this
    /// is the first, unless the load is above the peak that lies within one step.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` when the ground cannot hold it.
    pub fn under_load(&self, load: Real) -> EResult<Transfer> {
        finite(load, "head load (N)")?;
        let start = self.toe_ground();
        let excess =
            |settlement: Real| -> EResult<Real> { Ok(self.climb(settlement, None)?.1[1] - load) };
        let first = excess(start)?;
        if first == 0.0 {
            return self.at_toe_settlement(start);
        }
        // A larger settlement of the toe gives a larger load.
        let way = -first.signum();
        let (mut near, mut step) = (start, 1e-9);
        let far = loop {
            let far = start + way * step;
            if excess(far)? * way >= 0.0 {
                break far;
            }
            if step > self.reach() {
                return Err(invalid(format!(
                    "the ground does not hold a head load of {load} N; lower it, or lengthen the pile."
                )));
            }
            near = far;
            step *= 1.2;
        };
        let (mut near, mut far) = (near, far);
        for _ in 0..400 {
            let middle = 0.5 * (near + far);
            if middle == near || middle == far {
                break;
            }
            if excess(middle)? * way >= 0.0 {
                far = middle;
            } else {
                near = middle;
            }
        }
        self.at_toe_settlement(far)
    }

    /// Movement after which every curve is past its table, m.
    fn reach(&self) -> Real {
        let last = |points: &[(Real, Real)]| {
            points
                .iter()
                .fold(0.0, |most: Real, point| most.max(point.0.abs()))
        };
        let mut reach = last(self.toe.points());
        for span in &self.spans {
            for curve in span.friction.iter().flatten() {
                reach = reach.max(last(curve.points()));
            }
            reach = reach.max(span.ground_settlement[0].abs());
            reach = reach.max(span.ground_settlement[1].abs());
        }
        100.0 * reach
    }

    /// Integrates from the toe to the head: the force at the toe, and `[w, Q]` at the head.
    fn climb(
        &self,
        toe_settlement: Real,
        mut stations: Option<&mut Vec<Station>>,
    ) -> EResult<(Real, [Real; 2])> {
        finite(toe_settlement, "settlement of the toe (m)")?;
        let toe_load = self.toe.at(toe_settlement - self.toe_ground())?;
        let mut state = [toe_settlement, toe_load];
        let mut bottom: Real = self.spans.iter().map(|span| span.length).sum();
        for span in self.spans.iter().rev() {
            let step = 1.0 / span.steps as Real;
            for i in 0..=span.steps {
                // Fraction of the span under the head side: 1 at its bottom.
                let t = (span.steps - i) as Real * step;
                if let Some(stations) = stations.as_deref_mut() {
                    stations.push(Station {
                        depth: bottom - (1.0 - t) * span.length,
                        force: state[1],
                        settlement: state[0],
                        friction: span.friction_at(t, state[0])?,
                    });
                }
                if i == span.steps {
                    break;
                }
                let after =
                    |k: [Real; 2], part: Real| [state[0] + part * k[0], state[1] + part * k[1]];
                let half = t - 0.5 * step;
                let next = (span.steps - i - 1) as Real * step;
                let k1 = span.slope(t, state)?;
                let k2 = span.slope(half, after(k1, 0.5 * step))?;
                let k3 = span.slope(half, after(k2, 0.5 * step))?;
                let k4 = span.slope(next, after(k3, step))?;
                for (j, value) in state.iter_mut().enumerate() {
                    *value += step / 6.0 * (k1[j] + 2.0 * (k2[j] + k3[j]) + k4[j]);
                }
                finite(state[0], "settlement (m)")?;
                finite(state[1], "force (N)")?;
            }
            bottom -= span.length;
        }
        Ok((toe_load, state))
    }

    fn neutral_plane(&self, stations: &[Station]) -> Option<Real> {
        stations.windows(2).find_map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            (a.friction < 0.0 && b.friction > 0.0)
                .then(|| a.depth + (b.depth - a.depth) * a.friction / (a.friction - b.friction))
        })
    }
}

impl Span<'_> {
    /// Unit friction at a fraction of the span from its top, Pa.
    fn friction_at(&self, t: Real, settlement: Real) -> EResult<Real> {
        let Some([top, bottom]) = self.friction else {
            return Ok(0.0);
        };
        let [s0, s1] = self.ground_settlement;
        let relative = settlement - (s0 + t * (s1 - s0));
        Ok((1.0 - t) * top.at(relative)? + t * bottom.at(relative)?)
    }

    /// Change of `[w, Q]` going up the whole span.
    fn slope(&self, t: Real, [settlement, force]: [Real; 2]) -> EResult<[Real; 2]> {
        let friction = self.friction_at(t, settlement)?;
        Ok([
            self.length * force / self.stiffness,
            self.length * (self.perimeter * friction - self.weight),
        ])
    }
}
