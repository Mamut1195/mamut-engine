//! Forces of each pile under a rigid cap with six degrees of freedom.
//!
//! The stiffness method (Hrennikoff, Aschenbrenner, Saul; USACE EM 1110-2-2906, 4-5): the cap
//! moves as a rigid body, each pile answers with the stiffness of its head, and the forces of all
//! of them balance the load. Piles can be vertical or battered, and all different.
//!
//! # Axes
//!
//! Global `x` and `y` are horizontal and `z` points up, so a load that presses is negative in `z`.
//! Moments follow the right-hand rule about the origin. A pile has three axes at its head: `3` runs
//! down along the pile, `1` lies in the vertical plane of its batter, toward the azimuth, and
//! `2 = 3 × 1`. For a vertical pile `1` is the horizontal direction of its azimuth.
//!
//! The forces of a pile are given in two bending planes, `1` and `2`, with the signs of
//! [`bending`](super::bending): the displacement and shear of its head along the axis, and the
//! slope and moment that go with them. They can go straight into a [`super::bending::Head`].
//!
//! # Stiffness and interaction
//!
//! The caller gives the stiffness of each head, from a load test or from
//! [`axial`](super::axial) and [`bending`](super::bending), already lowered for the effect of the
//! other piles: this module has no interaction between them. Without lateral stiffness, only the
//! axial forces hold the cap, and with vertical piles that is not enough for a lateral load.
//! Curves are nonlinear, so [`Group::iterate`] asks for the stiffness again as the heads move, until
//! the forces of the curves balance the load. If no movement gives them, nothing holds it.
//!
//! ```
//! use engine_geo::pile::group::*;
//! let stiffness = HeadStiffness {
//!     axial: 200e6,
//!     lateral: [LateralStiffness { displacement: 10e6, coupling: 0.0, rotation: 0.0 }; 2],
//!     torsion: 0.0,
//! };
//! let piles = [[1.0, 0.8], [-1.0, 0.8], [-1.0, -0.8], [1.0, -0.8]]
//!     .map(|[x, y]| Pile::vertical([x, y, 0.0], stiffness, Tension::Same))
//!     .to_vec();
//! let load = Load { force: [0.0, 0.0, -2000e3], moment: [0.0, 400e3, 0.0] };
//! let result = Group::new(piles)?.solve(load)?;
//! // V/n + M·x/Σx²: a positive moment about y presses the piles at +x.
//! assert!((result.piles[0].axial - (500e3 + 400e3 / 4.0)).abs() < 1.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use super::check::{finite, invalid, non_negative, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};
use engine_linalg::{DMat, LinAlgBackend, ReferenceBackend, SymMatrix};

type Vector = [Real; 3];
type Six = [Real; 6];

/// Movement, m, that no cap in equilibrium reaches.
const FAR: Real = 1e4;
/// Rounds without less out of balance before the load is taken for one that nothing holds.
const MOST_STALE: usize = 25;

/// Stiffness of the head of a pile in one bending plane. With `y` its displacement and `y'` its
/// slope, `V = displacement·y + coupling·y'` and `M = coupling·y + rotation·y'`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LateralStiffness {
    /// Force per displacement, N/m.
    pub displacement: Real,
    /// Force per slope, N/rad, the same as moment per displacement, N.
    pub coupling: Real,
    /// Moment per slope, N·m/rad.
    pub rotation: Real,
}

impl LateralStiffness {
    /// Long pile on a uniform linear ground of `ground` N/m²: with `β = (k/4EI)^¼`, the closed
    /// form `4EIβ³`, `2EIβ²`, `2EIβ`.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for values that are not positive.
    pub fn long_pile(stiffness: Real, ground: Real) -> EResult<Self> {
        let beta = 1.0 / super::bending::characteristic_length(stiffness, ground)?;
        let rotation = 2.0 * stiffness * beta;
        Ok(Self {
            displacement: 2.0 * rotation * beta * beta,
            coupling: rotation * beta,
            rotation,
        })
    }

