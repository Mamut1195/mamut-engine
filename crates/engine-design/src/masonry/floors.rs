//! Lateral load of each story shared among the walls of a building.
//!
//! [`rigid`] is for floors that do not deform in their plane: walls take the load by their
//! stiffness, and the floor turns when the load does not pass through their center.
//! [`flexible`] is for floors much more flexible than the walls: each one is a row of simple
//! beams between lines of walls. Between both, the two answers are the usual bounds.
//!
//! Stories go from the lowest up. The shear of a story is the load of its floor and of those
//! above. Each story is as stiff as its walls fixed at their base, without the turn that the
//! walls below pass on to them: that is right for low buildings with stiff walls, and a tall
//! one needs a frame analysis.
//!
//! ```
//! use engine_design::masonry::floors::*;
//! use std::f64::consts::FRAC_PI_2;
//! let wall = |center, angle, stiffness| Wall { center, angle, stiffness, carries: None };
//! // Two walls along y, one three times stiffer, joined by one along x at y = 0.
//! let floor = Floor {
//!     height: 2.6,
//!     walls: vec![
//!         wall([0.0, 3.0], FRAC_PI_2, 3e8),
//!         wall([8.0, 3.0], FRAC_PI_2, 1e8),
//!         wall([4.0, 0.0], 0.0, 1e8),
//!     ],
//!     force: [0.0, 100e3],
//!     at: [2.0, 3.0],
//!     torque: 0.0,
//! };
//! let shared = rigid(&[floor])?;
//! assert!((shared[0].center[0] - 2.0).abs() < 1e-12);
//! assert!((shared[0].walls[0].direct - 75e3).abs() < 1e-6);
//! assert!(shared[0].walls[0].torsion.abs() < 1e-6);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Wall of a story in plan. It has no stiffness across its plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wall {
    /// A point of its middle line, m.
    pub center: [Real; 2],
    /// Direction of that line from x toward y, rad.
    pub angle: Real,
    /// Stiffness in its plane, N/m.
    pub stiffness: Real,
    /// Index of the wall of the story above that continues it, whose moment it receives.
    pub carries: Option<usize>,
}

/// Story: the walls under a floor and the lateral load of that floor.
#[derive(Clone, Debug, PartialEq)]
pub struct Floor {
    /// Height of its walls, m.
    pub height: Real,
    /// Its walls.
    pub walls: Vec<Wall>,
    /// Lateral load of this floor only, N.
    pub force: [Real; 2],
    /// Where it acts, m: the center of mass, moved by the eccentricity that a code adds.
    pub at: [Real; 2],
    /// Torque to add, N·m, from x toward y.
    pub torque: Real,
}

/// Force of a wall along its angle, in the direction of the load.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallForce {
    /// From the displacement of the floor without turning, N.
    pub direct: Real,
    /// From the turn of the floor, N. Codes that do not let torsion help ignore it when it
    /// opposes `direct`.
    pub torsion: Real,
    /// Moment at the base of the wall, N·m: this story and, through the walls it continues,
    /// those above. Floors are taken as hinges, without help from beams.
    pub moment: Real,
}

/// Story with a rigid floor.
#[derive(Clone, Debug, PartialEq)]
pub struct RigidStory {
    /// Shear of the story, N.
    pub shear: [Real; 2],
    /// Center of stiffness: a shear through it does not turn the floor, m.
    pub center: [Real; 2],
    /// Torque of the loads about that center, N·m, from x toward y.
    pub torque: Real,
    /// Torque that turns the floor 1 rad, N·m.
    pub torsional_stiffness: Real,
    /// Displacement of that center relative to the floor below, m.
    pub displacement: [Real; 2],
    /// Turn relative to the floor below, rad.
    pub turn: Real,
    /// Each wall, in the order given.
    pub walls: Vec<WallForce>,
}

/// Shares the load of each story by the stiffness of its walls, with torsion in plan.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range, a wall that carries one that is not
/// there, or a story whose walls do not hold it in every direction.
pub fn rigid(floors: &[Floor]) -> EResult<Vec<RigidStory>> {
    let mut stories: Vec<RigidStory> = Vec::with_capacity(floors.len());
    // Shear and torque about the origin of all the floors down to this one.
    let (mut shear, mut torque) = ([0.0; 2], 0.0);
    for floor in floors.iter().rev() {
        positive(floor.height, "story height (m)")?;
        for value in floor.force.iter().chain(&floor.at).chain([&floor.torque]) {
            finite(*value, "lateral load")?;
        }
        shear = [shear[0] + floor.force[0], shear[1] + floor.force[1]];
        torque += floor.at[0] * floor.force[1] - floor.at[1] * floor.force[0] + floor.torque;
        let above = stories.last().map_or(&[][..], |story| &story.walls);
        let story = rigid_story(floor, shear, torque, above)?;
        stories.push(story);
    }
    stories.reverse();
    Ok(stories)
}

