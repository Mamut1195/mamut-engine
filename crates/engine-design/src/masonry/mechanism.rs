//! Walls that overturn out of their plane as rigid blocks: the acceleration that starts it and
//! the displacement that ends it.
//!
//! Existing walls of brick, stone, or adobe fail this way when floors and cross walls do not
//! hold them. Weights push sideways with a share α of themselves. The virtual work of a small
//! turn gives the α that starts the mechanism, and the same work in the turned position gives
//! the curve of α until it reaches zero, where the wall falls by itself.
//!
//! [`Mechanism::Overturning`] is a wall that turns about its foot or about a floor, alone or
//! with the wedge of cross wall that goes with it. [`Mechanism::Bending`] is a wall held at
//! its foot and its head that breaks between them; [`Facade::weakest`] finds where. The blocks
//! do not deform, slide, or fall apart: masonry of rubble or two loose leaves can fail
//! before. Crushing at the hinges counts by moving them inward, [`hinge_inset`].
//!
//! `x` points to the side where the wall falls and `y` up.
//!
//! ```
//! use engine_design::masonry::mechanism::*;
//! // Wall of 3 m by 0.4 m that turns about its outer edge: α = t/h, and it falls at atan(t/h).
//! let wall = Blocks {
//!     mechanism: Mechanism::Overturning { hinge: [0.4, 0.0] },
//!     loads: vec![Load::weight([0.2, 1.5], 20e3)],
//! };
//! assert!((wall.start()?.multiplier - 0.4 / 3.0).abs() < 1e-12);
//! let curve = wall.curve([0.2, 1.5], 11)?;
//! let last = curve[10];
//! assert!(last.multiplier == 0.0 && (last.displacement - 0.2).abs() < 0.02);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::{least, magnitude};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};
use std::f64::consts::FRAC_PI_2;

/// How the wall moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mechanism {
    /// One block turns about a hinge.
    Overturning {
        /// Point about which it turns, m.
        hinge: [Real; 2],
    },
    /// Two blocks: the lower turns about its foot, and the upper leans on it while its head
    /// can only go up or down.
    Bending {
        /// Hinge at the foot, m, on the side where the wall falls.
        base: [Real; 2],
        /// Hinge between both blocks, m, on the other side.
        middle: [Real; 2],
        /// Hinge at the head, m, on the side where the wall falls.
        top: [Real; 2],
    },
}

/// Force on a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    /// Where it acts, m.
    pub at: [Real; 2],
    /// Force that does not change with the earthquake, N: a weight is negative in `y`, and a
    /// tie that holds the wall is negative in `x`.
    pub force: [Real; 2],
    /// Weight that also pushes sideways, times the multiplier, N.
    pub inertia: Real,
    /// Whether it is on the upper block. An overturning wall has only the lower one.
    pub upper: bool,
}

/// Rigid blocks with their loads.
#[derive(Clone, Debug, PartialEq)]
pub struct Blocks {
    /// How they move.
    pub mechanism: Mechanism,
    /// Their loads.
    pub loads: Vec<Load>,
}

/// Start of a mechanism.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    /// Share of the weights that starts it, pushing sideways. Zero or less when the wall falls
    /// without earthquake.
    pub multiplier: Real,
    /// Share of the weights that takes part, `(Σ P δ)² / (Σ P · Σ P δ²)`. The acceleration
    /// that starts the mechanism is `multiplier · g / mass_share`.
    pub mass_share: Real,
}

/// Point of the curve of a mechanism.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvePoint {
    /// Turn of the lower block, rad.
    pub turn: Real,
    /// Horizontal displacement of the point followed, m.
    pub displacement: Real,
    /// Share of the weights that keeps the wall in balance there.
    pub multiplier: Real,
}

/// Displacement of a point and how it changes with the turn.
struct Motion {
    moved: [Real; 2],
    rate: [Real; 2],
}

impl Load {
    /// Weight, N, on the lower block, that also pushes sideways.
    pub fn weight(at: [Real; 2], weight: Real) -> Self {
        Self {
            at,
            force: [0.0, -weight],
            inertia: weight,
            upper: false,
        }
    }

    /// Horizontal force, N, on the lower block: positive for a thrust, negative for a tie.
    pub fn push(at: [Real; 2], force: Real) -> Self {
        Self {
            at,
            force: [force, 0.0],
            inertia: 0.0,
            upper: false,
        }
    }
}