    /// The same pile with a head that turns freely in the cap.
    ///
    /// # Errors
    /// `ENG-E-0010` when the rotation has no stiffness but the coupling does.
    pub fn pinned(self) -> EResult<Self> {
        self.check()?;
        let released = if self.rotation == 0.0 {
            0.0
        } else {
            self.coupling * self.coupling / self.rotation
        };
        Ok(Self {
            displacement: self.displacement - released,
            coupling: 0.0,
            rotation: 0.0,
        })
    }

    fn check(&self) -> EResult<()> {
        non_negative(self.displacement, "lateral stiffness of a head (N/m)")?;
        non_negative(self.rotation, "rotational stiffness of a head (N·m/rad)")?;
        finite(self.coupling, "coupling stiffness of a head (N)")?;
        let most = self.displacement * self.rotation;
        if self.coupling * self.coupling > most * (1.0 + 1e-9) {
            return Err(invalid(
                "the coupling stiffness of a head is too large: its square cannot exceed the product of the other two.",
            ));
        }
        Ok(())
    }

    fn forces(&self, displacement: Real, slope: Real) -> [Real; 2] {
        [
            self.displacement * displacement + self.coupling * slope,
            self.coupling * displacement + self.rotation * slope,
        ]
    }
}

/// Stiffness of the head of a pile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadStiffness {
    /// Along the pile, in compression, N/m.
    pub axial: Real,
    /// In the bending planes 1 and 2.
    pub lateral: [LateralStiffness; 2],
    /// Around the pile, N·m/rad.
    pub torsion: Real,
}

/// Head of a pile on its curves, at a movement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadResponse {
    /// Gives, times the movement, the force of the curves.
    pub secant: HeadStiffness,
    /// How that force changes with a little more movement.
    pub tangent: HeadStiffness,
}

/// What a pile does when the cap pulls it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tension {
    /// It pulls with the same stiffness as it pushes.
    Same,
    /// It pulls with this other axial stiffness, N/m; zero for a pile that only pushes and yet
    /// stays in place sideways. There is a single solution.
    Stiffness(Real),
    /// The cap comes off it, and it takes no force at all. The forces jump when it happens, so a
    /// load may have several solutions, or none; this looks for one from all the piles in contact,
    /// and in rare cases it may miss it, with an error.
    Separates,
}

/// Pile under the cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pile {
    /// Head, m.
    pub head: Vector,
    /// Angle of the pile with the vertical, rad, from 0 to below π/2.
    pub batter: Real,
    /// Direction toward which the toe leans, from `x` toward `y`, rad. For a vertical pile, that
    /// of its axis 1.
    pub azimuth: Real,
    /// Stiffness of its head.
    pub stiffness: HeadStiffness,
    /// Behaviour in tension.
    pub tension: Tension,
}

/// Forces on the cap about the origin, N and N·m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    /// Along x, y, and z.
    pub force: Vector,
    /// About x, y, and z.
    pub moment: Vector,
}

/// Movement and forces of the head of a pile in one bending plane, with the signs of
/// [`bending`](super::bending).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    /// Displacement along the axis, m.
    pub displacement: Real,
    /// Slope, rad.
    pub slope: Real,
    /// Force of the cap on the pile, N.
    pub shear: Real,
    /// Moment of the cap on the pile, N·m.
    pub moment: Real,
}

/// Result of a pile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PileForces {
    /// Axial force, N, positive in compression.
    pub axial: Real,
    /// Movement of the head along the pile, m, positive downward.
    pub settlement: Real,
    /// Bending planes 1 and 2.
    pub planes: [Plane; 2],
    /// Moment of the cap on the pile about axis 3, N·m.
    pub torsion: Real,
    /// Force of the pile on the cap, N, and its moment about the head of the pile, N·m, in global
    /// axes.
    pub on_cap: Load,
    /// Whether the cap came off it.
    pub separated: bool,
}

/// Cap in equilibrium.
#[derive(Clone, Debug, PartialEq)]
pub struct Equilibrium {
    /// Displacement of the cap at the origin, m.
    pub displacement: Vector,
    /// Rotation of the cap, rad.
    pub rotation: Vector,
    /// Piles, in their order.
    pub piles: Vec<PileForces>,
    /// Systems solved.
    pub iterations: usize,
}

