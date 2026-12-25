//! Whole building of masonry walls: gravity, lateral load, and strength of every wall at once.
//!
//! It joins the other modules. The stiffness of each wall comes from [`stiffness`], solid or
//! with openings; [`floors`] shares the load of each story; gravity and moments go down through
//! the walls that continue; and [`super::pier`] compares each pier with its modes of failure.
//!
//! What it takes for granted is what [`floors`] says: walls fixed at the base of each story and
//! floors that do not bend them. The weight is centered in the length of each wall. Gravity
//! alone is not compared, because out of its plane a wall fails before: see
//! [`super::slender`].
//!
//! ```
//! use engine_design::masonry::building::*;
//! use engine_design::masonry::{pier::Joint, stiffness::Elastic};
//! // Illustrative values: they are not those of any code.
//! let masonry = Material {
//!     joint: Joint { cohesion: 0.2e6, friction: 0.4, limit: None },
//!     tension: 0.15e6, crushing: 3e6, shape_factor: Some(1.5),
//!     elastic: Some(Elastic { young: 2e9, shear: 0.8e9 }),
//!     unit_weight: 18e3, factors: [0.7; 4],
//! };
//! let wall = |name, start, end| Wall {
//!     name, start, end, thickness: 0.15, material: masonry, openings: vec![], stiffness: None,
//!     loads: [40e3, 10e3], carries: vec![], transferred: false, strengthening: vec![],
//! };
//! let house = Building {
//!     diaphragm: Diaphragm::Rigid, torsion_helps: false,
//!     stories: vec![Story { height: 2.5, area: 48.0, extent: None, walls: vec![
//!         wall("west", [0.0, 0.0], [0.0, 6.0]), wall("east", [8.0, 0.0], [8.0, 3.0]),
//!         wall("south", [0.0, 0.0], [8.0, 0.0]),
//!     ]}],
//! };
//! let ready = house.prepare()?;
//! let load = Lateral { force: [0.0, 60e3], at: [4.0, 3.0], torque: 0.0 };
//! let forces = ready.forces(&LoadCase { gravity: [1.0, 0.25], lateral: vec![load] })?;
//! // The floor turns toward its flexible side: the west wall loses shear, which is not counted.
//! let west = forces[0].walls[0];
//! assert!(west.torsion < 0.0 && west.shear == west.direct);
//! let piers = ready.compare(0, 0, &west)?;
//! assert!(piers[0].utilization < 1.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::floors::{self, FlexibleFloor, Floor, FloorLoad, Line, RigidStory};
use super::pier::{
    shape_factor, Axial, Ends, Joint, Masonry, Mode, Pier, Strengthening, Strengths,
};
use super::stiffness::{self, Carried, Elastic, Joined, Opening, Perforated, PierShare};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Lines of walls closer than this are one, m.
const TOGETHER: Real = 1e-3;
/// Part of the moment that stands for a shear of zero, to compare bending alone.
const NO_SHEAR: Real = 1e-9;
/// Sine of the angle at which two directions still count as the same.
const ALIGNED: Real = 1e-3;

/// How the floors share the lateral load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diaphragm {
    /// As [`floors::rigid`].
    Rigid,
    /// As [`floors::flexible`], in x and in y apart: every wall goes along one of them.
    Flexible,
}

/// Masonry of a wall, with the factor of each mode in the order of
/// [`Modes::scaled`](super::pier::Modes::scaled).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Its bed joints.
    pub joint: Joint,
    /// Diagonal tension strength, Pa.
    pub tension: Real,
    /// Uniform stress of the compressed block at the toe, Pa.
    pub crushing: Real,
    /// Largest shear stress over the mean one; `None` takes [`shape_factor`] of each pier.
    pub shape_factor: Option<Real>,
    /// Moduli, needed by a wall without a given stiffness and by one with openings.
    pub elastic: Option<Elastic>,
    /// Weight of the wall, N/m³.
    pub unit_weight: Real,
    /// Factors of sliding, diagonal, toe crushing, and rocking.
    pub factors: [Real; 4],
}

