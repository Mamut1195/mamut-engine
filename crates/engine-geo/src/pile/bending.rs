//! Pile under lateral load on nonlinear p-y curves.
//!
//! With `z` the depth, `y` the lateral displacement, and `P` a constant axial compression,
//!
//! `(EI·y'')'' + P·y'' + p(y, z) = 0`
//!
//! `M = −EI·y''` and `V = EI·y''' + P·y'`, the horizontal force on the section, as in
//! [`lateral`](super::lateral). At the head `V` is the load applied and `M` the moment applied.
//! A positive moment at the head turns it so that `y'` grows: a force at a height `e` above the
//! ground gives the moment `−H·e`, or model that length as a [`Span`] without ground.
//!
//! The pile is divided into cubic beam elements. The ground acts all along them, integrated with
//! four Gauss points, not at the nodes: the shear has no jumps and the error falls with the fourth
//! power of the size. Along a [`Span`] the resistance goes in a straight line from that of the
//! curve at its top to that at its bottom, at the same displacement. Start a new span at every
//! change of layer, and wherever the curves stop changing evenly with depth.
//!
//! p-y curves never fall, so without axial load there is a single solution. Newton's method looks
//! for it with a search along each step, and with the secant stiffness of the ground where the
//! tangent one is singular. Beyond its table a curve stays at its last value: the ground never
//! gives more than the caller tabulated, and [`Bending::beyond_curves`] tells it happened.
//!
//! The section is elastic. Check the largest moment against its strength, or lower EI for cracked
//! concrete.
use super::check::{finite, invalid, non_negative, positive};
use super::group::LateralStiffness;
use crate::py::PyCurve;
use engine_core::math;
use engine_core::{EResult, Real};

mod buckling;

pub use buckling::Buckling;

const MOST_ELEMENTS: usize = 4096;
const MOST_ITERATIONS: usize = 200;

/// Length of pile between two depths with its ground.
#[derive(Clone, Copy, Debug)]
pub struct Span<'a> {
    /// Length, m.
    pub length: Real,
    /// Elements.
    pub elements: usize,
    /// Bending stiffness EI, N·m².
    pub stiffness: Real,
    /// Ground at the top and at the bottom; `None` above the ground or in a scoured length.
    pub ground: Option<[&'a PyCurve; 2]>,
}

/// Pile with its spans from the head down. The toe is free.
#[derive(Clone, Debug)]
pub struct Pile<'a> {
    spans: Vec<Span<'a>>,
    compression: Real,
    multiplier: Real,
}

/// What is known of the sideways movement of the head.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Push {
    /// Force, N.
    Force(Real),
    /// Displacement, m.
    Displacement(Real),
}

/// What is known of the rotation of the head.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    /// Moment applied, N·m; zero for a free head.
    Moment(Real),
    /// Slope `y'`, rad; zero for a fixed head.
    Slope(Real),
    /// Rotational spring, N·m/rad, that holds the head: it applies the moment `−stiffness·y'`.
    Spring(Real),
}

/// Head of the pile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Head {
    /// Sideways.
    pub push: Push,
    /// Rotation.
    pub turn: Turn,
}

/// State of the pile at a depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Station {
    /// Depth, m.
    pub depth: Real,
    /// Displacement y, m.
    pub displacement: Real,
    /// Slope `y'`, rad.
    pub slope: Real,
    /// Bending moment `−EI·y''`, N·m.
    pub moment: Real,
    /// Horizontal force on the section, N.
    pub shear: Real,
    /// Force of the ground on the pile, N/m; that of the span below at a change of layer.
    pub ground: Real,
}

/// Pile in equilibrium.
#[derive(Clone, Debug, PartialEq)]
pub struct Bending {
    /// One station per node, from the head to the toe.
    pub stations: Vec<Station>,
    /// Steps of Newton's method.
    pub iterations: usize,
    /// Whether the ground went beyond the last point of a curve somewhere.
    pub beyond_curves: bool,
}