/// Depth from the edge to the hinge of masonry that crushes under a compression, m: half the
/// block that carries it with a uniform stress.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn hinge_inset(compression: Real, stress: Real, length: Real) -> EResult<Real> {
    magnitude(compression, "compression (N)")?;
    positive(stress, "crushing stress (Pa)")?;
    Ok(compression / (2.0 * stress * positive(length, "wall length (m)")?))
}

/// A vector turned toward +x by an angle.
fn turned([x, y]: [Real; 2], angle: Real) -> [Real; 2] {
    let (s, c) = math::sin_cos(angle);
    [x * c + y * s, y * c - x * s]
}

fn minus(a: [Real; 2], b: [Real; 2]) -> [Real; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

impl Mechanism {
    fn check(&self) -> EResult<()> {
        let points = match *self {
            Self::Overturning { hinge } => vec![hinge],
            Self::Bending { base, middle, top } => {
                if !(base[1] < middle[1] && middle[1] < top[1]) {
                    return Err(invalid(
                        "The hinges of a wall that bends go up: base, middle, and top.",
                    ));
                }
                vec![base, middle, top]
            }
        };
        for value in points.iter().flatten() {
            finite(*value, "hinge coordinate (m)")?;
        }
        Ok(())
    }

    /// Motion of a point after the lower block has turned; `None` past the end of the motion.
    fn motion(&self, at: [Real; 2], upper: bool, turn: Real) -> Option<Motion> {
        let about = |hinge: [Real; 2], point: [Real; 2]| {
            let [x, y] = turned(minus(point, hinge), turn);
            ([hinge[0] + x, hinge[1] + y], [y, -x])
        };
        let (now, rate) = match *self {
            Self::Overturning { hinge } => about(hinge, at),
            Self::Bending { base, .. } if !upper => about(base, at),
            Self::Bending { base, middle, top } => {
                let (joint, speed) = about(base, middle);
                // The upper block turns back by φ, so that its head stays on its vertical.
                let arm = minus(top, middle);
                let reach = math::hypot(arm[0], arm[1]);
                let across = top[0] - joint[0];
                let up = math::sqrt(reach * reach - across * across);
                if up.is_nan() || up <= 0.0 {
                    return None;
                }
                let back = math::atan2(arm[1], arm[0]) - math::atan2(up, across);
                let faster = speed[0] / up;
                let [x, y] = turned(minus(at, middle), back);
                (
                    [joint[0] + x, joint[1] + y],
                    [speed[0] + faster * -y, speed[1] + faster * x],
                )
            }
        };
        Some(Motion {
            moved: minus(now, at),
            rate,
        })
    }
}

impl Blocks {
    /// Multiplier that starts the mechanism, and the mass that takes part.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, or weights that do not push the
    /// mechanism forward.
    pub fn start(&self) -> EResult<Start> {
        self.check()?;
        let Some(multiplier) = self.multiplier(0.0) else {
            return Err(self.stuck());
        };
        let (mut weight, mut first, mut second) = (0.0, 0.0, 0.0);
        for load in &self.loads {
            let along = self.rate(load, 0.0).map_or(0.0, |rate| rate[0]);
            weight += load.inertia;
            first += load.inertia * along;
            second += load.inertia * along * along;
        }
        Ok(Start {
            multiplier,
            mass_share: first * first / (weight * second),
        })
    }

    /// Curve from the start to where the wall falls by itself, at even turns, following the
    /// horizontal displacement of a point of the lower block, or of the upper one above the
    /// middle hinge. The last point has a multiplier of zero.
    ///
    /// A wall that already falls without earthquake gives only its first point.
    ///
    /// # Errors
    /// Those of [`Self::start`], and `ENG-E-0010` for fewer than two points or a mechanism
    /// that never falls, as with a tie stronger than the weights.
    pub fn curve(&self, follow: [Real; 2], points: usize) -> EResult<Vec<CurvePoint>> {
        let start = self.start()?;
        for value in follow {
            finite(value, "coordinate of the point followed (m)")?;
        }
        if points < 2 {
            return Err(invalid("A curve needs at least two points."));
        }
        let upper = match self.mechanism {
            Mechanism::Overturning { .. } => false,
            Mechanism::Bending { middle, .. } => follow[1] > middle[1],
        };
        let point = |turn: Real, multiplier: Real| CurvePoint {
            turn,
            displacement: self
                .mechanism
                .motion(follow, upper, turn)
                .map_or(0.0, |motion| motion.moved[0]),
            multiplier,
        };
        if start.multiplier <= 0.0 {
            return Ok(vec![point(0.0, start.multiplier)]);
        }
        let last = self.fall()?;
        Ok((0..points)
            .map(|i| {
                if i + 1 == points {
                    return point(last, 0.0);
                }
                let turn = last * i as Real / (points - 1) as Real;
                point(turn, self.multiplier(turn).unwrap_or(0.0))
            })
            .collect())
    }

    /// Turn at which the multiplier first reaches zero.
    fn fall(&self) -> EResult<Real> {
        const STEPS: usize = 4000;
        let mut low = 0.0;
        for i in 1..=STEPS {
            let mut high = FRAC_PI_2 * i as Real / STEPS as Real;
            match self.multiplier(high) {
                Some(value) if value > 0.0 => low = high,
                Some(_) => {
                    for _ in 0..80 {
                        let middle = (low + high) / 2.0;
                        if self.multiplier(middle).is_some_and(|value| value > 0.0) {
                            low = middle;
                        } else {
                            high = middle;
                        }
                    }
                    return Ok(high);
                }
                None => break,
            }
        }
        Err(invalid(
            "The wall never falls by itself: a constant force holds it. Give the tie only up to the turn where it breaks.",
        ))
    }

    /// Multiplier in balance at a turn; `None` where the weights do not push forward.
    fn multiplier(&self, turn: Real) -> Option<Real> {
        let (mut held, mut pushed, mut size) = (0.0, 0.0, 0.0);
        for load in &self.loads {
            let [x, y] = self.rate(load, turn)?;
            held -= load.force[0] * x + load.force[1] * y;
            pushed += load.inertia * x;
            size += load.inertia * x.abs();
        }
        (pushed > 1e-12 * size).then(|| held / pushed)
    }

    fn rate(&self, load: &Load, turn: Real) -> Option<[Real; 2]> {
        self.mechanism
            .motion(load.at, load.upper, turn)
            .map(|motion| motion.rate)
    }

    fn stuck(&self) -> EngineError {
        invalid("No weight pushes this mechanism forward: put the weights above its hinge.")
    }

    fn check(&self) -> EResult<()> {
        self.mechanism.check()?;
        let single = matches!(self.mechanism, Mechanism::Overturning { .. });
        for load in &self.loads {
            for value in load.at.iter().chain(&load.force) {
                finite(*value, "load on a block")?;
            }
            magnitude(load.inertia, "weight that pushes sideways (N)")?;
            if single && load.upper {
                return Err(invalid("A wall that overturns has no upper block."));
            }
        }
        Ok(())
    }
}

/// Part of a facade with one thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Course {
    /// Heights of its lower and upper sides, m.
    pub between: [Real; 2],
    /// Its inner and outer faces, m; it falls outward.
    pub faces: [Real; 2],
    /// Its weight, N.
    pub weight: Real,
}