/// Wall of a story.
#[derive(Clone, Debug)]
pub struct Wall<'a> {
    /// For the messages.
    pub name: &'a str,
    /// Where its middle line starts in plan, m.
    pub start: [Real; 2],
    /// Where it ends, m.
    pub end: [Real; 2],
    /// Thickness, m.
    pub thickness: Real,
    /// Its masonry.
    pub material: Material,
    /// Openings from its start.
    pub openings: Vec<Opening>,
    /// Stiffness in its plane, N/m; `None` takes that of a wall fixed at its base only.
    pub stiffness: Option<Real>,
    /// Permanent and variable load that its floor puts on it, N, without its own weight.
    pub loads: [Real; 2],
    /// Walls of the story above that rest on it.
    pub carries: Vec<usize>,
    /// Whether something other than a wall takes it to the ground.
    pub transferred: bool,
    /// Ties and bars of some of its piers; a solid wall is pier 0.
    pub strengthening: Vec<(usize, Strengthening<'a>)>,
}

/// Story: a floor and the walls under it.
#[derive(Clone, Debug)]
pub struct Story<'a> {
    /// Height of its walls, m.
    pub height: Real,
    /// Area of its floor, m², for the density of walls.
    pub area: Real,
    /// Two opposite corners of the floor over which a flexible one spreads its load, m.
    pub extent: Option<[[Real; 2]; 2]>,
    /// Its walls.
    pub walls: Vec<Wall<'a>>,
}

/// Building, with its stories from the lowest up.
#[derive(Clone, Debug)]
pub struct Building<'a> {
    /// How its floors work.
    pub diaphragm: Diaphragm,
    /// Whether the torsion that opposes the direct shear of a wall reduces it.
    pub torsion_helps: bool,
    /// Its stories.
    pub stories: Vec<Story<'a>>,
}

/// Lateral load of one floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lateral {
    /// Force of this floor only, N.
    pub force: [Real; 2],
    /// Where its resultant acts, m.
    pub at: [Real; 2],
    /// Torque to add, N·m, from x toward y; only with rigid floors.
    pub torque: Real,
}

/// Loads that act together.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadCase {
    /// Factors of the permanent load, with the weight of the walls, and of the variable one.
    pub gravity: [Real; 2],
    /// One for each story.
    pub lateral: Vec<Lateral>,
}

/// Wall in one case. Forces go from its start to its end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WallState {
    /// Shear without the turn of the floor, N.
    pub direct: Real,
    /// Shear from that turn, N.
    pub torsion: Real,
    /// Shear that is compared, N.
    pub shear: Real,
    /// Moment at its base, N·m.
    pub moment: Real,
    /// Moment that the walls above leave at its top, N·m.
    pub moment_above: Real,
    /// Compression at its top, N.
    pub compression: Real,
    /// Factored weight, N.
    pub weight: Real,
}

/// Story in one case.
#[derive(Clone, Debug, PartialEq)]
pub struct StoryState {
    /// Load of its floor and of those above, N.
    pub force: [Real; 2],
    /// What a rigid floor does. Its walls have all the torsion and no moment from above.
    pub floor: Option<RigidStory>,
    /// Its walls.
    pub walls: Vec<WallState>,
}

/// Pier of a wall compared with its modes.
#[derive(Clone, Debug, PartialEq)]
pub struct PierState {
    /// Shear, N.
    pub shear: Real,
    /// Compression at its base and at its top, N; negative lifts it.
    pub compression: [Real; 2],
    /// Moment at its base and at its top, N·m, positive when each bends it as a fixed end does.
    pub moments: [Real; 2],
    /// What it resists with that ratio of moment to shear.
    pub strengths: Strengths,
    /// Mode that governs.
    pub mode: Mode,
    /// Shear over the strength of that mode; infinite when nothing resists.
    pub utilization: Real,
}

/// What a pier takes of the gravity of its wall.
#[derive(Clone, Copy)]
struct Part {
    /// Of the load on the wall.
    load: Real,
    /// Of the weight of the wall: what is above the pier, and its own.
    weights: [Real; 2],
}

/// Wall ready to be loaded.
#[derive(Clone)]
struct Ready {
    /// Unit vector from its start to its end.
    along: [Real; 2],
    middle: [Real; 2],
    stiffness: Real,
    /// N.
    weight: Real,
    joined: Joined,
    parts: Vec<Part>,
}

/// Building whose walls already have their stiffness.
#[derive(Clone)]
pub struct Prepared<'a, 'b> {
    building: &'b Building<'a>,
    stories: Vec<Vec<Ready>>,
}