impl Bending {
    /// Station with the largest moment in absolute value; [`Self::stations`] is never empty.
    #[must_use]
    pub fn largest_moment(&self) -> Station {
        let mut largest = self.stations[0];
        for &station in &self.stations {
            if station.moment.abs() > largest.moment.abs() {
                largest = station;
            }
        }
        largest
    }
}

/// Slope of the curves used for a stiffness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Linearization {
    /// `dp/dy`: how the forces change with a little more displacement.
    Tangent,
    /// `p/y`: the linear ground that gives the same forces at this displacement.
    Secant,
}

/// Nodes of an element, its length, and its place in its span.
struct Piece<'a> {
    node: usize,
    length: Real,
    stiffness: Real,
    ground: Option<[&'a [(Real, Real)]; 2]>,
    /// Fractions of the span at its ends.
    part: [Real; 2],
}

/// Gauss points on `[0, 1]` with their weights.
const GAUSS: [(Real, Real); 4] = [
    (0.069_431_844_202_973_71, 0.173_927_422_568_726_93),
    (0.330_009_478_207_571_87, 0.326_072_577_431_273_07),
    (0.669_990_521_792_428_1, 0.326_072_577_431_273_07),
    (0.930_568_155_797_026_3, 0.173_927_422_568_726_93),
];

/// Cubic shapes of `[y0, θ0, y1, θ1]`.
fn shapes(t: Real, h: Real) -> [Real; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [
        1.0 - 3.0 * t2 + 2.0 * t3,
        h * (t - 2.0 * t2 + t3),
        3.0 * t2 - 2.0 * t3,
        h * (t3 - t2),
    ]
}

/// Resistance at a displacement, its tangent and secant stiffness, and whether it is past the table.
fn resistance(points: &[(Real, Real)], y: Real) -> (Real, Real, Real, bool) {
    let last = points.len() - 1;
    // The table has the origin and is odd, so its middle segments touch it.
    let i = points.partition_point(|p| p.0 <= y).clamp(1, last);
    let ((y0, p0), (y1, p1)) = (points[i - 1], points[i]);
    if y < points[0].0 || y > points[last].0 {
        let p = if y < 0.0 { points[0].1 } else { points[last].1 };
        return (p, 0.0, p / y, true);
    }
    let tangent = (p1 - p0) / (y1 - y0);
    // From the end closest to the origin: a displacement that is only rounding keeps its digits.
    let p = if y < 0.0 {
        p1 + tangent * (y - y1)
    } else {
        p0 + tangent * (y - y0)
    };
    let secant = if y == 0.0 { tangent } else { p / y };
    (p, tangent, secant, false)
}

impl<'a> Pile<'a> {
    /// `compression` is the axial force, N, constant along the pile and with its moment on the
    /// deflection. `multiplier` lowers all the p-y curves, as the row of a group does; it comes
    /// from the caller, and is 1 for a pile alone.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for no spans, more than 4096
    /// elements, a length or stiffness that is not positive, a negative compression or multiplier,
    /// or a pile without any ground.
    pub fn new(spans: Vec<Span<'a>>, compression: Real, multiplier: Real) -> EResult<Self> {
        non_negative(compression, "axial compression (N)")?;
        positive(multiplier, "p multiplier")?;
        let mut elements = 0usize;
        for span in &spans {
            positive(span.length, "span length (m)")?;
            positive(span.stiffness, "bending stiffness EI (N·m²)")?;
            if span.elements == 0 {
                return Err(invalid("a span needs at least one element."));
            }
            elements = elements.saturating_add(span.elements);
        }
        if elements > MOST_ELEMENTS {
            return Err(invalid(format!(
                "{elements} elements are more than the {MOST_ELEMENTS} allowed; use fewer."
            )));
        }
        if spans.iter().all(|span| span.ground.is_none()) {
            return Err(invalid("at least one span must be in the ground."));
        }
        Ok(Self {
            spans,
            compression,
            multiplier,
        })
    }