/// Facade held at its foot and at its head, for one story or more.
#[derive(Clone, Debug, PartialEq)]
pub struct Facade {
    /// Its parts, from the foot up without gaps.
    pub courses: Vec<Course>,
    /// Loads of floors, vaults, and ties. Their `upper` is ignored: the height says it.
    pub loads: Vec<Load>,
    /// Depth of the hinges from the face, m; see [`hinge_inset`].
    pub inset: Real,
}

impl Facade {
    /// Blocks that form when it breaks at a height, m. A load at that height goes with the
    /// lower one, and where the thickness changes the hinge is in the thinner part.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a height outside the facade.
    pub fn broken_at(&self, height: Real) -> EResult<Blocks> {
        let [foot, head] = self.check()?;
        if finite(height, "height of the hinge (m)")? <= foot || height >= head {
            return Err(invalid("The wall breaks between its foot and its head."));
        }
        let met = self
            .courses
            .iter()
            .filter(|course| course.between[0] <= height && height <= course.between[1]);
        let inner = met.fold(Real::NEG_INFINITY, |inner, course| {
            inner.max(course.faces[0])
        });
        let first = &self.courses[0];
        let last = &self.courses[self.courses.len() - 1];
        let mechanism = Mechanism::Bending {
            base: [first.faces[1] - self.inset, foot],
            middle: [inner + self.inset, height],
            top: [last.faces[1] - self.inset, head],
        };
        let mut loads = Vec::with_capacity(self.courses.len() + 1 + self.loads.len());
        for course in &self.courses {
            let [low, high] = course.between;
            let cut = height.clamp(low, high);
            for (from, to, upper) in [(low, cut, false), (cut, high, true)] {
                if to > from {
                    let weight = course.weight * (to - from) / (high - low);
                    let middle = (course.faces[0] + course.faces[1]) / 2.0;
                    loads.push(Load {
                        upper,
                        ..Load::weight([middle, (from + to) / 2.0], weight)
                    });
                }
            }
        }
        loads.extend(self.loads.iter().map(|load| Load {
            upper: load.at[1] > height,
            ..*load
        }));
        Ok(Blocks { mechanism, loads })
    }

