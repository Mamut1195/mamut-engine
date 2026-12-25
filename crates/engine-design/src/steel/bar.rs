//! Buckling of a thin-walled bar under any diagram, by finite elements along its length.
//!
//! The unknowns are both displacements of the shear center and the twist, each a cubic in
//! every part. The energy is that of Vlasov with the initial stresses: bending, warping, and
//! uniform torsion against the work of the axial force, both moments, and the height of the
//! loads. The bending before buckling is not in it.
use super::pencil::Pencil;
use super::properties::{Elasticity, Properties};
use crate::member::Piece;
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Least number of parts along the bar.
const PARTS: Real = 32.0;
/// Shortest reach of warping, over the length of the bar. A profile without warping gets this
/// one, which adds less than a thousandth to its stiffness.
const LEAST_REACH: Real = 5e-4;
/// Least distance between two nodes, over the length of the bar, unless both are supports. The
/// stiffness of a part goes with the inverse of its cube, and a shorter one hides the rest.
const SHORTEST: Real = 1e-4;
/// Unknowns at each node: u, u', v, v', twist, twist'.
const NODE: usize = 6;
const GAUSS: [(Real, Real); 4] = [
    (0.069_431_844_202_973_71, 0.173_927_422_568_726_92),
    (0.330_009_478_207_571_9, 0.326_072_577_431_273_1),
    (0.669_990_521_792_428_1, 0.326_072_577_431_273_1),
    (0.930_568_155_797_026_3, 0.173_927_422_568_726_92),
];

/// How something holds one movement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    /// Not at all.
    Free,
    /// Completely.
    Rigid,
    /// With a stiffness, N/m or N·m/rad.
    Spring(Real),
}

/// What holds the bar at one place, along its principal axes (see [`Properties`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Support {
    /// Distance from the start, m.
    pub at: Real,
    /// Displacement along `u`, that of bending about the strong axis.
    pub u: Hold,
    /// Displacement along `v`, sideways for a beam bent about its strong axis.
    pub v: Hold,
    /// Twist.
    pub twist: Hold,
    /// Slope of `u` along the bar.
    pub u_slope: Hold,
    /// Slope of `v`.
    pub v_slope: Hold,
    /// Warping. A spring here is in N·m³ per rad/m.
    pub warping: Hold,
    /// Point `[y, z]` of the section where `u` and `v` are held; `None` for the shear center.
    pub point: Option<[Real; 2]>,
}

impl Support {
    /// Holds displacements and twist, and lets the bar turn and warp.
    pub fn fork(at: Real) -> Self {
        Self {
            u: Hold::Rigid,
            v: Hold::Rigid,
            twist: Hold::Rigid,
            ..Self::free(at)
        }
    }

    /// Holds everything.
    pub fn fixed(at: Real) -> Self {
        Self {
            u_slope: Hold::Rigid,
            v_slope: Hold::Rigid,
            warping: Hold::Rigid,
            ..Self::fork(at)
        }
    }

    /// Holds nothing, to fill in one by one.
    pub fn free(at: Real) -> Self {
        Self {
            at,
            u: Hold::Free,
            v: Hold::Free,
            twist: Hold::Free,
            u_slope: Hold::Free,
            v_slope: Hold::Free,
            warping: Hold::Free,
            point: None,
        }
    }
}

/// Bar with its supports.
#[derive(Clone, Debug, PartialEq)]
pub struct ThinBar {
    /// Moduli.
    pub material: Elasticity,
    /// Properties of its section, the same along the bar.
    pub properties: Properties,
    /// Length, m.
    pub length: Real,
    /// What holds it.
    pub supports: Vec<Support>,
}