fn within(place: String) -> impl Fn(EngineError) -> EngineError {
    move |mut error| {
        error.message = format!("{place}: {}", error.message);
        error
    }
}

impl Wall<'_> {
    fn ready(&self, height: Real) -> EResult<Ready> {
        let [dx, dy] = [0, 1].map(|i| self.end[i] - self.start[i]);
        let length = positive(math::hypot(dx, dy), "distance from start to end (m)")?;
        let thickness = positive(self.thickness, "wall thickness (m)")?;
        for load in self.loads {
            finite(load, "load of the floor (N)")?;
        }
        let unit = super::magnitude(self.material.unit_weight, "unit weight (N/m³)")?;
        let elastic = || {
            self.material.elastic.ok_or_else(|| {
                invalid("Its masonry needs the moduli, because its stiffness comes from them.")
            })
        };
        let (joined, parts, net) = if self.openings.is_empty() {
            let own = match self.stiffness {
                Some(given) => given,
                None => {
                    let whole = stiffness::Wall::rectangle(height, length, thickness)?;
                    whole.stiffness(&elastic()?, false)?
                }
            };
            let pier = |shear, moments| PierShare {
                center: length / 2.0,
                length,
                between: [0.0, height],
                shear,
                compression: 0.0,
                moments,
            };
            let joined = Joined {
                stiffness: own,
                piers: vec![pier(1.0, [height, 0.0])],
                tipped: vec![pier(0.0, [1.0, -1.0])],
            };
            let part = Part {
                load: 1.0,
                weights: [0.0, 1.0],
            };
            (joined, vec![part], length * height)
        } else {
            let open = Perforated {
                length,
                height,
                thickness,
                openings: self.openings.clone(),
            };
            let joined = open.joined(&elastic()?)?;
            let holes = self.openings.iter();
            let holes: Real = holes.map(|h| (h.to - h.from) * (h.head - h.sill)).sum();
            let net = length * height - holes;
            let carried = open.carried()?;
            let part = |(pier, carried): (&PierShare, Carried)| {
                let own = pier.length * (pier.between[1] - pier.between[0]);
                Part {
                    load: carried.share,
                    weights: [carried.above / net, own / net],
                }
            };
            let parts = joined.piers.iter().zip(carried).map(part).collect();
            (joined, parts, net)
        };
        for (i, (pier, _)) in self.strengthening.iter().enumerate() {
            if *pier >= parts.len() || self.strengthening[..i].iter().any(|s| s.0 == *pier) {
                return Err(invalid(format!(
                    "Its reinforcement names pier {pier}, and it has {}, from 0, once each.",
                    parts.len()
                )));
            }
        }
        Ok(Ready {
            along: [dx / length, dy / length],
            middle: [0, 1].map(|i| (self.start[i] + self.end[i]) / 2.0),
            stiffness: match self.stiffness {
                Some(given) => positive(given, "wall stiffness (N/m)")?,
                None => joined.stiffness,
            },
            joined,
            weight: unit * thickness * net,
            parts,
        })
    }
}