    fn pieces(&self) -> Vec<Piece<'a>> {
        let mut pieces = Vec::new();
        for span in &self.spans {
            let n = span.elements as Real;
            for i in 0..span.elements {
                pieces.push(Piece {
                    node: pieces.len(),
                    length: span.length / n,
                    stiffness: span.stiffness,
                    ground: span.ground.map(|curves| curves.map(PyCurve::points)),
                    part: [i as Real / n, (i + 1) as Real / n],
                });
            }
        }
        pieces
    }

    /// Resistance per length, tangent and secant, at a fraction of the span of a piece.
    fn ground(&self, piece: &Piece, part: Real, y: Real) -> (Real, Real, Real, bool) {
        let Some([top, bottom]) = piece.ground else {
            return (0.0, 0.0, 0.0, false);
        };
        let (a, b) = (resistance(top, y), resistance(bottom, y));
        let mix = |a: Real, b: Real| self.multiplier * ((1.0 - part) * a + part * b);
        (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2), a.3 || b.3)
    }

    /// Stiffness of the beam of a piece, with the effect of the axial force.
    fn beam(&self, piece: &Piece) -> [[Real; 4]; 4] {
        let h = piece.length;
        let k = piece.stiffness / (h * h * h);
        let g = self.compression / (30.0 * h);
        let bend = [
            [12.0, 6.0 * h, -12.0, 6.0 * h],
            [6.0 * h, 4.0 * h * h, -6.0 * h, 2.0 * h * h],
            [-12.0, -6.0 * h, 12.0, -6.0 * h],
            [6.0 * h, 2.0 * h * h, -6.0 * h, 4.0 * h * h],
        ];
        let axial = [
            [36.0, 3.0 * h, -36.0, 3.0 * h],
            [3.0 * h, 4.0 * h * h, -3.0 * h, -h * h],
            [-36.0, -3.0 * h, 36.0, -3.0 * h],
            [3.0 * h, -h * h, -3.0 * h, 4.0 * h * h],
        ];
        let mut stiffness = [[0.0; 4]; 4];
        for i in 0..4 {
            for j in 0..4 {
                stiffness[i][j] = k * bend[i][j] - g * axial[i][j];
            }
        }
        stiffness
    }

    /// Forces that hold a piece in its deflected shape: at its top `[V, M]`, and at its bottom the
    /// opposite of those of the section. Also the largest sum of magnitudes behind a force and
    /// behind a moment, to know the rounding.
    fn forces(&self, piece: &Piece, u: [Real; 4]) -> ([Real; 4], [Real; 2]) {
        let mut f = [0.0; 4];
        let mut size = [0.0_f64; 2];
        for (i, row) in self.beam(piece).iter().enumerate() {
            let mut sum = 0.0;
            for (k, u) in row.iter().zip(u) {
                f[i] += k * u;
                sum += (k * u).abs();
            }
            size[i % 2] = size[i % 2].max(sum);
        }
        for (t, weight) in GAUSS {
            let n = shapes(t, piece.length);
            let y = dot(n, u);
            let part = piece.part[0] + t * (piece.part[1] - piece.part[0]);
            let p = self.ground(piece, part, y).0 * weight * piece.length;
            for i in 0..4 {
                f[i] += p * n[i];
            }
        }
        (f, size)
    }

    /// Stiffness of the whole pile around a shape.
    fn matrix(&self, pieces: &[Piece], u: &[Real], kind: Linearization) -> Vec<[[Real; 4]; 4]> {
        pieces
            .iter()
            .map(|piece| {
                let mut stiffness = self.beam(piece);
                for (t, weight) in GAUSS {
                    let n = shapes(t, piece.length);
                    let part = piece.part[0] + t * (piece.part[1] - piece.part[0]);
                    let ground = self.ground(piece, part, dot(n, at(u, piece.node)));
                    let slope = match kind {
                        Linearization::Tangent => ground.1,
                        Linearization::Secant => ground.2,
                    };
                    let k = slope * weight * piece.length;
                    for i in 0..4 {
                        for j in 0..4 {
                            stiffness[i][j] += k * n[i] * n[j];
                        }
                    }
                }
                stiffness
            })
            .collect()
    }

    /// Finds the pile in equilibrium.
    ///
    /// With axial force the load may have a peak: past it the pile moves on with less. Then, if
    /// Newton's method fails, the head is moved step by step until it takes the load, which gives
    /// the state before the peak.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for a negative spring, for a load
    /// that the ground cannot hold, or for an axial force that buckles the pile.
    pub fn solve(&self, head: Head) -> EResult<Bending> {
        let pieces = self.pieces();
        let start = vec![0.0; 2 * (pieces.len() + 1)];
        let (u, iterations) = match (self.newton(&pieces, head, start), head.push) {
            (Err(error), Push::Force(force)) if self.compression > 0.0 && force.is_finite() => {
                self.pushing(&pieces, head, force)?.ok_or(error)?
            }
            (result, _) => result?,
        };
        self.recover(&pieces, &u, iterations)
    }

    /// Moves the head until it takes the force; `None` if it never does.
    fn pushing(
        &self,
        pieces: &[Piece],
        head: Head,
        force: Real,
    ) -> EResult<Option<(Vec<Real>, usize)>> {
        let mut iterations = 0;
        let mut at = |y: Real, start: Vec<Real>| -> EResult<(Vec<Real>, Real)> {
            let moved = Head {
                push: Push::Displacement(y),
                ..head
            };
            let (u, more) = self.newton(pieces, moved, start)?;
            iterations += more;
            let shear = self.forces(&pieces[0], at(&u, 0)).0[0];
            Ok((u, shear))
        };
        let Ok((mut u, shear)) = at(0.0, vec![0.0; 2 * (pieces.len() + 1)]) else {
            return Ok(None);
        };
        let way = if shear < force { 1.0 } else { -1.0 };
        let most = 1e-2 * self.far(pieces, 0.0);
        let (mut near, mut step) = (0.0, 1e-7 * most);
        while step < most {
            let far = near + way * step;
            let Ok((next, shear)) = at(far, u.clone()) else {
                return Ok(None);
            };
            if (shear - force) * way >= 0.0 {
                // The state lies between two close ones: a few halvings, and Newton from there.
                let mut far = far;
                for _ in 0..20 {
                    let middle = 0.5 * (near + far);
                    let (next, shear) = at(middle, u.clone())?;
                    if (shear - force) * way >= 0.0 {
                        far = middle;
                    } else {
                        (near, u) = (middle, next);
                    }
                }
                let (u, more) = self.newton(pieces, head, u)?;
                return Ok(Some((u, iterations + more)));
            }
            (near, u) = (far, next);
            step *= 1.3;
        }
        Ok(None)
    }

    /// Newton's method from a shape.
    fn newton(
        &self,
        pieces: &[Piece],
        head: Head,
        mut u: Vec<Real>,
    ) -> EResult<(Vec<Real>, usize)> {
        let size = u.len();
        let mut load = [0.0; 2];
        let mut held = [false; 2];
        let mut moved = false;
        let mut spring = 0.0;
        match head.push {
            Push::Force(force) => load[0] = finite(force, "lateral load (N)")?,
            Push::Displacement(y) => {
                moved |= u[0] != finite(y, "displacement of the head (m)")?;
                u[0] = y;
                held[0] = true;
            }
        }
        match head.turn {
            Turn::Moment(moment) => load[1] = finite(moment, "moment at the head (N·m)")?,
            Turn::Slope(slope) => {
                moved |= u[1] != finite(slope, "slope of the head (rad)")?;
                u[1] = slope;
                held[1] = true;
            }
            Turn::Spring(stiffness) => {
                spring = non_negative(stiffness, "rotational stiffness of the head (N·m/rad)")?;
            }
        }
        let far = self.far(pieces, u[0]);
        // What is out of balance at each displacement, and the rounding of forces and moments.
        let residual = |u: &[Real]| {
            let mut r = vec![0.0; size];
            r[0] = load[0];
            r[1] = load[1] - spring * u[1];
            let mut scale = [load[0].abs(), load[1].abs().max((spring * u[1]).abs())];
            let mut rounding = [0.0_f64; 2];
            for piece in pieces {
                let (f, size) = self.forces(piece, at(u, piece.node));
                for (i, f) in f.into_iter().enumerate() {
                    r[2 * piece.node + i] -= f;
                    scale[i % 2] = scale[i % 2].max(f.abs());
                }
                for i in 0..2 {
                    rounding[i] = rounding[i].max(size[i]);
                }
            }
            for i in 0..2 {
                if held[i] {
                    r[i] = 0.0;
                }
            }
            let tolerance = [0, 1].map(|i| 1e-10 * scale[i] + 64.0 * Real::EPSILON * rounding[i]);
            // Forces lost in the rounding would pass any shape for one in equilibrium.
            let lost = (0..2).any(|i| 64.0 * Real::EPSILON * rounding[i] > 1e-3 * scale[i]);
            (r, tolerance, lost)
        };
        let (mut r, mut tolerance, mut lost) = residual(&u);
        let mut iterations = 0;
        while r
            .iter()
            .enumerate()
            .any(|(i, r)| r.is_nan() || r.abs() > tolerance[i % 2])
            || (iterations == 0 && moved)
        {
            if iterations == MOST_ITERATIONS {
                return Err(invalid(format!(
                    "no equilibrium after {MOST_ITERATIONS} steps; the lateral load is probably close to what the ground can hold."
                )));
            }
            iterations += 1;
            let step = [Linearization::Tangent, Linearization::Secant]
                .into_iter()
                .find_map(|kind| {
                    let matrix = self.matrix(pieces, &u, kind);
                    let factor = factorize(&matrix, size, &held, spring)?;
                    // A step without end comes from a stiffness that is singular but for rounding.
                    factor
                        .solve(&r)
                        .filter(|step| step.iter().step_by(2).all(|y| y.abs() <= far))
                });
            let Some(step) = step else {
                return Err(invalid(if self.compression > 0.0 {
                    "the axial force buckles the pile, or the ground cannot hold the lateral load; lower them, or stiffen the pile."
                } else {
                    "the ground cannot hold the lateral load; lower it, or lengthen the pile."
                }));
            };
            // Work of what is out of balance along the step: it is zero where the energy is least.
            let work = |factor: Real| {
                let moved: Vec<Real> = u.iter().zip(&step).map(|(u, s)| u + factor * s).collect();
                let r = residual(&moved).0;
                (r.iter().zip(&step).map(|(r, s)| r * s).sum::<Real>(), moved)
            };
            let start: Real = r.iter().zip(&step).map(|(r, s)| r * s).sum();
            let (mut low, mut high) = (0.0, 1.0);
            let (mut found, mut shape) = work(high);
            while found > 0.5 * start {
                low = high;
                high *= 2.0;
                (found, shape) = work(high);
                let most = shape
                    .iter()
                    .step_by(2)
                    .fold(0.0, |m: Real, y| m.max(y.abs()));
                if most.is_nan() || most > far {
                    return Err(invalid(
                        "the ground cannot hold the lateral load: the pile moves without end. Lower the load, or lengthen the pile.",
                    ));
                }
            }
            for _ in 0..60 {
                if found.abs() <= 0.5 * start.abs() {
                    break;
                }
                let middle = 0.5 * (low + high);
                let (value, between) = work(middle);
                if value > 0.0 {
                    low = middle;
                } else {
                    high = middle;
                }
                (found, shape) = (value, between);
            }
            u = shape;
            (r, tolerance, lost) = residual(&u);
        }
        if lost {
            return Err(invalid(
                "the rounding of the forces hides the load: the elements are too short for their stiffness, or the load is what the ground can hold at most. Use fewer elements, or lower the load.",
            ));
        }
        Ok((u, iterations))
    }

    /// Displacement that no pile in equilibrium reaches: many times the longest curve and the
    /// movement imposed on the head.
    fn far(&self, pieces: &[Piece], imposed: Real) -> Real {
        let mut reach = imposed.abs();
        for points in pieces.iter().flat_map(|p| p.ground.iter().flatten()) {
            reach = reach.max(points[points.len() - 1].0);
        }
        1e4 * reach
    }

    fn recover(&self, pieces: &[Piece], u: &[Real], iterations: usize) -> EResult<Bending> {
        let mut stations = Vec::with_capacity(pieces.len() + 1);
        let mut beyond_curves = false;
        let mut depth = 0.0;
        for (index, piece) in pieces.iter().enumerate() {
            let shape = at(u, piece.node);
            let (f, _) = self.forces(piece, shape);
            let mut station = |depth: Real, end: usize, shear: Real, moment: Real| {
                let (p, _, _, beyond) = self.ground(piece, piece.part[end], shape[2 * end]);
                beyond_curves |= beyond;
                stations.push(Station {
                    depth,
                    displacement: shape[2 * end],
                    slope: shape[2 * end + 1],
                    moment,
                    shear,
                    ground: -p,
                });
            };
            station(depth, 0, f[0], f[1]);
            depth += piece.length;
            if index + 1 == pieces.len() {
                station(depth, 1, -f[2], -f[3]);
            }
        }
        for s in &stations {
            for value in [s.displacement, s.slope, s.moment, s.shear, s.ground] {
                finite(value, "result of the pile")?;
            }
        }
        Ok(Bending {
            stations,
            iterations,
            beyond_curves,
        })
    }

    /// The same pile with another axial compression, N.
    ///
    /// # Errors
    /// `ENG-E-0008` for a value that is not finite; `ENG-E-0010` for a negative one.
    pub fn with_compression(&self, compression: Real) -> EResult<Self> {
        Ok(Self {
            compression: non_negative(compression, "axial compression (N)")?,
            ..self.clone()
        })
    }

    /// Pile whose head has this displacement, m, and slope, with its secant stiffness for
    /// [`group`](super::group). With a `pinned` head the slope is that which leaves no moment.
    ///
    /// # Errors
    /// Those of [`Self::solve`] and [`Self::head_stiffness`].
    pub fn moved(
        &self,
        displacement: Real,
        slope: Real,
        pinned: bool,
    ) -> EResult<(Bending, LateralStiffness)> {
        let turn = if pinned {
            Turn::Moment(0.0)
        } else {
            Turn::Slope(slope)
        };
        let state = self.solve(Head {
            push: Push::Displacement(displacement),
            turn,
        })?;
        let stiffness = self.head_stiffness(&state, Linearization::Secant)?;
        let stiffness = if pinned {
            stiffness.pinned()?
        } else {
            stiffness
        };
        Ok((state, stiffness))
    }

    /// Stiffness that the head of a pile in equilibrium offers to its cap: the force and moment of
    /// the head for its displacement and slope. The secant one gives back those of `state`, and
    /// serves to iterate with [`group`](super::group); the tangent one, for small changes.
    ///
    /// # Errors
    /// `ENG-E-0010` for a state of another pile, or when the ground is exhausted, so that nothing
    /// holds the head.
    pub fn head_stiffness(
        &self,
        state: &Bending,
        kind: Linearization,
    ) -> EResult<LateralStiffness> {
        let pieces = self.pieces();
        if state.stations.len() != pieces.len() + 1 {
            return Err(invalid("the state belongs to a pile with other elements."));
        }
        let u: Vec<Real> = state
            .stations
            .iter()
            .flat_map(|s| [s.displacement, s.slope])
            .collect();
        let matrix = self.matrix(&pieces, &u, kind);
        let size = u.len();
        let unit = |i: usize| {
            let mut load = vec![0.0; size];
            load[i] = 1.0;
            load
        };
        let flexibility = factorize(&matrix, size, &[false; 2], 0.0).and_then(|factor| {
            let push = factor.solve(&unit(0))?;
            let turn = factor.solve(&unit(1))?;
            Some([push[0], 0.5 * (push[1] + turn[0]), turn[1]])
        });
        let [a, b, c] = flexibility
            .ok_or_else(|| invalid("the ground gives no stiffness to the head of the pile."))?;
        let determinant = positive(a * c - b * b, "flexibility of the head")?;
        Ok(LateralStiffness {
            displacement: finite(c / determinant, "stiffness of the head (N/m)")?,
            coupling: finite(-b / determinant, "stiffness of the head (N/rad)")?,
            rotation: finite(a / determinant, "stiffness of the head (N·m/rad)")?,
        })
    }
}