/// Forces along the bar before it buckles, with the signs of the analysis: tension positive,
/// `My = ∫zσ dA`, and `Mz = −∫yσ dA` about the centroid. An empty diagram is zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diagrams {
    /// Axial force, N.
    pub axial: Vec<Piece>,
    /// Moment about y, N·m.
    pub my: Vec<Piece>,
    /// Moment about z, N·m.
    pub mz: Vec<Piece>,
    /// Point `[y, z]` of the section where the transverse loads act and move with it; `None`
    /// for the shear center. The loads come from the diagrams: a curved piece has a
    /// distributed one, and a change of slope is a point load.
    pub load_point: Option<[Real; 2]>,
}

/// Buckled state.
#[derive(Clone, Debug, PartialEq)]
pub struct BarBuckling {
    /// Number that multiplies all the diagrams.
    pub factor: Real,
    /// Shape, up to a multiple, as `[x, u, v, twist]` with the displacements of the shear
    /// center.
    pub shape: Vec<[Real; 4]>,
}

const LOOSE: &str =
    "The supports leave the bar loose: hold u, v, and the twist so that it cannot move as a whole.";

/// Matrices of a bar, with the place in them of each unknown of its nodes.
struct Problem {
    pencil: Pencil,
    start: Vec<Real>,
    place: Vec<Option<usize>>,
    nodes: Vec<Real>,
    offset: Vec<[Real; 2]>,
}

impl Problem {
    fn lowest(self) -> EResult<Option<BarBuckling>> {
        let found = self.pencil.lowest_from(self.start, LOOSE)?;
        Ok(found.map(|(factor, x)| {
            let value = |i: usize| self.place[i].map_or(0.0, |k| x[k]);
            let shape = self.nodes.iter().enumerate().map(|(n, at)| {
                let twist = value(n * NODE + 4);
                let [a, b] = self.offset[n];
                [
                    *at,
                    value(n * NODE) + b * twist,
                    value(n * NODE + 2) - a * twist,
                    twist,
                ]
            });
            BarBuckling {
                factor,
                shape: shape.collect(),
            }
        }))
    }
}

/// Quadratic `a + b s + c s²` of a piece and its length.
struct Curve {
    from: Real,
    length: Real,
    a: Real,
    b: Real,
    c: Real,
}

impl Curve {
    fn value(&self, x: Real) -> Real {
        let s = (x - self.from) / self.length;
        self.a + s * (self.b + s * self.c)
    }

    fn slope(&self, x: Real) -> Real {
        let s = (x - self.from) / self.length;
        (self.b + 2.0 * s * self.c) / self.length
    }

    fn bend(&self) -> Real {
        2.0 * self.c / (self.length * self.length)
    }
}

fn curves(pieces: &[Piece], length: Real) -> EResult<Vec<Curve>> {
    let near = 1e-9 * length;
    let mut at = 0.0;
    let mut found = Vec::with_capacity(pieces.len());
    for piece in pieces {
        for value in piece.values {
            finite(value, "diagram value")?;
        }
        if !((piece.from - at).abs() <= near && piece.to > piece.from) {
            return Err(invalid(
                "The pieces of a diagram follow each other from one end of the bar to the other.",
            ));
        }
        at = piece.to;
        let [a, m, b] = piece.values;
        found.push(Curve {
            from: piece.from,
            length: piece.to - piece.from,
            a,
            b: 4.0 * m - 3.0 * a - b,
            c: 2.0 * (a - 2.0 * m + b),
        });
    }
    if !pieces.is_empty() && (at - length).abs() > near {
        return Err(invalid(
            "The pieces of a diagram follow each other from one end of the bar to the other.",
        ));
    }
    Ok(found)
}

/// The node nearest to a place.
fn nearest(nodes: &[Real], x: Real) -> usize {
    let gap = |n: &usize| (nodes[*n] - x).abs();
    let found = (0..nodes.len()).min_by(|a, b| gap(a).total_cmp(&gap(b)));
    found.unwrap_or(0)
}

/// The piece at a place away from the ends of all of them.
fn at(curves: &[Curve], x: Real) -> Option<&Curve> {
    curves.iter().rev().find(|c| c.from <= x)
}