    /// Blocks when the part above a height, m, turns outward as one, without anything that holds
    /// its head. A load at that height stays below, and where the thickness changes the hinge is
    /// at the edge that both parts share.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a height outside the facade.
    pub fn overturning_at(&self, height: Real) -> EResult<Blocks> {
        let [foot, head] = self.check()?;
        if finite(height, "height of the hinge (m)")? < foot || height >= head {
            return Err(invalid(
                "The wall turns about its foot or a height above it.",
            ));
        }
        let met = self
            .courses
            .iter()
            .filter(|course| course.between[0] <= height && height <= course.between[1]);
        let outer = met.fold(Real::INFINITY, |outer, course| outer.min(course.faces[1]));
        let hinge = [outer - self.inset, height];
        let above = self
            .courses
            .iter()
            .filter(|course| course.between[1] > height);
        let mut loads: Vec<Load> = above
            .map(|course| {
                let [low, high] = course.between;
                let from = low.max(height);
                let middle = (course.faces[0] + course.faces[1]) / 2.0;
                let weight = course.weight * (high - from) / (high - low);
                Load::weight([middle, (from + high) / 2.0], weight)
            })
            .collect();
        let carried = self.loads.iter().filter(|load| load.at[1] > height);
        loads.extend(carried.map(|load| Load {
            upper: false,
            ..*load
        }));
        Ok(Blocks {
            mechanism: Mechanism::Overturning { hinge },
            loads,
        })
    }

    /// Height where it breaks with the least multiplier, m, and its blocks.
    ///
    /// # Errors
    /// Those of [`Self::broken_at`] and [`Blocks::start`].
    pub fn weakest(&self) -> EResult<(Real, Blocks)> {
        let [foot, head] = self.check()?;
        // The multiplier can jump where a load or a thickness changes.
        let mut cuts = vec![foot, head];
        cuts.extend(self.courses.iter().map(|course| course.between[0]));
        cuts.extend(self.loads.iter().map(|load| load.at[1]));
        cuts.retain(|cut| *cut >= foot && *cut <= head);
        cuts.sort_by(Real::total_cmp);
        cuts.dedup();
        let multiplier = |height: Real| {
            let blocks = self.broken_at(height).ok();
            blocks
                .and_then(|blocks| blocks.multiplier(0.0))
                .unwrap_or(Real::INFINITY)
        };
        let mut best = (foot, Real::INFINITY);
        for pair in cuts.windows(2) {
            let found = least(multiplier, [pair[0], pair[1]]);
            if found.1 < best.1 {
                best = found;
            }
        }
        let blocks = self.broken_at(best.0)?;
        blocks.start()?;
        Ok((best.0, blocks))
    }

    fn check(&self) -> EResult<[Real; 2]> {
        for course in &self.courses {
            for value in course.between.iter().chain(&course.faces) {
                finite(*value, "side of a course (m)")?;
            }
            positive(course.weight, "weight of a course (N)")?;
            if course.between[0] >= course.between[1] || course.faces[0] >= course.faces[1] {
                return Err(invalid(
                    "A course goes from its lower to its upper side, and from its inner to its outer face.",
                ));
            }
            if 2.0 * magnitude(self.inset, "hinge inset (m)")? >= course.faces[1] - course.faces[0]
            {
                return Err(invalid("The hinges are deeper than half the wall."));
            }
        }
        let (Some(first), Some(last)) = (self.courses.first(), self.courses.last()) else {
            return Err(invalid("A facade needs at least one course."));
        };
        if self
            .courses
            .windows(2)
            .any(|pair| pair[0].between[1] != pair[1].between[0])
        {
            return Err(invalid("The courses of a facade follow each other upward."));
        }
        Ok([first.between[0], last.between[1]])
    }
}