fn rigid_story(
    floor: &Floor,
    shear: [Real; 2],
    torque: Real,
    above: &[WallForce],
) -> EResult<RigidStory> {
    // Direction and arm about the origin of each wall.
    let mut lines = Vec::with_capacity(floor.walls.len());
    let (mut xx, mut xy, mut yy, mut turned) = (0.0, 0.0, 0.0, [0.0; 2]);
    for wall in &floor.walls {
        let k = positive(wall.stiffness, "wall stiffness (N/m)")?;
        let [x, y] = wall.center;
        finite(x, "wall x (m)")?;
        finite(y, "wall y (m)")?;
        let (s, c) = math::sin_cos(finite(wall.angle, "wall angle (rad)")?);
        let arm = x * s - y * c;
        xx += k * c * c;
        xy += k * c * s;
        yy += k * s * s;
        turned = [turned[0] + k * arm * c, turned[1] + k * arm * s];
        lines.push((k, c, s, arm));
    }
    let det = xx * yy - xy * xy;
    let unstable = || {
        invalid("The walls of a story do not hold it: it needs walls in two directions, and not all through one point.")
    };
    if det.is_nan() || det <= 1e-12 * (xx + yy) * (xx + yy) {
        return Err(unstable());
    }
    let invert = |[a, b]: [Real; 2]| [(yy * a - xy * b) / det, (xx * b - xy * a) / det];
    // The arms about the center leave no force when the floor turns: Σ k (r − x s + y c) d = 0.
    let [minus_y, x] = invert(turned);
    let center = [x, -minus_y];
    let arms: Vec<Real> = lines
        .iter()
        .map(|(_, c, s, arm)| arm - center[0] * s + center[1] * c)
        .collect();
    let stiffness: Real = lines.iter().zip(&arms).map(|(l, r)| l.0 * r * r).sum();
    let size: Real = lines.iter().map(|l| l.0 * l.3 * l.3).sum();
    if stiffness.is_nan() || stiffness <= 1e-12 * size {
        return Err(unstable());
    }
    let torque = torque - (center[0] * shear[1] - center[1] * shear[0]);
    let displacement = invert(shear);
    let turn = torque / stiffness;
    let mut walls = Vec::with_capacity(lines.len());
    for ((wall, (k, c, s, _)), arm) in floor.walls.iter().zip(&lines).zip(&arms) {
        let direct = k * (c * displacement[0] + s * displacement[1]);
        let torsion = k * arm * turn;
        walls.push(WallForce {
            direct,
            torsion,
            moment: (direct + torsion) * floor.height + carried(wall.carries, above)?.moment,
        });
    }
    Ok(RigidStory {
        shear,
        center,
        torque,
        torsional_stiffness: stiffness,
        displacement,
        turn,
        walls,
    })
}

fn carried<T: Copy + Default>(index: Option<usize>, above: &[T]) -> EResult<T> {
    match index {
        None => Ok(T::default()),
        Some(i) => above.get(i).copied().ok_or_else(|| {
            invalid(format!(
                "A wall carries wall {i} of the story above, which is not there."
            ))
        }),
    }
}

impl Default for WallForce {
    fn default() -> Self {
        Self {
            direct: 0.0,
            torsion: 0.0,
            moment: 0.0,
        }
    }
}

/// Load of a flexible floor in the direction studied, along the axis across it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FloorLoad {
    /// Spread between two places, with its value at each, N/m.
    Spread {
        /// Where it starts and ends, m.
        between: [Real; 2],
        /// Its value at both, N/m.
        values: [Real; 2],
    },
    /// At one place.
    Point {
        /// Where, m.
        at: Real,
        /// Force, N.
        force: Real,
    },
}

/// Walls on one line, parallel to the direction studied.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Place of the line along the axis across the direction, m.
    pub at: Real,
    /// Its walls: stiffness, N/m, and the wall above that each continues, as `(line, wall)`.
    pub walls: Vec<(Real, Option<(usize, usize)>)>,
}

/// Story under a flexible floor, in one direction.
#[derive(Clone, Debug, PartialEq)]
pub struct FlexibleFloor {
    /// Height of its walls, m.
    pub height: Real,
    /// Lines of walls, in order.
    pub lines: Vec<Line>,
    /// Loads of this floor only.
    pub loads: Vec<FloorLoad>,
}

/// Line of walls under a flexible floor.
#[derive(Clone, Debug, PartialEq)]
pub struct LineForce {
    /// Force of the line, N.
    pub total: Real,
    /// Shear, N, and moment at the base, N·m, of each wall.
    pub walls: Vec<[Real; 2]>,
}