impl<'a> Building<'a> {
    /// Finds the stiffness of every wall and how its piers share the load.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, a wall that rests on nothing, or
    /// one that does not follow the direction of the one above it.
    pub fn prepare(&self) -> EResult<Prepared<'a, '_>> {
        if self.stories.is_empty() {
            return Err(invalid("A building needs at least one story."));
        }
        let mut stories: Vec<Vec<Ready>> = Vec::with_capacity(self.stories.len());
        for (i, story) in self.stories.iter().enumerate() {
            let place = |name: &str| within(format!("story {i}, wall {name}"));
            positive(story.height, "story height (m)").map_err(within(format!("story {i}")))?;
            positive(story.area, "floor area (m²)").map_err(within(format!("story {i}")))?;
            let ready = story.walls.iter().map(|wall| {
                let ready = wall.ready(story.height).map_err(place(wall.name))?;
                let [x, y] = ready.along;
                if self.diaphragm == Diaphragm::Flexible && x.abs().min(y.abs()) > ALIGNED {
                    let text = "A flexible floor takes walls along x or along y only.";
                    return Err(place(wall.name)(invalid(text)));
                }
                Ok(ready)
            });
            stories.push(ready.collect::<EResult<_>>()?);
        }
        for (i, story) in self.stories.iter().enumerate() {
            let above = self.stories.get(i + 1).map_or(&[][..], |s| &s.walls);
            let mut held = vec![false; above.len()];
            for (wall, ready) in story.walls.iter().zip(&stories[i]) {
                let place = within(format!("story {i}, wall {}", wall.name));
                for &index in &wall.carries {
                    let Some(held) = held.get_mut(index) else {
                        let text = "It carries a wall that the story above does not have.";
                        return Err(place(invalid(text)));
                    };
                    let name = above[index].name;
                    if *held || above[index].transferred {
                        return Err(place(invalid(format!(
                            "Wall {name} above already rests on something else."
                        ))));
                    }
                    let [a, b] = [ready.along, stories[i + 1][index].along];
                    if (a[0] * b[1] - a[1] * b[0]).abs() > ALIGNED {
                        return Err(place(invalid(format!(
                            "Wall {name} above goes in another direction, so it cannot pass its moment."
                        ))));
                    }
                    *held = true;
                }
            }
            for (wall, held) in above.iter().zip(held) {
                if !held && !wall.transferred {
                    return Err(within(format!("story {}, wall {}", i + 1, wall.name))(
                        invalid("No wall below carries it. Name it in one, or say that something else takes it down."),
                    ));
                }
            }
        }
        Ok(Prepared {
            building: self,
            stories,
        })
    }
}

impl Prepared<'_, '_> {
    /// Stiffness of a wall, N/m.
    pub fn stiffness(&self, story: usize, wall: usize) -> Real {
        self.stories[story][wall].stiffness
    }

    /// Length, m, and lower and upper heights, m, of each pier of a wall.
    pub fn piers(&self, story: usize, wall: usize) -> Vec<(Real, [Real; 2])> {
        let piers = self.stories[story][wall].joined.piers.iter();
        piers.map(|pier| (pier.length, pier.between)).collect()
    }

    /// Area of the piers of a story over that of its floor, in x and in y, as
    /// [`floors::wall_density`].
    ///
    /// # Errors
    /// Those of [`floors::wall_density`].
    pub fn density(&self, story: usize) -> EResult<[Real; 2]> {
        let input = &self.building.stories[story];
        let walls = input.walls.iter().zip(&self.stories[story]);
        let areas = walls.map(|(wall, ready)| {
            let length: Real = ready.joined.piers.iter().map(|pier| pier.length).sum();
            let angle = math::atan2(ready.along[1], ready.along[0]);
            (angle, length * wall.thickness)
        });
        floors::wall_density(&areas.collect::<Vec<_>>(), input.area)
    }

    /// Forces of every wall in one case, by story.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, or walls that do not hold the
    /// building.
    pub fn forces(&self, case: &LoadCase) -> EResult<Vec<StoryState>> {
        let count = self.stories.len();
        if case.lateral.len() != count {
            return Err(invalid(format!(
                "It needs one lateral load for each of the {count} stories, from the lowest up."
            )));
        }
        for factor in case.gravity {
            finite(factor, "factor of gravity")?;
        }
        let (mut states, turned) = match self.building.diaphragm {
            Diaphragm::Rigid => self.rigid(case)?,
            Diaphragm::Flexible => (self.flexible(case)?, vec![]),
        };
        for i in (0..count).rev() {
            let story = &self.building.stories[i];
            let (below, above) = states.split_at_mut(i + 1);
            let above = above.first();
            for ((wall, ready), state) in
                story.walls.iter().zip(&self.stories[i]).zip(&mut below[i])
            {
                let whole = state.direct + state.torsion;
                state.shear = if self.building.torsion_helps || whole.abs() > state.direct.abs() {
                    whole
                } else {
                    state.direct
                };
                state.compression =
                    case.gravity[0] * wall.loads[0] + case.gravity[1] * wall.loads[1];
                state.weight = case.gravity[0] * ready.weight;
                for &index in &wall.carries {
                    // `prepare` found them all.
                    let Some(upper) = above.and_then(|walls| walls.get(index)) else {
                        continue;
                    };
                    let along = self.stories[i + 1][index].along;
                    let same = along[0] * ready.along[0] + along[1] * ready.along[1];
                    state.compression += upper.compression + upper.weight;
                    state.moment_above += upper.moment * same.signum();
                }
                state.moment = state.shear * story.height + state.moment_above;
            }
        }
        let mut turned = turned.into_iter();
        let states = states.into_iter().enumerate();
        let state = |(i, walls): (usize, Vec<WallState>)| {
            let above = case.lateral[i..].iter();
            StoryState {
                force: above.fold([0.0; 2], |sum, load| {
                    [sum[0] + load.force[0], sum[1] + load.force[1]]
                }),
                floor: turned.next(),
                walls,
            }
        };
        Ok(states.map(state).collect())
    }