/// Whether the moments about the weak axis are what rounding leaves beside the others.
fn bends_strong_axis(p: &Properties, [my, mz]: &[Vec<Curve>; 2]) -> bool {
    let turn = |y: [Real; 3], z: [Real; 3]| {
        [0, 1, 2].map(|k| p.turned_moments([y[k], z[k]]).map(Real::abs))
    };
    let parts = |c: &Curve| [c.a, c.b, c.c];
    let alone = my.iter().map(|c| turn(parts(c), [0.0; 3]));
    let alone = alone.chain(mz.iter().map(|c| turn([0.0; 3], parts(c))));
    let most = alone
        .flatten()
        .fold([0.0; 2], |m: [Real; 2], [u, v]| [m[0].max(u), m[1].max(v)]);
    most[1] <= 1e-15 * most[0]
}

impl ThinBar {
    /// Lowest positive factor of the diagrams that buckles the bar. `None` when they do not
    /// destabilize it, as with pure tension.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, supports that leave the bar
    /// loose, or a moment at an end that is free to twist: what it does as the end twists
    /// depends on how it is applied.
    pub fn buckling(&self, diagrams: &Diagrams) -> EResult<Option<BarBuckling>> {
        self.problem(diagrams)?.lowest()
    }

    /// Whether the bar does not buckle under `trial` times the diagrams. It costs much less than
    /// [`Self::buckling`].
    ///
    /// # Errors
    /// Those of [`Self::buckling`].
    pub fn stands(&self, diagrams: &Diagrams, trial: Real) -> EResult<bool> {
        let problem = self.problem(diagrams)?;
        problem
            .pencil
            .stands(positive(trial, "load factor")?, LOOSE)
    }

