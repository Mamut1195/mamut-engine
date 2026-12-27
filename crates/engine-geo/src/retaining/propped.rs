//! Wall held by floors, struts or anchors at fixed heights, per metre: a beam over supports that
//! do not move, on a foot that turns or not. A basement wall, or a wall with several rows of ties.
//!
//! Depths go down from the top of the wall. A positive moment stretches the back face, where the
//! ground is, and a positive shear pushes what is above toward the front. The supports hold in
//! both senses: a negative reaction pulls the wall toward the front, and it is for the caller to
//! say if the floor can.
//!
//! Every pressure is linear by pieces, so the forces are exact.
//!
//! ```
//! use engine_geo::earth_pressure::Distribution;
//! use engine_geo::retaining::propped::*;
//! // 3 m under an even pressure of 8 kPa, held at the top and fixed at the foot.
//! let wall = Propped { pieces: vec![[3.0, 0.25]], supports: vec![0.0], fixed_foot: true };
//! let even = Distribution::linear(3.0, 8e3, 8e3)?;
//! let found = wall.solve(&[Pressing { pressure: &even, depth: 0.0, factor: 1.0 }], &[0.0])?;
//! assert!((found.reactions[0] - 3.0 / 8.0 * 24e3).abs() < 1e-6);
//! assert!((found.at(3.0)?.moment - 8e3 * 9.0 / 8.0).abs() < 1e-6);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::earth_pressure::{
    finite, invalid, not_negative, positive, Cut, Distribution, Thrust, DEPTH_TOLERANCE,
};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_linalg::{DMat, LinAlgBackend, ReferenceBackend};

/// Points and weights of Gauss of order 4 in `[−1, 1]`, exact up to degree 7: here, degree 4.
const GAUSS: [[Real; 2]; 4] = [
    [-0.861_136_311_594_052_6, 0.347_854_845_137_453_85],
    [-0.339_981_043_584_856_26, 0.652_145_154_862_546_2],
    [0.339_981_043_584_856_26, 0.652_145_154_862_546_2],
    [0.861_136_311_594_052_6, 0.347_854_845_137_453_85],
];

/// A wall with its supports.
#[derive(Clone, Debug, PartialEq)]
pub struct Propped {
    /// Height and thickness of each piece of the wall, m, from the top down. Their stiffness goes
    /// with the cube of the thickness.
    pub pieces: Vec<[Real; 2]>,
    /// Depth of each support, m, from the top down, all above the foot, which is one more.
    pub supports: Vec<Real>,
    /// Whether the foot cannot turn.
    pub fixed_foot: bool,
}

/// Pressure on a [`Propped`] wall.
#[derive(Clone, Copy, Debug)]
pub struct Pressing<'a> {
    /// From its own surface down to the foot or deeper.
    pub pressure: &'a Distribution,
    /// Depth of that surface below the top of the wall, m, not negative.
    pub depth: Real,
    /// Multiplies it.
    pub factor: Real,
}

impl Pressing<'_> {
    fn above(&self, depth: Real) -> EResult<Cut> {
        if depth <= self.depth {
            return Ok(Cut::ZERO);
        }
        let cut = self.pressure.above(depth - self.depth)?;
        Ok(Cut {
            force: self.factor * cut.force,
            moment: self.factor * cut.moment,
        })
    }
}

/// Forces of a section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Forces {
    /// N·m/m.
    pub moment: Real,
    /// N/m.
    pub shear: Real,
}

/// Largest value along a span and its depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    /// N·m/m or N/m, with its sign.
    pub value: Real,
    /// From the top of the wall, m.
    pub depth: Real,
}

/// Part of the wall between two supports, or over the first one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    /// Depths of its ends, m.
    pub ends: [Real; 2],
    /// Moment that stretches the back most; its value is zero if none does.
    pub back: Peak,
    /// The same for the front, with a negative value.
    pub front: Peak,
    /// Shear farthest from zero.
    pub shear: Peak,
}

/// Solved wall.
#[derive(Clone, Debug)]
pub struct Solution<'a> {
    /// Force of each support on the wall toward the ground, N/m.
    pub reactions: Vec<Real>,
    /// The same of the foot.
    pub foot: Real,
    /// Ends of the parts where the forces are smooth.
    cuts: Vec<Real>,
    supports: Vec<Real>,
    couples: Vec<Real>,
    pressures: Vec<Pressing<'a>>,
}