    fn rigid(&self, case: &LoadCase) -> EResult<(Vec<Vec<WallState>>, Vec<RigidStory>)> {
        let stories = self.building.stories.iter().zip(&self.stories);
        let floors: Vec<Floor> = stories
            .zip(&case.lateral)
            .map(|((story, walls), load)| Floor {
                height: story.height,
                walls: walls
                    .iter()
                    .map(|wall| floors::Wall {
                        center: wall.middle,
                        angle: math::atan2(wall.along[1], wall.along[0]),
                        stiffness: wall.stiffness,
                        carries: None,
                    })
                    .collect(),
                force: load.force,
                at: load.at,
                torque: load.torque,
            })
            .collect();
        let shared = floors::rigid(&floors)?;
        let state = |force: &floors::WallForce| WallState {
            direct: force.direct,
            torsion: force.torsion,
            ..WallState::default()
        };
        let states = shared
            .iter()
            .map(|story| story.walls.iter().map(state).collect());
        Ok((states.collect(), shared))
    }

    fn flexible(&self, case: &LoadCase) -> EResult<Vec<Vec<WallState>>> {
        if case.lateral.iter().any(|load| load.torque != 0.0) {
            return Err(invalid(
                "A flexible floor does not resist a torque: move the place of its force instead.",
            ));
        }
        let mut states: Vec<Vec<WallState>> = self
            .stories
            .iter()
            .map(|walls| vec![WallState::default(); walls.len()])
            .collect();
        for axis in 0..2 {
            if case.lateral.iter().all(|load| load.force[axis] == 0.0) {
                continue;
            }
            let across = 1 - axis;
            // Of each story, the lines and the walls of each one.
            let mut lines: Vec<Vec<Vec<usize>>> = Vec::with_capacity(self.stories.len());
            let mut stories = Vec::with_capacity(self.stories.len());
            for (i, (walls, load)) in self.stories.iter().zip(&case.lateral).enumerate() {
                let place = |i: usize| walls[i].middle[across];
                let mut order: Vec<usize> = (0..walls.len())
                    .filter(|&i| walls[i].along[axis].abs() > 0.5)
                    .collect();
                order.sort_by(|&a, &b| place(a).total_cmp(&place(b)));
                let mut found: Vec<Vec<usize>> = Vec::new();
                for wall in order {
                    match found.last_mut() {
                        Some(line) if place(wall) - place(line[0]) <= TOGETHER => line.push(wall),
                        _ => found.push(vec![wall]),
                    }
                }
                let story = &self.building.stories[i];
                let loads = spread(story, load, axis).map_err(within(format!("story {i}")))?;
                stories.push(FlexibleFloor {
                    height: story.height,
                    lines: found
                        .iter()
                        .map(|line| Line {
                            at: place(line[0]),
                            walls: line.iter().map(|&w| (walls[w].stiffness, None)).collect(),
                        })
                        .collect(),
                    loads,
                });
                lines.push(found);
            }
            let shared = floors::flexible(&stories)
                .map_err(within(format!("load along {}", ["x", "y"][axis])))?;
            for (i, (lines, forces)) in lines.iter().zip(&shared).enumerate() {
                for (line, forces) in lines.iter().zip(forces) {
                    for (&wall, [shear, _]) in line.iter().zip(&forces.walls) {
                        let along = self.stories[i][wall].along[axis];
                        states[i][wall].direct = shear * along.signum();
                    }
                }
            }
        }
        Ok(states)
    }