    /// Stiffness and load matrices of the bar.
    fn problem(&self, diagrams: &Diagrams) -> EResult<Problem> {
        let Elasticity { e, g } = self.material.checked()?;
        let p = self.properties.checked()?;
        let length = positive(self.length, "length (m)")?;
        let near = 1e-9 * length;
        let axial = curves(&diagrams.axial, length)?;
        let moments = [curves(&diagrams.my, length)?, curves(&diagrams.mz, length)?];
        self.check_ends(&moments)?;
        let shear = p.principal_position(p.shear_center);
        let from_shear = |point: Option<[Real; 2]>| -> EResult<[Real; 2]> {
            let Some(point) = point else {
                return Ok([0.0; 2]);
            };
            finite(point[0], "point of the section (m)")?;
            finite(point[1], "point of the section (m)")?;
            let [u, v] = p.principal_position(point);
            Ok([u - shear[0], v - shear[1]])
        };
        let load = from_shear(diagrams.load_point)?;

        // Nodes at every support and at every end of a piece. An end so near to another stop
        // that the part between them would only bring rounding goes without a node.
        let mut stops = vec![0.0, length];
        for support in &self.supports {
            let x = finite(support.at, "support position (m)")?;
            if x < -near || x > length + near {
                return Err(invalid("A support is outside the bar."));
            }
            stops.push(x);
        }
        let mut ends: Vec<_> = axial.iter().chain(moments.iter().flatten()).collect();
        ends.sort_by(|a, b| a.from.total_cmp(&b.from));
        let mut left_out = Vec::new();
        for x in ends.into_iter().map(|c| c.from) {
            match stops.iter().map(|s| (s - x).abs()).fold(length, Real::min) {
                gap if gap > SHORTEST * length => stops.push(x),
                // Nearer than this, the node already sees it.
                gap if gap > 4.0 * near => left_out.push(x),
                _ => {}
            }
        }
        left_out.dedup();
        stops.sort_by(Real::total_cmp);
        stops.dedup_by(|a, b| *a - *b <= near);
        // Around each stop the twist changes its slope within the length that warping reaches.
        // Below a small share of the bar, that length no longer changes the result.
        let reach = math::sqrt(e * p.warping / (g * p.torsion)).max(LEAST_REACH * length);
        let warping = g * p.torsion * reach * reach / e;
        let part = length / PARTS;
        let mut nodes = vec![stops[0]];
        for pair in stops.windows(2) {
            let half = (pair[1] - pair[0]) / 2.0;
            let mut steps = Vec::new();
            let (mut from, mut step) = (0.0, reach / 2.0);
            while step < part && from + step < half {
                from += step;
                steps.push(from);
                step *= 2.0;
            }
            nodes.extend(steps.iter().map(|x| pair[0] + x));
            let rest = pair[1] - pair[0] - 2.0 * from;
            let parts = (rest / part).ceil().max(2.0) as usize;
            nodes.extend((1..parts).map(|i| pair[0] + from + rest * i as Real / parts as Real));
            nodes.extend(steps.iter().rev().map(|x| pair[1] - x));
            nodes.push(pair[1]);
        }

        // Unknowns that remain, and what a held point away from the shear center does: there
        // the unknown is its own displacement.
        let mut held = vec![false; nodes.len() * NODE];
        let mut springs = Vec::new();
        let mut offset = vec![[0.0; 2]; nodes.len()];
        for (i, support) in self.supports.iter().enumerate() {
            let node = nodes
                .iter()
                .position(|x| (x - support.at).abs() <= 2.0 * near)
                .unwrap_or(0);
            if (support.u, support.v) != (Hold::Free, Hold::Free) {
                let earlier = self.supports[..i].iter().any(|other| {
                    (other.at - support.at).abs() <= 2.0 * near && other.point != support.point
                });
                if earlier {
                    return Err(invalid(
                        "Two supports at the same place hold different points: hold one point and the twist instead.",
                    ));
                }
                offset[node] = from_shear(support.point)?;
            }
            let holds = [
                support.u,
                support.u_slope,
                support.v,
                support.v_slope,
                support.twist,
                support.warping,
            ];
            for (k, hold) in holds.into_iter().enumerate() {
                match hold {
                    Hold::Free => {}
                    Hold::Rigid => held[node * NODE + k] = true,
                    Hold::Spring(stiffness) => {
                        if finite(stiffness, "support stiffness")? < 0.0 {
                            return Err(invalid("The stiffness of a support cannot be negative."));
                        }
                        springs.push((node * NODE + k, stiffness));
                    }
                }
            }
        }
        // Under a moment about the strong axis alone, nothing joins `u` to the rest, and it does
        // not buckle: its unknowns only have to be held.
        let apart = axial.iter().all(|c| [c.a, c.b, c.c] == [0.0; 3])
            && offset.iter().all(|[_, b]| *b == 0.0)
            && bends_strong_axis(p, &moments);
        let along_u = |i: usize| apart && i % NODE < 2;
        let mut orders = [0; 2];
        let place: Vec<_> = held
            .iter()
            .enumerate()
            .map(|(i, held)| {
                let order = &mut orders[usize::from(along_u(i))];
                (!held).then(|| {
                    *order += 1;
                    *order - 1
                })
            })
            .collect();
        let columns = if apart { NODE - 2 } else { NODE };
        let mut pencil = Pencil::new(orders[0], 2 * columns - 1);
        let mut sideways = Pencil::new(orders[1], 3);

        let radius = p.polar_radius_squared();
        let [major, minor] = p.gross.principal;
        for (n, pair) in nodes.windows(2).enumerate() {
            let h = pair[1] - pair[0];
            let (mut k, mut s) = ([[0.0; 2 * NODE]; 2 * NODE], [[0.0; 2 * NODE]; 2 * NODE]);
            let middle = (pair[0] + pair[1]) / 2.0;
            let force = at(&axial, middle);
            let moment = [at(&moments[0], middle), at(&moments[1], middle)];
            let turned =
                |f: &dyn Fn(&Curve) -> Real| p.turned_moments(moment.map(|c| c.map_or(0.0, f)));
            // Distributed load along u and v times its lever arm.
            let push = turned(&|c| -c.bend());
            let height = push[0] * load[0] + push[1] * load[1];
            for (place, weight) in GAUSS {
                let x = pair[0] + place * h;
                let axial = force.map_or(0.0, |c| c.value(x));
                let [mu, mv] = turned(&|c| c.value(x));
                let [value, slope, bend] = hermite(place, h);
                let w = weight * h;
                let row = |f: [Real; 4], first: usize| {
                    [0, 1, 2, 3].map(|i| (i / 2 * NODE + first + i % 2, f[i]))
                };
                let (u1, u2) = (row(slope, 0), row(bend, 0));
                let (v1, v2) = (row(slope, 2), row(bend, 2));
                let (t0, t1, t2) = (row(value, 4), row(slope, 4), row(bend, 4));
                type Row = [(usize, Real); 4];
                let mut add = |to_load: bool, factor: Real, a: &Row, b: &Row| {
                    if factor == 0.0 {
                        return;
                    }
                    let matrix = if to_load { &mut s } else { &mut k };
                    // Two different movements have no unknown in common, and half of each
                    // order keeps the matrix symmetric.
                    let same = a[0].0 == b[0].0;
                    for (i, p) in a {
                        for (j, q) in b {
                            let value = w * factor * (p * q);
                            if same {
                                matrix[*i][*j] += value;
                            } else {
                                matrix[*i][*j] += value / 2.0;
                                matrix[*j][*i] += value / 2.0;
                            }
                        }
                    }
                };
                add(false, e * major, &u2, &u2);
                add(false, e * minor, &v2, &v2);
                add(false, e * warping, &t2, &t2);
                add(false, g * p.torsion, &t1, &t1);
                // Minus the work of the initial stresses.
                add(true, -axial, &u1, &u1);
                add(true, -axial, &v1, &v1);
                add(true, 2.0 * mu, &t0, &v2);
                add(true, 2.0 * axial * shear[0], &v1, &t1);
                add(true, -2.0 * mv, &t0, &u2);
                add(true, -2.0 * axial * shear[1], &u1, &t1);
                let twist = axial * radius + mu * p.monosymmetry[0] + mv * p.monosymmetry[1];
                add(true, -twist, &t1, &t1);
                add(true, -height, &t0, &t0);
            }
            for (matrix, to_load) in [(&mut k, false), (&mut s, true)] {
                for (end, node) in [n, n + 1].into_iter().enumerate() {
                    move_point(matrix, end * NODE, offset[node]);
                }
                for i in 0..2 * NODE {
                    for j in 0..2 * NODE {
                        if matrix[i][j] == 0.0 {
                            continue;
                        }
                        let (Some(a), Some(b)) = (place[n * NODE + i], place[n * NODE + j]) else {
                            continue;
                        };
                        if along_u(i) != along_u(j) {
                            continue;
                        }
                        if to_load {
                            // `u` takes no part of the load when it is apart.
                            if !along_u(i) {
                                pencil.add_load(a, b, matrix[i][j]);
                            }
                        } else if along_u(i) {
                            sideways.add_stiffness(a, b, matrix[i][j]);
                        } else {
                            pencil.add_stiffness(a, b, matrix[i][j]);
                        }
                    }
                }
            }
        }
        for (at, stiffness) in springs {
            if let Some(i) = place[at] {
                let own = if along_u(at) {
                    &mut sideways
                } else {
                    &mut pencil
                };
                own.add_stiffness(i, i, stiffness);
            }
        }
        // Point loads, at each change of slope of the moments.
        let slope = |curves: &[Curve], x: Real| {
            if x < 0.0 || x > length {
                0.0
            } else {
                at(curves, x).map_or(0.0, |c| c.slope(x))
            }
        };
        let jumps = nodes.iter().copied().enumerate();
        let jumps = jumps.chain(left_out.iter().map(|x| (nearest(&nodes, *x), *x)));
        for (n, x) in jumps {
            // Just beside the place; the slope there differs from that at it by nothing.
            let jump = [0, 1].map(|k| {
                let (before, after) = (x - 4.0 * near, x + 4.0 * near);
                let bend = |x: Real| at(&moments[k], x).map_or(0.0, Curve::bend);
                let before = slope(&moments[k], before)
                    + if n > 0 {
                        4.0 * near * bend(before)
                    } else {
                        0.0
                    };
                let after = slope(&moments[k], after)
                    - if n + 1 < nodes.len() {
                        4.0 * near * bend(after)
                    } else {
                        0.0
                    };
                after - before
            });
            let push = p.turned_moments(jump).map(|v| -v);
            if let Some(i) = place[n * NODE + 4] {
                pencil.add_load(i, i, -(push[0] * load[0] + push[1] * load[1]));
            }
        }
        if orders[1] > 0 {
            sideways.check(LOOSE)?;
        }
        // Any start serves; that of all the unknowns in order.
        let free = held.iter().enumerate().filter(|(_, held)| !**held);
        let start = free.enumerate().filter(|(_, (i, _))| !along_u(*i));
        let start = start.map(|(k, _)| Pencil::seed(k)).collect();
        let place = place.iter().enumerate();
        let place = place.map(|(i, k)| k.filter(|_| !along_u(i))).collect();
        Ok(Problem {
            pencil,
            start,
            place,
            nodes,
            offset,
        })
    }