impl Propped {
    /// Height of the wall, m.
    pub fn height(&self) -> Real {
        self.pieces.iter().map(|p| p[0]).sum()
    }

    /// Thickness at a depth, m: at a joint, that of the piece below.
    pub fn thickness(&self, depth: Real) -> Real {
        let mut end = 0.0;
        for [height, thickness] in &self.pieces {
            end += height;
            if depth < end {
                return *thickness;
            }
        }
        self.pieces.last().map_or(0.0, |p| p[1])
    }

    /// Forces under the pressures and a couple at each support, N·m/m, positive when it stretches
    /// the back below it, as that of a floor that bears off the middle toward the front.
    ///
    /// # Errors
    /// Those of the pressures, `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for
    /// sizes that are not positive, supports out of order or not above the foot, a number of
    /// couples other than that of supports, or a wall on a foot that turns with no support.
    pub fn solve<'a>(&self, pressures: &[Pressing<'a>], couples: &[Real]) -> EResult<Solution<'a>> {
        for [height, thickness] in &self.pieces {
            positive(*height, "height of a piece (m)")?;
            positive(*thickness, "thickness of a piece (m)")?;
        }
        let height = positive(self.height(), "height of the wall (m)")?;
        let near = DEPTH_TOLERANCE * height;
        let mut last = -1.0;
        for depth in &self.supports {
            if not_negative(*depth, "depth of a support (m)")? <= last || *depth >= height - near {
                return Err(invalid(
                    "Propped wall: give the supports from the top down, all above the foot.",
                ));
            }
            last = *depth;
        }
        if self.supports.is_empty() && !self.fixed_foot {
            return Err(invalid(
                "Propped wall: without supports, the foot must be fixed.",
            ));
        }
        if couples.len() != self.supports.len() {
            return Err(invalid("Propped wall: give one couple for each support."));
        }
        let mut cuts = vec![0.0, height];
        cuts.extend(&self.supports);
        let mut end = 0.0;
        for piece in &self.pieces {
            end += piece[0];
            cuts.push(end);
        }
        for p in pressures {
            finite(p.factor, "factor of a pressure")?;
            not_negative(p.depth, "depth of a pressure (m)")?;
            let segments = p.pressure.segments().iter();
            cuts.push(p.depth);
            cuts.extend(segments.flat_map(|s| [p.depth + s.top, p.depth + s.bottom]));
        }
        // A joint next to a support or to the foot, by rounding, does not take its place.
        for place in self.supports.iter().chain([&height]) {
            for cut in cuts.iter_mut().filter(|c| (**c - place).abs() <= near) {
                *cut = *place;
            }
        }
        cuts.retain(|c| *c <= height);
        cuts.sort_by(Real::total_cmp);
        cuts.dedup_by(|b, a| *b - *a <= near);
        let mut solution = Solution {
            reactions: vec![0.0; couples.len()],
            foot: 0.0,
            cuts,
            supports: self.supports.clone(),
            couples: couples.to_vec(),
            pressures: pressures.to_vec(),
        };
        solution.reactions = self.reactions(&solution, height)?;
        solution.foot = solution.at(height)?.shear;
        finite(solution.foot, "reaction of the foot (N/m)")?;
        Ok(solution)
    }

    /// Those that leave every support in its place. With the turn of the foot `θ` and
    /// `I ∝ t³`, `∫ M·(ζ − z)/I dζ + θ·(h − z) = 0` from each support `z` down to the foot, and
    /// `M(h) = 0` if it turns.
    fn reactions(&self, free: &Solution<'_>, height: Real) -> EResult<Vec<Real>> {
        let n = self.supports.len();
        let size = n + usize::from(!self.fixed_foot);
        if size == 0 {
            return Ok(Vec::new());
        }
        let (mut matrix, mut rhs) = (vec![0.0; size * size], vec![0.0; size]);
        let scale = self.pieces[0][1];
        for ends in free.cuts.windows(2) {
            let (middle, half) = ((ends[0] + ends[1]) / 2.0, (ends[1] - ends[0]) / 2.0);
            let ratio = scale / self.thickness(middle);
            for [t, w] in GAUSS {
                let depth = middle + half * t;
                let weight = w * half * ratio * ratio * ratio;
                let moment = free.at(depth)?.moment;
                let arm = |i: usize| (depth - self.supports[i]).max(0.0) / height;
                for i in 0..n {
                    rhs[i] += weight * arm(i) * moment / height;
                    for j in 0..n {
                        matrix[i * size + j] += weight * arm(i) * arm(j);
                    }
                }
            }
        }
        if !self.fixed_foot {
            for (i, support) in self.supports.iter().enumerate() {
                let arm = (height - support) / height;
                matrix[i * size + n] = arm;
                matrix[n * size + i] = arm;
            }
            rhs[n] = free.at(height)?.moment / height;
        }
        let solved = ReferenceBackend
            .solve_dense(&DMat::new(size, size, matrix)?, &DMat::new(size, 1, rhs)?)?;
        Ok(solved.values()[..n].to_vec())
    }
}