    /// Compares each pier of a wall with its modes of failure. The load is taken in both
    /// directions along the wall, and each pier gives the one that is worse for it.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn compare(&self, story: usize, wall: usize, state: &WallState) -> EResult<Vec<PierState>> {
        let input = &self.building.stories[story].walls[wall];
        let ready = &self.stories[story][wall];
        let toward = |sign: Real| -> EResult<Vec<PierState>> {
            let (shear, moment) = (sign * state.shear, sign * state.moment_above);
            let piers = ready.joined.under(shear, moment);
            let piers = piers.iter().zip(&ready.parts).enumerate();
            piers
                .map(|(i, (pier, part))| {
                    let added = input.strengthening.iter().find(|s| s.0 == i);
                    part.compare(input, state, pier, added.map(|s| &s.1))
                })
                .collect()
        };
        let both = || {
            let first = toward(1.0)?;
            if input.openings.is_empty() {
                return Ok(first); // It is the same both ways.
            }
            let pairs = first.into_iter().zip(toward(-1.0)?);
            let worse = pairs.map(|(a, b)| if b.utilization > a.utilization { b } else { a });
            Ok(worse.collect())
        };
        let place = within(format!("story {story}, wall {}", input.name));
        both().map_err(place)
    }
}

/// Load of a flexible floor along an axis: in a line over its extent, with its resultant in
/// place.
fn spread(story: &Story<'_>, load: &Lateral, axis: usize) -> EResult<Vec<FloorLoad>> {
    let force = finite(load.force[axis], "lateral load (N)")?;
    if force == 0.0 {
        return Ok(vec![]);
    }
    let across = 1 - axis;
    let Some(corners) = story.extent else {
        return Err(invalid(
            "A flexible floor needs the extent over which its load spreads.",
        ));
    };
    let [from, to] = [Real::min, Real::max].map(|f| f(corners[0][across], corners[1][across]));
    let width = positive(to - from, "extent of the floor (m)")?;
    let off = finite(load.at[across], "place of the load (m)")? - (from + to) / 2.0;
    if off.abs() > width / 6.0 * (1.0 + 1e-9) {
        return Err(invalid(
            "The resultant of a load that spreads over the floor is in its middle third: check `at` and the extent.",
        ));
    }
    let (mean, change) = (force / width, 6.0 * off / width);
    Ok(vec![FloorLoad::Spread {
        between: [from, to],
        values: [mean * (1.0 - change), mean * (1.0 + change)],
    }])
}

impl Part {
    fn compare(
        &self,
        wall: &Wall<'_>,
        state: &WallState,
        pier: &PierShare,
        added: Option<&Strengthening<'_>>,
    ) -> EResult<PierState> {
        let PierShare { shear, moments, .. } = *pier;
        let height = pier.between[1] - pier.between[0];
        let [above, own] = self.weights.map(|part| part * state.weight);
        let top = self.load * state.compression + above + pier.compression;
        let axial = Axial { top, weight: own };
        let bending = moments[0].abs().max(moments[1].abs());
        let demand = shear.abs().max(NO_SHEAR * bending / height);
        let span = if demand > 0.0 {
            moments[0] / demand * if shear < 0.0 { -1.0 } else { 1.0 }
        } else {
            height
        };
        let material = &wall.material;
        let masonry = Masonry {
            joint: material.joint,
            tension: material.tension,
            shape_factor: match material.shape_factor {
                Some(given) => given,
                None => shape_factor(height / pier.length)?,
            },
            crushing: material.crushing,
        };
        let alone = Pier {
            length: pier.length,
            thickness: wall.thickness,
            height,
            ends: Ends::Span(span),
        };
        let strengths = alone.strengths(&axial, &masonry, material.factors, added)?;
        let (mode, strength) = strengths.governing();
        // Too much compression leaves no bending strength, even without shear.
        let none = |of| {
            strengths
                .modes
                .iter()
                .any(|(mode, s)| *mode == of && *s <= 0.0)
        };
        let crushed = if top + own <= 0.0 {
            None
        } else if none(Mode::Flexure) {
            Some(Mode::Flexure)
        } else {
            (none(Mode::ToeCrushing) && !none(Mode::Rocking)).then_some(Mode::ToeCrushing)
        };
        let (mode, utilization) = match crushed {
            Some(mode) => (mode, Real::INFINITY),
            None if demand == 0.0 => (mode, 0.0),
            None if strength <= 0.0 => (mode, Real::INFINITY),
            None => (mode, demand / strength),
        };
        Ok(PierState {
            shear,
            compression: [top + own, top],
            moments,
            strengths,
            mode,
            utilization,
        })
    }
}
