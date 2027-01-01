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
        self.search(|[_, force]| force - load)?.ok_or_else(|| {
            invalid(format!(
                "the ground does not hold a head load of {load} N; lower it, or lengthen the pile."
            ))
        })
    }

    /// State when the head settles this much, m; negative when it is pulled up. Past the peak of a
    /// pile that softens it is the first state with that settlement.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a settlement of more than a
    /// hundred times the longest curve.
    pub fn at_head_settlement(&self, settlement: Real) -> EResult<Transfer> {
        finite(settlement, "settlement of the head (m)")?;
        self.search(|[found, _]| found - settlement)?
            .ok_or_else(|| {
                invalid(format!(
                    "a head settlement of {settlement} m is far beyond the curves."
                ))
            })
    }

    /// Load against settlement of the head from zero to past the end of every curve, both pushing
    /// and pulling, for [`HeadCurve::stiffness`]. `factor` lowers the stiffness for the effect of
    /// the other piles of a group, by dividing the settlement at which the pile answers: the
    /// capacity stays. It comes from the caller, and is 1 for a pile alone.
    ///
    /// Each point is exact, and the toe settles 5 % more from one to the next.
    ///
    /// # Errors
    /// `ENG-E-0010` for a factor that is not positive, or a pile with weight or with ground that
    /// settles, which load it without any movement of the head; and those of
    /// [`Self::at_toe_settlement`].
    pub fn head_curve(&self, factor: Real) -> EResult<HeadCurve> {
        positive(factor, "factor of the axial stiffness")?;
        if self
            .spans
            .iter()
            .any(|span| span.weight != 0.0 || span.ground_settlement != [0.0; 2])
        {
            return Err(invalid(
                "the stiffness of the head takes a pile without weight and ground that does not settle.",
            ));
        }
        // Twice the longest curve.
        let most = 0.02 * self.reach();
        let mut sides = [vec![], vec![]];
        for (side, way) in sides.iter_mut().zip([1.0, -1.0]) {
            let mut toe = 1e-5 * most;
            let mut last = 0.0;
            while toe < 1.05 * most {
                let [settlement, force] = self.climb(way * toe, None)?.1;
                // A pile that shortens fast after a peak goes back: the head jumps over it.
                if way * settlement > last {
                    last = way * settlement;
                    side.push((settlement / factor, force));
                }
                toe *= 1.05;
            }
        }
        let [down, mut up] = sides;
        up.reverse();
        up.push((0.0, 0.0));
        up.extend(down);
        Ok(HeadCurve { points: up })
    }

    /// First state, as the toe moves from the settlement of its ground, where `excess` of the
    /// settlement and force of the head is zero. It grows with the movement of the toe.
    fn search(&self, excess: impl Fn([Real; 2]) -> Real) -> EResult<Option<Transfer>> {
        let start = self.toe_ground();
        let excess =
            |settlement: Real| -> EResult<Real> { Ok(excess(self.climb(settlement, None)?.1)) };
        let first = excess(start)?;
        if first == 0.0 {
            return self.at_toe_settlement(start).map(Some);
        }
        let way = -first.signum();
        let (mut near, mut step) = (start, 1e-9);
        let far = loop {
            let far = start + way * step;
            if excess(far)? * way >= 0.0 {
                break far;
            }
            if step > self.reach() {
                return Ok(None);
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
        self.at_toe_settlement(far).map(Some)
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

/// Load against settlement of the head of a pile, by [`Pile::head_curve`].
#[derive(Clone, Debug, PartialEq)]
pub struct HeadCurve {
    /// Settlement, m, and force, N, in increasing order of settlement; both are zero in one.
    points: Vec<(Real, Real)>,
}

impl HeadCurve {
    /// Force of the head at a settlement, N; constant beyond the ends.
    #[must_use]
    pub fn force(&self, settlement: Real) -> Real {
        let last = self.points.len() - 1;
        let i = self
            .points
            .partition_point(|p| p.0 <= settlement)
            .clamp(1, last);
        let ((w0, q0), (w1, q1)) = (self.points[i - 1], self.points[i]);
        let part = ((settlement - w0) / (w1 - w0)).clamp(0.0, 1.0);
        q0 + part * (q1 - q0)
    }

    /// Secant stiffness, N/m, for [`group`](super::group): the force over the settlement. Without
    /// settlement, that of a small push.
    #[must_use]
    pub fn stiffness(&self, settlement: Real) -> Real {
        let zero = self.points.partition_point(|p| p.0 < 0.0);
        let (first, force) = self.points[(zero + 1).min(self.points.len() - 1)];
        if (0.0..=first).contains(&settlement) {
            return force / first;
        }
        // The same when it is pulled up, where a rounding would lose the force.
        if let Some(&(first, force)) = zero.checked_sub(1).and_then(|i| self.points.get(i)) {
            if (first..0.0).contains(&settlement) {
                return force / first;
            }
        }
        self.force(settlement) / settlement
    }
}

impl HeadCurve {
    /// Slope of the curve at a settlement, N/m; zero beyond the ends.
    #[must_use]
    pub fn tangent(&self, settlement: Real) -> Real {
        let last = self.points.len() - 1;
        let i = self.points.partition_point(|p| p.0 <= settlement);
        if i == 0 || i > last {
            return 0.0;
        }
        let ((w0, q0), (w1, q1)) = (self.points[i - 1], self.points[i]);
        (q1 - q0) / (w1 - w0)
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