impl Solution<'_> {
    /// Forces at a depth from the top, m; at a support, just below it.
    ///
    /// # Errors
    /// Those of the pressures.
    pub fn at(&self, depth: Real) -> EResult<Forces> {
        self.beside(depth, true)
    }

    /// The same just above it.
    ///
    /// # Errors
    /// Those of the pressures.
    pub fn above(&self, depth: Real) -> EResult<Forces> {
        self.beside(depth, false)
    }

    fn beside(&self, depth: Real, below: bool) -> EResult<Forces> {
        let mut forces = Forces {
            moment: 0.0,
            shear: 0.0,
        };
        for p in &self.pressures {
            let cut = p.above(depth)?;
            forces.moment += cut.moment;
            forces.shear += cut.force;
        }
        let all = self.supports.iter().zip(&self.reactions).zip(&self.couples);
        for ((place, reaction), couple) in all {
            if *place < depth || (below && *place == depth) {
                forces.moment += couple - reaction * (depth - place);
                forces.shear -= reaction;
            }
        }
        Ok(forces)
    }

    /// Largest forces of each span, from the top down; the part over the first support is one if
    /// it is not at the top.
    ///
    /// # Errors
    /// Those of the pressures.
    pub fn spans(&self) -> EResult<Vec<Span>> {
        let mut ends = vec![0.0];
        ends.extend(self.supports.iter().filter(|s| **s > 0.0));
        ends.extend(self.cuts.last());
        let mut found = Vec::with_capacity(ends.len());
        for pair in ends.windows(2) {
            let zero = Peak {
                value: 0.0,
                depth: pair[0],
            };
            let mut span = Span {
                ends: [pair[0], pair[1]],
                back: zero,
                front: zero,
                shear: zero,
            };
            let mut look = |depth: Real, forces: Forces| {
                let Forces { moment, shear } = forces;
                let at = |value| Peak { value, depth };
                if moment > span.back.value {
                    span.back = at(moment);
                }
                if moment < span.front.value {
                    span.front = at(moment);
                }
                if shear.abs() > span.shear.value.abs() {
                    span.shear = at(shear);
                }
            };
            let inside = |c: &[Real]| c[0] >= pair[0] && c[1] <= pair[1];
            for cut in self.cuts.windows(2).filter(|c| inside(c)) {
                let (from, to) = (cut[0], cut[1]);
                look(from, self.at(from)?);
                look(to, self.above(to)?);
                // The shear is a parabola a + b·t + c·t² there, with t from 0 to 1.
                let a = self.at(from)?.shear;
                let end = self.above(to)?.shear;
                let middle = self.at((from + to) / 2.0)?.shear;
                let c = 2.0 * (a + end - 2.0 * middle);
                let b = end - a - c;
                let root = b * b - 4.0 * a * c;
                let mut places = vec![-b / (2.0 * c)];
                if root >= 0.0 {
                    let q = -(b + if b < 0.0 { -1.0 } else { 1.0 } * math::sqrt(root)) / 2.0;
                    places.extend([q / c, a / q]);
                }
                for t in places {
                    if t > 0.0 && t < 1.0 {
                        let depth = from + t * (to - from);
                        look(depth, self.at(depth)?);
                    }
                }
            }
            found.push(span);
        }
        Ok(found)
    }
}