    fn check_ends(&self, moments: &[Vec<Curve>; 2]) -> EResult<()> {
        let near = 1e-9 * self.length;
        for x in [0.0, self.length] {
            let twists = !self
                .supports
                .iter()
                .any(|s| (s.at - x).abs() <= 2.0 * near && s.twist != Hold::Free);
            for curves in moments {
                let largest = curves.iter().fold(0.0, |m: Real, c| {
                    m.max(c.a.abs()).max((c.a + c.b + c.c).abs())
                });
                let end = at(curves, x).map_or(0.0, |c| c.value(x));
                if twists && end.abs() > 1e-9 * largest {
                    return Err(invalid(format!(
                        "There is a moment at x = {x} m, where the bar is free to twist: hold the twist there, or end the moment before."
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Values, slopes, and second derivatives of the cubics of a part of length `h`, in the order
/// value and slope at the start, and value and slope at the end.
pub(super) fn hermite(s: Real, h: Real) -> [[Real; 4]; 3] {
    let r = 1.0 - s;
    [
        [
            r * r * (1.0 + 2.0 * s),
            h * s * r * r,
            s * s * (3.0 - 2.0 * s),
            -h * s * s * r,
        ],
        [
            -6.0 * s * r / h,
            r * (1.0 - 3.0 * s),
            6.0 * s * r / h,
            s * (3.0 * s - 2.0),
        ],
        [
            (12.0 * s - 6.0) / (h * h),
            (6.0 * s - 4.0) / h,
            (6.0 - 12.0 * s) / (h * h),
            (6.0 * s - 2.0) / h,
        ],
    ]
}

/// Changes the displacements of the shear center at a node for those of a point at `[a, b]`
/// from it: `u = u_p + b·twist` and `v = v_p − a·twist`, and the same for their slopes.
fn move_point(matrix: &mut [[Real; 12]; 12], first: usize, [a, b]: [Real; 2]) {
    if a == 0.0 && b == 0.0 {
        return;
    }
    for slope in 0..2 {
        let [u, v, twist] = [0, 2, 4].map(|k| first + k + slope);
        for row in matrix.iter_mut() {
            row[twist] += b * row[u] - a * row[v];
        }
        let (along_u, along_v) = (matrix[u], matrix[v]);
        for (j, value) in matrix[twist].iter_mut().enumerate() {
            *value += b * along_u[j] - a * along_v[j];
        }
    }
}