fn at(u: &[Real], node: usize) -> [Real; 4] {
    [
        u[2 * node],
        u[2 * node + 1],
        u[2 * node + 2],
        u[2 * node + 3],
    ]
}

fn dot(a: [Real; 4], b: [Real; 4]) -> Real {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

/// `LDLᵀ` of the stiffness, whose rows reach three columns before the diagonal, because each node
/// joins only the next one. The factors of row `i` with columns `i − 1 − k` are in `lower[i][k]`.
pub(crate) struct Factor {
    pivots: Vec<Real>,
    lower: Vec<[Real; 3]>,
}

/// Factor of the stiffness, with the held movements of the head taken out; `None` unless it is
/// positive definite.
pub(crate) fn factorize(
    pieces: &[[[Real; 4]; 4]],
    size: usize,
    held: &[bool; 2],
    spring: Real,
) -> Option<Factor> {
    let mut pivots = vec![0.0; size];
    let mut lower = vec![[0.0; 3]; size];
    let is_held = |i: usize| i < 2 && held[i];
    for (node, stiffness) in pieces.iter().enumerate() {
        for (i, line) in stiffness.iter().enumerate() {
            let row = 2 * node + i;
            for (j, value) in line.iter().enumerate().take(i + 1) {
                if is_held(row) || is_held(2 * node + j) {
                    continue;
                }
                if i == j {
                    pivots[row] += value;
                } else {
                    lower[row][i - j - 1] += value;
                }
            }
        }
    }
    // The held rows keep the size of the others.
    for i in (0..2).filter(|&i| is_held(i)) {
        pivots[i] = pieces[0][0][0].abs();
    }
    if !is_held(1) {
        pivots[1] += spring;
    }
    for i in 0..size {
        // From the first column of the row to the last.
        for k in (0..i.min(3)).rev() {
            let column = i - 1 - k;
            let mut value = lower[i][k];
            for before in k + 1..i.min(3) {
                let shared = i - 1 - before;
                value -= lower[i][before] * pivots[shared] * lower[column][before - k - 1];
            }
            lower[i][k] = value / pivots[column];
        }
        for k in 0..i.min(3) {
            pivots[i] -= lower[i][k] * lower[i][k] * pivots[i - 1 - k];
        }
        if pivots[i].is_nan() || pivots[i] <= 0.0 {
            return None;
        }
    }
    Some(Factor { pivots, lower })
}

impl Factor {
    pub(crate) fn solve(&self, load: &[Real]) -> Option<Vec<Real>> {
        let mut x = load.to_vec();
        for i in 0..x.len() {
            for k in 0..i.min(3) {
                x[i] -= self.lower[i][k] * x[i - 1 - k];
            }
        }
        for (x, pivot) in x.iter_mut().zip(&self.pivots) {
            *x /= pivot;
        }
        for i in (0..x.len()).rev() {
            for k in 0..i.min(3) {
                x[i - 1 - k] -= self.lower[i][k] * x[i];
            }
        }
        x.iter().all(|v| v.is_finite()).then_some(x)
    }
}

/// Characteristic length of a long pile on a uniform linear ground, m: `(4EI/k)^¼`. A pile longer
/// than about four of them behaves as endless, and a few elements in each give a good mesh.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for values that are not positive.
pub fn characteristic_length(stiffness: Real, ground: Real) -> EResult<Real> {
    positive(stiffness, "bending stiffness EI (N·m²)")?;
    positive(ground, "stiffness of the ground (N/m²)")?;
    let ratio = finite(4.0 * stiffness / ground, "4EI/k (m⁴)")?;
    Ok(math::sqrt(math::sqrt(ratio)))
}