/// Piles under a rigid cap.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    piles: Vec<Pile>,
}

fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot6(a: &Six, b: &Six) -> Real {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

impl Pile {
    /// Vertical pile with its axis 1 along `x`.
    #[must_use]
    pub const fn vertical(head: Vector, stiffness: HeadStiffness, tension: Tension) -> Self {
        Self {
            head,
            batter: 0.0,
            azimuth: 0.0,
            stiffness,
            tension,
        }
    }

    /// Axes 1, 2, and 3 in global coordinates.
    #[must_use]
    pub fn axes(&self) -> [Vector; 3] {
        let (sb, cb) = math::sin_cos(self.batter);
        let (sa, ca) = math::sin_cos(self.azimuth);
        let third = [sb * ca, sb * sa, -cb];
        let first = [cb * ca, cb * sa, sb];
        [first, cross(third, first), third]
    }

    fn check(&self) -> EResult<()> {
        for value in self.head {
            finite(value, "position of a pile (m)")?;
        }
        finite(self.azimuth, "azimuth of a pile (rad)")?;
        non_negative(self.batter, "batter of a pile (rad)")?;
        if self.batter >= std::f64::consts::FRAC_PI_2 {
            return Err(invalid(
                "the batter of a pile must be below π/2; it is its angle with the vertical, in radians.",
            ));
        }
        positive(self.stiffness.axial, "axial stiffness of a head (N/m)")?;
        non_negative(self.stiffness.torsion, "torsional stiffness (N·m/rad)")?;
        for plane in self.stiffness.lateral {
            plane.check()?;
        }
        if let Tension::Stiffness(stiffness) = self.tension {
            non_negative(stiffness, "axial stiffness in tension (N/m)")?;
        }
        Ok(())
    }

    /// Rows that give the settlement, displacement and slope in planes 1 and 2, and twist of the
    /// head from the movement of the cap.
    fn rows(&self) -> [Six; 6] {
        let [e1, e2, e3] = self.axes();
        // e·(U + Θ×r) = e·U + (r×e)·Θ.
        let moves = |e: Vector| {
            let m = cross(self.head, e);
            [e[0], e[1], e[2], m[0], m[1], m[2]]
        };
        let turns = |e: Vector, sign: Real| [0.0, 0.0, 0.0, sign * e[0], sign * e[1], sign * e[2]];
        // A turn about axis 2 moves the points below the head toward axis 1; about axis 1, away
        // from axis 2.
        [
            moves(e3),
            moves(e1),
            turns(e2, 1.0),
            moves(e2),
            turns(e1, -1.0),
            turns(e3, 1.0),
        ]
    }

    /// Stiffness when the head is or not pulled.
    fn current(&self, pulled: bool) -> HeadStiffness {
        let none = LateralStiffness {
            displacement: 0.0,
            coupling: 0.0,
            rotation: 0.0,
        };
        match self.tension {
            Tension::Stiffness(axial) if pulled => HeadStiffness {
                axial,
                ..self.stiffness
            },
            Tension::Separates if pulled => HeadStiffness {
                axial: 0.0,
                lateral: [none; 2],
                torsion: 0.0,
            },
            _ => self.stiffness,
        }
    }

    /// Forces that go with the movements of [`Self::rows`].
    fn forces(&self, moves: &Six, pulled: bool) -> Six {
        let stiffness = self.current(pulled);
        let [v1, m1] = stiffness.lateral[0].forces(moves[1], moves[2]);
        let [v2, m2] = stiffness.lateral[1].forces(moves[3], moves[4]);
        [
            stiffness.axial * moves[0],
            v1,
            m1,
            v2,
            m2,
            stiffness.torsion * moves[5],
        ]
    }

    fn result(&self, cap: &Six, pulled: bool) -> PileForces {
        let rows = self.rows();
        let moves = rows.map(|row| dot6(&row, cap));
        let f = self.forces(&moves, pulled);
        let [e1, e2, e3] = self.axes();
        let plane = |i: usize| Plane {
            displacement: moves[i],
            slope: moves[i + 1],
            shear: f[i],
            moment: f[i + 1],
        };
        PileForces {
            axial: f[0],
            settlement: moves[0],
            planes: [plane(1), plane(3)],
            torsion: f[5],
            on_cap: Load {
                force: [0, 1, 2].map(|i| -(f[0] * e3[i] + f[1] * e1[i] + f[3] * e2[i])),
                moment: [0, 1, 2].map(|i| -(f[2] * e2[i] - f[4] * e1[i] + f[5] * e3[i])),
            },
            separated: pulled && self.tension == Tension::Separates,
        }
    }
}

impl Group {
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for no piles, an axial stiffness
    /// that is not positive, other negative stiffnesses, or a batter outside `[0, π/2)`.
    pub fn new(piles: Vec<Pile>) -> EResult<Self> {
        if piles.is_empty() {
            return Err(invalid("the group has no piles."));
        }
        for pile in &piles {
            pile.check()?;
        }
        Ok(Self { piles })
    }

    /// Finds the movement of the cap and the forces of the piles under a load about the origin.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` when the piles do not hold the
    /// cap in every direction, with those that work under this load, or when piles that separate
    /// find no equilibrium.
    pub fn solve(&self, load: Load) -> EResult<Equilibrium> {
        let target = target(load)?;
        let rows: Vec<[Six; 6]> = self.piles.iter().map(Pile::rows).collect();
        if self.piles.iter().any(|p| p.tension == Tension::Separates) {
            // Letting go of the pile that pulls most, one at a time, finds some that the other
            // way does not.
            return self.separating(&rows, |state| {
                Ok((self.clone(), self.linear(&rows, state, &target)?))
            });
        }
        let mut cap = [0.0; 6];
        let mut state = vec![false; self.piles.len()];
        for iterations in 1..=1000 {
            let next = self.linear(&rows, &state, &target)?;
            let (found, _) = self.pulled(&rows, &next);
            if found == state {
                return Ok(self.result(&next, &found, iterations));
            }
            // The energy is convex: stop along the way where it is least.
            let way: Six = std::array::from_fn(|i| next[i] - cap[i]);
            let along = |part: Real| -> Six { std::array::from_fn(|i| cap[i] + part * way[i]) };
            let work = |part: Real| {
                let moved = along(part);
                let mut left = dot6(&target, &way);
                let (pulled, _) = self.pulled(&rows, &moved);
                for ((pile, rows), pulled) in self.piles.iter().zip(&rows).zip(pulled) {
                    let forces = pile.forces(&rows.map(|row| dot6(&row, &moved)), pulled);
                    left -= dot6(&forces, &rows.map(|row| dot6(&row, &way)));
                }
                left
            };
            let (mut low, mut high) = (0.0, 1.0);
            if work(1.0) >= 0.0 {
                low = 1.0;
            } else {
                for _ in 0..100 {
                    let middle = 0.5 * (low + high);
                    if work(middle) >= 0.0 {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
            }
            cap = along(low);
            (state, _) = self.pulled(&rows, &cap);
        }
        Err(invalid(
            "the group did not reach equilibrium; check the stiffness of its piles.",
        ))
    }

    /// Which piles are pulled in a movement of the cap, and the settlement of each one. A pile
    /// without force does not come off by rounding alone.
    fn pulled(&self, rows: &[[Six; 6]], cap: &Six) -> (Vec<bool>, Vec<Real>) {
        let settlements: Vec<Real> = rows.iter().map(|rows| dot6(&rows[0], cap)).collect();
        let largest = settlements.iter().fold(0.0, |m: Real, s| m.max(s.abs()));
        let pulled = self
            .piles
            .iter()
            .zip(&settlements)
            .map(|(pile, &s)| pile.tension != Tension::Same && s < -1e-12 * largest)
            .collect();
        (pulled, settlements)
    }

    /// Looks for the piles that come off. `solve` gives the movement of the cap with each pile off or
    /// not, and the group with the stiffness of its piles there.
    fn separating(
        &self,
        rows: &[[Six; 6]],
        mut solve: impl FnMut(&[bool]) -> EResult<(Self, Six)>,
    ) -> EResult<Equilibrium> {
        let start = solve(&vec![false; self.piles.len()])?;
        self.letting_go(rows, start.clone(), false, &mut solve)
            .or_else(|error| {
                let found = self.letting_go(rows, start, true, &mut solve);
                found.map_err(|_| error)
            })
    }

    /// From `start`, with all the piles in contact. It changes at once all the ones that contradict their state,
    /// or only the one that does so most.
    fn letting_go(
        &self,
        rows: &[[Six; 6]],
        start: (Self, Six),
        one: bool,
        solve: &mut impl FnMut(&[bool]) -> EResult<(Self, Six)>,
    ) -> EResult<Equilibrium> {
        let mut state = vec![false; self.piles.len()];
        let mut seen: Vec<Vec<bool>> = Vec::new();
        let (mut group, mut next) = start;
        loop {
            let (mut found, settlements) = self.pulled(rows, &next);
            if found == state {
                return Ok(group.result(&next, &found, seen.len() + 1));
            }
            if one {
                let mut worst: Option<usize> = None;
                for i in (0..state.len()).filter(|&i| found[i] != state[i]) {
                    if worst.is_none_or(|w| settlements[i].abs() > settlements[w].abs()) {
                        worst = Some(i);
                    }
                }
                found.clone_from(&state);
                if let Some(worst) = worst {
                    found[worst] = !found[worst];
                }
            }
            seen.push(state);
            if seen.contains(&found) {
                let names: Vec<String> = (0..found.len())
                    .filter(|&i| seen.iter().any(|s| s[i] != found[i]))
                    .map(|i| i.to_string())
                    .collect();
                return Err(invalid(format!(
                    "no equilibrium found with piles that separate: piles {} come off and back in turn. Give them a tension stiffness, or lower the load.",
                    names.join(", ")
                )));
            }
            state = found;
            (group, next) = solve(&state)?;
        }
    }

    fn result(&self, cap: &Six, pulled: &[bool], iterations: usize) -> Equilibrium {
        Equilibrium {
            displacement: [cap[0], cap[1], cap[2]],
            rotation: [cap[3], cap[4], cap[5]],
            piles: self
                .piles
                .iter()
                .zip(pulled)
                .map(|(pile, &pulled)| pile.result(cap, pulled))
                .collect(),
            iterations,
        }
    }

    /// Movement of the cap with each pile pulled or not.
    fn linear(&self, rows: &[[Six; 6]], pulled: &[bool], load: &Six) -> EResult<Six> {
        let mut matrix = [[0.0; 6]; 6];
        for ((pile, rows), &pulled) in self.piles.iter().zip(rows).zip(pulled) {
            for j in 0..6 {
                // Forces of the pile for a unit movement of the cap.
                let forces = pile.forces(&rows.map(|row| row[j]), pulled);
                for (row, force) in rows.iter().zip(forces) {
                    for (line, r) in matrix.iter_mut().zip(row) {
                        line[j] += r * force;
                    }
                }
            }
        }
        let mut values = Vec::with_capacity(36);
        for (i, row) in matrix.iter().enumerate() {
            for (value, across) in row.iter().zip(&matrix) {
                values.push(finite(0.5 * (value + across[i]), "stiffness of the group")?);
            }
        }
        let loose = || {
            invalid(
                "the piles that work do not hold the cap in every direction. Give them lateral or rotational stiffness, batter some, or lower a load that lifts the cap.",
            )
        };
        let factor = ReferenceBackend
            .factorize(&SymMatrix::new(DMat::new(6, 6, values)?)?)
            .map_err(|_| loose())?;
        let info = factor.info();
        if info.inertia != Some((6, 0, 0)) || info.min_pivot_ratio.is_some_and(|r| r < 1e-13) {
            return Err(loose());
        }
        let solution = factor.solve(&DMat::new(6, 1, load.to_vec())?)?;
        let mut cap = [0.0; 6];
        for (cap, value) in cap.iter_mut().zip(solution.values()) {
            *cap = finite(*value, "movement of the cap")?;
        }
        Ok(cap)
    }

    /// Equilibrium of piles on curves: `update` gives the response of each one, in their order, at a
    /// movement of its head. Of the forces that it receives, only the movements count.
    ///
    /// The movement of the cap is right when the forces of the curves balance the load to within
    /// `tolerance` times the largest force, and moment. It is not enough that they stop changing:
    /// under a load in the middle they are the same with any stiffness. It looks for it by Newton's
    /// method, with the secant stiffness where the tangent one does not hold the cap. With curves
    /// that only grow there is one solution at most; with others there may be several, and it gives one of them.
    ///
    /// # Errors
    /// Those of [`Self::solve`] and `update`. `ENG-E-0010` when the piles move without end, because
    /// their curves do not reach the load, or when it does not settle in `most` rounds.
    pub fn iterate(
        &self,
        load: Load,
        tolerance: Real,
        most: usize,
        mut update: impl FnMut(usize, &PileForces) -> EResult<HeadResponse>,
    ) -> EResult<Equilibrium> {
        positive(tolerance, "tolerance")?;
        let target = target(load)?;
        let rows: Vec<[Six; 6]> = self.piles.iter().map(Pile::rows).collect();
        let mut solve = |state: Option<&[bool]>| {
            let solving = Solving {
                group: self,
                rows: &rows,
                target: &target,
                state,
            };
            solving.run(tolerance, most, &mut update)
        };
        if self.piles.iter().any(|p| p.tension == Tension::Separates) {
            return self.separating(&rows, |state| {
                solve(Some(state)).map(|(group, cap, _)| (group, cap))
            });
        }
        let (group, cap, iterations) = solve(None)?;
        let (pulled, _) = self.pulled(&rows, &cap);
        Ok(group.result(&cap, &pulled, iterations))
    }

    /// Piles.
    #[must_use]
    pub fn piles(&self) -> &[Pile] {
        &self.piles
    }
}

fn endless() -> EngineError {
    invalid(
        "the ground does not hold this load: the piles move without end. Lower it, or add piles.",
    )
}

/// Forces and moments in one list.
fn target(load: Load) -> EResult<Six> {
    let mut target = [0.0; 6];
    for i in 0..3 {
        target[i] = finite(load.force[i], "force on the cap (N)")?;
        target[i + 3] = finite(load.moment[i], "moment on the cap (N·m)")?;
    }
    Ok(target)
}

/// Search of [`Group::iterate`], with the piles that `state` says off the cap.
struct Solving<'a> {
    group: &'a Group,
    rows: &'a [[Six; 6]],
    target: &'a Six,
    state: Option<&'a [bool]>,
}

/// The piles on their curves at a movement of the cap.
struct Moved {
    cap: Six,
    secant: Group,
    tangent: Group,
    pulled: Vec<bool>,
    /// What the piles do not balance.
    left: Six,
    /// Largest force and moment.
    size: [Real; 2],
}

impl Solving<'_> {
    fn at(
        &self,
        cap: Six,
        update: &mut impl FnMut(usize, &PileForces) -> EResult<HeadResponse>,
    ) -> EResult<Moved> {
        let pulled = match self.state {
            Some(state) => state.to_vec(),
            None => self.group.pulled(self.rows, &cap).0,
        };
        let (mut secant, mut tangent) = (self.group.clone(), self.group.clone());
        let mut left = *self.target;
        let mut size = [0.0; 2];
        for (i, value) in left.iter().enumerate() {
            size[i / 3] = value.abs().max(size[i / 3]);
        }
        for (i, (rows, &pulled)) in self.rows.iter().zip(&pulled).enumerate() {
            let pile = &mut secant.piles[i];
            if !(pulled && pile.tension == Tension::Separates) {
                let found = update(i, &pile.result(&cap, pulled))?;
                pile.stiffness = found.secant;
                pile.check()?;
                tangent.piles[i].stiffness = found.tangent;
            }
            let forces = pile.forces(&rows.map(|row| dot6(&row, &cap)), pulled);
            for (j, left) in left.iter_mut().enumerate() {
                let own: Six = std::array::from_fn(|k| rows[k][j] * forces[k]);
                *left -= own.iter().sum::<Real>();
                size[j / 3] = own.iter().fold(size[j / 3], |m, f| m.max(f.abs()));
            }
        }
        Ok(Moved {
            cap,
            secant,
            tangent,
            pulled,
            left,
            size,
        })
    }

    /// The group with the stiffness of its piles at the end, and the movement that it has with it.
    fn run(
        &self,
        tolerance: Real,
        most: usize,
        update: &mut impl FnMut(usize, &PileForces) -> EResult<HeadResponse>,
    ) -> EResult<(Group, Six, usize)> {
        let mut now = self.at([0.0; 6], update)?;
        let (mut least, mut stale) = (Real::INFINITY, 0);
        for round in 1..=most {
            let settled = |(i, left): (usize, &Real)| left.abs() <= tolerance * now.size[i / 3];
            if now.left.iter().enumerate().all(settled) {
                // The same forces, now in balance to the last digit.
                let cap = now.secant.linear(self.rows, &now.pulled, self.target)?;
                return Ok((now.secant, cap, round));
            }
            let step = now.tangent.linear(self.rows, &now.pulled, &now.left);
            let whole = step.is_ok();
            let step = match step {
                Ok(step) => step,
                Err(_) => now.secant.linear(self.rows, &now.pulled, &now.left)?,
            };
            let reason;
            (now, reason) = self.along(&now, &step, whole, update)?;
            let parts = now.left.iter().enumerate();
            let worst = parts.fold(0.0, |m: Real, (i, left)| {
                m.max(left.abs() / now.size[i / 3])
            });
            stale += 1;
            if worst < 0.9 * least {
                (least, stale) = (worst, 0);
            }
            if stale == MOST_STALE {
                return Err(reason.unwrap_or_else(endless));
            }
        }
        Err(invalid(format!(
            "the stiffness of the piles still changes after {most} rounds; allow more, or lower the load."
        )))
    }

    /// Goes along a step until little work is left in it. A step with the tangent stiffness is not
    /// made longer: it stops before the peak of a curve that bends down. With it goes the reason of
    /// a pile that stops the step because it has no equilibrium at its end.
    fn along(
        &self,
        now: &Moved,
        step: &Six,
        whole: bool,
        update: &mut impl FnMut(usize, &PileForces) -> EResult<HeadResponse>,
    ) -> EResult<(Moved, Option<EngineError>)> {
        let mut to =
            |part: Real| self.at(std::array::from_fn(|i| now.cap[i] + part * step[i]), update);
        let start = dot6(&now.left, step);
        let (mut low, mut high) = (None, 1.0);
        let mut found = to(high);
        while let Ok(next) = &found {
            let work = dot6(&next.left, step);
            if work < 0.0 {
                break;
            }
            if whole || work <= 0.5 * start {
                return found.map(|found| (found, None));
            }
            let heads = self
                .rows
                .iter()
                .flat_map(|rows| [rows[0], rows[1], rows[3]]);
            if heads
                .map(|row| dot6(&row, &next.cap).abs())
                .fold(0.0, Real::max)
                > FAR
            {
                return Err(endless());
            }
            low = Some((high, found));
            high *= 2.0;
            found = to(high);
        }
        // The end is between both.
        for _ in 0..60 {
            if found.is_err() && high < 1e-3 {
                break;
            }
            if let Ok(next) = &found {
                if dot6(&next.left, step).abs() <= 1e-3 * start {
                    return found.map(|found| (found, None));
                }
            }
            let from = low.as_ref().map_or(0.0, |l| l.0);
            let middle = 0.5 * (from + high);
            let next = to(middle);
            match next.as_ref().map(|next| dot6(&next.left, step)) {
                Ok(work) if work > 0.0 => {
                    let near = work <= 0.5 * start || found.is_err();
                    low = Some((middle, next));
                    if near {
                        break;
                    }
                }
                _ => (high, found) = (middle, next),
            }
        }
        match (low, found) {
            (Some((_, low)), found) => low.map(|low| (low, found.err())),
            (None, found) => found.map(|found| (found, None)),
        }
    }
}

/// Moment about the origin of a load whose moment is given about a point, m.
#[must_use]
pub fn at_origin(load: Load, point: Vector) -> Load {
    let arm = cross(point, load.force);
    Load {
        force: load.force,
        moment: std::array::from_fn(|i| load.moment[i] + arm[i]),
    }
}