/// Shares the load of each story as simple beams between lines of walls.
///
/// A load beyond the last line hangs from the last span, which pulls back the line before it.
/// What a line takes goes down to the floor below at the same place, so lines may differ
/// from story to story. On each line, walls share by stiffness.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range, fewer than two lines, lines out of
/// order, or a wall that carries one that is not there.
pub fn flexible(floors: &[FlexibleFloor]) -> EResult<Vec<Vec<LineForce>>> {
    let mut stories: Vec<Vec<LineForce>> = Vec::with_capacity(floors.len());
    let mut from_above: Vec<FloorLoad> = Vec::new();
    for floor in floors.iter().rev() {
        positive(floor.height, "story height (m)")?;
        let places: Vec<Real> = floor.lines.iter().map(|line| line.at).collect();
        let mut reactions = beams(&places, &floor.loads)?;
        for (sum, part) in reactions.iter_mut().zip(beams(&places, &from_above)?) {
            *sum += part;
        }
        let above = stories.last().map_or(&[][..], Vec::as_slice);
        let mut story = Vec::with_capacity(places.len());
        for (line, total) in floor.lines.iter().zip(&reactions) {
            let mut sum = 0.0;
            for (stiffness, _) in &line.walls {
                sum += positive(*stiffness, "wall stiffness (N/m)")?;
            }
            if line.walls.is_empty() {
                return Err(invalid("A line of walls needs at least one wall."));
            }
            let mut walls = Vec::with_capacity(line.walls.len());
            for (stiffness, carries) in &line.walls {
                let shear = total * stiffness / sum;
                let moment = match carries {
                    None => 0.0,
                    Some((i, j)) => {
                        let walls = above.get(*i).map_or(&[][..], |line| &line.walls);
                        carried(Some(*j), walls)?[1]
                    }
                };
                walls.push([shear, shear * floor.height + moment]);
            }
            story.push(LineForce {
                total: *total,
                walls,
            });
        }
        from_above = places
            .iter()
            .zip(&reactions)
            .map(|(at, force)| FloorLoad::Point {
                at: *at,
                force: *force,
            })
            .collect();
        stories.push(story);
    }
    stories.reverse();
    Ok(stories)
}

/// Reactions of simple beams between supports, the end ones with overhangs.
fn beams(places: &[Real], loads: &[FloorLoad]) -> EResult<Vec<Real>> {
    for place in places {
        finite(*place, "place of a line of walls (m)")?;
    }
    if places.len() < 2 || places.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(invalid(
            "A flexible floor needs two or more lines of walls, in order and apart.",
        ));
    }
    let mut reactions = vec![0.0; places.len()];
    let mut take = |at: Real, force: Real| {
        // Span that holds it: the last one that starts before it.
        let inner = &places[1..places.len() - 1];
        let i = inner.iter().filter(|place| **place < at).count();
        let share = (at - places[i]) / (places[i + 1] - places[i]);
        reactions[i] += force * (1.0 - share);
        reactions[i + 1] += force * share;
    };
    for load in loads {
        match *load {
            FloorLoad::Point { at, force } => {
                take(
                    finite(at, "place of a load (m)")?,
                    finite(force, "load (N)")?,
                );
            }
            FloorLoad::Spread {
                between: [from, to],
                values: [first, last],
            } => {
                for value in [from, to, first, last] {
                    finite(value, "spread load")?;
                }
                if from >= to {
                    return Err(invalid("A spread load goes from a place to a later one."));
                }
                let mut cuts = vec![from];
                cuts.extend(places.iter().filter(|place| from < **place && **place < to));
                cuts.push(to);
                let value = |x: Real| first + (last - first) * (x - from) / (to - from);
                for pair in cuts.windows(2) {
                    // Two triangles, each with its resultant at a third.
                    let (a, b) = (pair[0], pair[1]);
                    let half = (b - a) / 2.0;
                    take(a + (b - a) / 3.0, value(a) * half);
                    take(b - (b - a) / 3.0, value(b) * half);
                }
            }
        }
    }
    Ok(reactions)
}

/// Area of walls over the area of floor, in x and in y, from the `(angle, area)` of each wall,
/// rad and m². A wall at an angle counts by the square of its cosine with each direction, as
/// its stiffness does.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn wall_density(walls: &[(Real, Real)], floor_area: Real) -> EResult<[Real; 2]> {
    positive(floor_area, "floor area (m²)")?;
    let mut sums = [0.0; 2];
    for (angle, area) in walls {
        positive(*area, "wall area (m²)")?;
        let (s, c) = math::sin_cos(finite(*angle, "wall angle (rad)")?);
        sums = [sums[0] + area * c * c, sums[1] + area * s * s];
    }
    Ok(sums.map(|sum| sum / floor_area))
}
