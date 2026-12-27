//! Forces of the section for a plane of strains.
//!
//! The concrete integral goes along the sides of the polygon (Green's theorem), split where
//! the curve changes: it is exact for polynomial curves, whatever the shape or the angle.
use super::joined::{Joined, Reach};
use super::limits::Plane;
use super::material::{Concrete, Steel};
use super::parts::{Placed, Section};
use super::shape::Shape;
use engine_core::math;
use engine_core::Real;
use std::f64::consts::PI;

/// Axial force and moments `[N, My, Mz]`.
pub(super) type Forces = [Real; 3];

/// Points and weights of the Gauss rule on −1 to 1, exact to degree 5.
const GAUSS_3: [(Real, Real); 3] = [
    (-0.774_596_669_241_483_4, 5.0 / 9.0),
    (0.0, 8.0 / 9.0),
    (0.774_596_669_241_483_4, 5.0 / 9.0),
];
/// Exact to degree 15; for curves with a power that is not 2.
const GAUSS_8: [(Real, Real); 8] = [
    (-0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
    (-0.796_666_477_413_626_7, 0.222_381_034_453_374_48),
    (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_48),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
];

/// Section seen from one direction of compression: u grows toward the compressed face and
/// v is perpendicular to it.
pub(super) struct Turned<'a> {
    /// Direction of the compressed face from +y toward +z, rad.
    pub angle: Real,
    direction: [Real; 2],
    zones: Vec<Zone<'a>>,
    bars: Vec<TurnedBar<'a>>,
    outline: &'a Shape,
    joined: &'a [Joined],
    /// How far the joined parts reach, if there are any.
    pub reach: Option<Reach>,
    face: Real,
    /// Depth from the compressed face to the opposite one, m.
    pub height: Real,
    /// Depth from the compressed face to the farthest bar or profile, m.
    pub bar_depth: Real,
    breaks: Vec<Real>,
    /// Whether the walls of the profiles lose what buckles, as in strength.
    pub buckled: bool,
}

/// Concrete added, or taken away where a region replaces it.
struct Zone<'a> {
    concrete: &'a Concrete,
    sign: Real,
    /// Sides as `[u, v]` of both ends.
    edges: Vec<[[Real; 2]; 2]>,
}

struct TurnedBar<'a> {
    steel: &'a Steel,
    concrete: &'a Concrete,
    /// Strain of that concrete when the plane of the section is zero.
    cast: Real,
    placed: &'a Placed,
    area: Real,
    u: Real,
    v: Real,
}

impl TurnedBar<'_> {
    fn stress(&self, strain: Real) -> Real {
        let bonded = || self.steel.stress(strain + self.placed.initial);
        self.placed.fixed.unwrap_or_else(bonded)
    }

    fn tangent(&self, strain: Real) -> Real {
        match self.placed.fixed {
            Some(_) => 0.0,
            None => self.steel.tangent(strain + self.placed.initial),
        }
    }
}

impl<'a> Turned<'a> {
    pub fn new(section: &'a Section, angle: Real) -> Self {
        let direction = [math::cos(angle), math::sin(angle)];
        let [c, s] = direction;
        let turn = |p: [Real; 2]| [p[0] * c + p[1] * s, p[1] * c - p[0] * s];
        let mut zones = Vec::with_capacity(2 * section.zones.len() - 1);
        for (i, (shape, concrete)) in section.zones.iter().enumerate() {
            let edges: Vec<_> = shape.edges().map(|(a, b)| [turn(a), turn(b)]).collect();
            if i > 0 {
                zones.push(Zone {
                    concrete: &section.zones[0].1,
                    sign: -1.0,
                    edges: edges.clone(),
                });
            }
            zones.push(Zone {
                concrete,
                sign: 1.0,
                edges,
            });
        }
        for part in &section.joined {
            if let Some(zone) = part.within {
                zones.push(Zone {
                    concrete: &section.zones[zone].1,
                    sign: -1.0,
                    edges: part
                        .shape()
                        .edges()
                        .map(|(a, b)| [turn(a), turn(b)])
                        .collect(),
                });
            }
        }
        let bars: Vec<_> = section
            .bars
            .iter()
            .map(|placed| {
                let [u, v] = turn([placed.bar.y, placed.bar.z]);
                let (concrete, cast) = section.around(placed);
                TurnedBar {
                    steel: &section.steels[placed.steel],
                    concrete,
                    cast,
                    placed,
                    area: placed.bar.area,
                    u,
                    v,
                }
            })
            .collect();
        let ends = |f: fn(Real, Real) -> Real, start| {
            zones[0].edges.iter().fold(start, |m, e| f(m, e[0][0]))
        };
        let face = ends(Real::max, Real::NEG_INFINITY);
        let far = ends(Real::min, Real::INFINITY);
        let farthest = bars.iter().fold(Real::INFINITY, |m, b| m.min(b.u));
        let reach = Reach::new(&section.joined, |p| face - turn(p)[0]);
        let steel = reach.as_ref().and_then(|r| r.steel);
        Self {
            angle,
            direction,
            zones,
            bars,
            outline: section.shape(),
            joined: &section.joined,
            reach,
            face,
            height: face - far,
            bar_depth: steel.map_or(face - farthest, |[_, d]| d.max(face - farthest)),
            breaks: Vec::new(),
            buckled: true,
        }
    }

    /// Strain of the bar farthest from the compressed face.
    pub fn bar_strain(&self, plane: Plane) -> Real {
        plane.top + plane.slope * self.bar_depth
    }

    /// Depth of a point from the compressed face, m.
    pub fn depth(&self, [y, z]: [Real; 2]) -> Real {
        self.face - (y * self.direction[0] + z * self.direction[1])
    }

    /// Parts with a strain of their own.
    pub fn joined(&self) -> &'a [Joined] {
        self.joined
    }

    /// Depth, curve, and initial strain of each bar with bond.
    pub fn bonded(&self) -> impl Iterator<Item = (Real, &'a [[Real; 2]], Real)> + '_ {
        let bars = self.bars.iter().filter(|bar| bar.placed.fixed.is_none());
        bars.map(|bar| {
            (
                self.face - bar.u,
                bar.steel.0.as_slice(),
                bar.placed.initial,
            )
        })
    }

    /// How far concrete cast later goes beyond the compressed face, m.
    pub fn above(&self) -> Real {
        let later = self.joined.iter().filter(|part| !part.steel);
        let corners = later.flat_map(|part| part.shape().edges());
        corners.fold(0.0, |most: Real, (p, _)| most.max(0.0 - self.depth(p)))
    }

    /// Area of the bars with bond that the section stretches more than `least`, their first
    /// moment about the compressed face, and their resultant.
    pub fn stretched(&self, plane: Plane, least: Real) -> [Real; 3] {
        let mut sum = [0.0; 3];
        for bar in self.bars.iter().filter(|bar| bar.placed.fixed.is_none()) {
            let depth = self.face - bar.u;
            let strain = plane.top + plane.slope * depth;
            if strain > least {
                sum[0] += bar.area;
                sum[1] += bar.area * depth;
                sum[2] += bar.area * bar.stress(strain);
            }
        }
        sum
    }

    /// Resultant of all the concrete as if it had no bars, N, negative.
    pub fn concrete_axial(&mut self, plane: Plane) -> Real {
        let mut sum = 0.0;
        self.concrete(plane, |concrete, strain, weight, _, v| {
            sum += concrete.stress(-strain, -plane.top) * weight * v;
        });
        let later = self.joined.iter().filter(|part| !part.steel);
        sum + later
            .map(|part| part.forces(self.strains(plane), self.buckled)[0])
            .sum::<Real>()
    }

    /// Area of the concrete from its most compressed point to a depth from the face, m².
    pub fn area_to(&self, depth: Real) -> Real {
        let limit = self.face - depth;
        let later = self.joined.iter().filter(|part| !part.steel);
        let shapes = later.map(|part| part.shape()).chain([self.outline]);
        shapes
            .map(|shape| shape.area_beyond(self.direction, limit))
            .sum()
    }

    /// Strain at the compressed face for a strain at the origin and a slope.
    pub fn top(&self, origin: Real, slope: Real) -> Real {
        origin - slope * self.face
    }

    /// Strain and stress of each bar.
    pub fn bar_states(&self, plane: Plane) -> Vec<[Real; 2]> {
        let state = |bar: &TurnedBar<'_>| {
            let strain = plane.top + plane.slope * (self.face - bar.u);
            [strain, bar.stress(strain)]
        };
        self.bars.iter().map(state).collect()
    }

    pub fn forces(&mut self, plane: Plane) -> Forces {
        // Resultant and first moments along u and v.
        let mut sum = [0.0; 3];
        self.concrete(plane, |concrete, strain, weight, u, v| {
            // Compression is negative, and so is the integral of v along the outline.
            let stress = concrete.stress(-strain, -plane.top) * weight;
            sum[0] += stress * v;
            sum[1] += stress * v * u;
            sum[2] += stress * v * v / 2.0;
        });
        for bar in &self.bars {
            let strain = plane.top + plane.slope * (self.face - bar.u);
            let (freed, nearer) = self.replaced(bar, plane, strain);
            let force = bar.stress(strain) * bar.area + freed;
            sum[0] += force;
            sum[1] += force * bar.u + freed * nearer;
            sum[2] += force * bar.v;
        }
        let [c, s] = self.direction;
        let mut forces = [sum[0], sum[1] * s + sum[2] * c, sum[2] * s - sum[1] * c];
        for part in self.joined {
            let own = part.forces(self.strains(plane), self.buckled);
            forces = [0, 1, 2].map(|i| forces[i] + own[i]);
        }
        forces
    }

    /// Strain at the origin, κy, and κz of a plane.
    pub fn strains(&self, plane: Plane) -> [Real; 3] {
        let [c, s] = self.direction;
        let origin = plane.top + plane.slope * self.face;
        [origin, -plane.slope * s, plane.slope * c]
    }

    /// Derivatives of the forces with respect to the strain at the origin, κy, and κz.
    pub fn stiffness(&mut self, plane: Plane) -> [[Real; 3]; 3] {
        // Integrals of the tangent times 1, u, v, u², u v, and v².
        let mut sum = [0.0; 6];
        self.concrete(plane, |concrete, strain, weight, u, v| {
            let k = -concrete.tangent(-strain) * weight;
            sum[0] += k * v;
            sum[1] += k * v * u;
            sum[2] += k * v * v / 2.0;
            sum[3] += k * v * u * u;
            sum[4] += k * v * v / 2.0 * u;
            sum[5] += k * v * v * v / 3.0;
        });
        for bar in &self.bars {
            let strain = plane.top + plane.slope * (self.face - bar.u);
            let k = bar.tangent(strain) - bar.concrete.tangent(-(strain + bar.cast));
            let k = k * bar.area;
            let (u, v) = (bar.u, bar.v);
            for (total, term) in sum.iter_mut().zip([1.0, u, v, u * u, u * v, v * v]) {
                *total += k * term;
            }
        }
        let [k, ku, kv, kuu, kuv, kvv] = sum;
        // Strain grows with z for κy and with −y for κz.
        let [c, s] = self.direction;
        let (z, y) = ([s, c], [-c, s]);
        let first = |a: [Real; 2]| a[0] * ku + a[1] * kv;
        let second = |a: [Real; 2], b: [Real; 2]| {
            a[0] * b[0] * kuu + (a[0] * b[1] + a[1] * b[0]) * kuv + a[1] * b[1] * kvv
        };
        let mut stiffness = [
            [k, first(z), first(y)],
            [first(z), second(z, z), second(z, y)],
            [first(y), second(z, y), second(y, y)],
        ];
        for part in self.joined {
            let own = part.stiffness(self.strains(plane));
            for (row, other) in stiffness.iter_mut().zip(own) {
                for (value, more) in row.iter_mut().zip(other) {
                    *value += more;
                }
            }
        }
        stiffness
    }

    /// Compression of the concrete that a bar takes the place of, as a force, and how much
    /// nearer to the face than the bar center it acts.
    ///
    /// The edge of a stress block crosses the bar, a circle, little by little. Other curves
    /// are continuous and take the stress at the center.
    fn replaced(&self, bar: &TurnedBar<'_>, plane: Plane, strain: Real) -> (Real, Real) {
        let top = -plane.top;
        let Some((stress, depth_ratio)) = bar.concrete.as_block() else {
            return (
                bar.concrete.stress(-(strain + bar.cast), top) * bar.area,
                0.0,
            );
        };
        if top <= 0.0 {
            return (0.0, 0.0);
        }
        let radius = math::sqrt(bar.area / PI);
        let inside = depth_ratio * top - plane.slope * (self.face - bar.u);
        let x = inside / (plane.slope * radius);
        if plane.slope <= 0.0 || x >= 1.0 {
            return (stress * bar.area, 0.0);
        }
        if x <= -1.0 {
            return (0.0, 0.0);
        }
        let half = math::sqrt(1.0 - x * x);
        let share = (math::acos(-x) + x * half) / PI;
        if share <= 0.0 {
            return (0.0, 0.0);
        }
        let nearer = 2.0 / 3.0 * radius * half * half * half / (PI * share);
        (stress * bar.area * share, nearer)
    }

    /// Visits the integration points of all the compressed concrete along its sides, with
    /// the concrete, its strain, the weight of `du`, u, and v.
    fn concrete(&mut self, plane: Plane, mut visit: impl FnMut(&Concrete, Real, Real, Real, Real)) {
        // Tension at the face means tension everywhere: the slope is never negative.
        let top = -plane.top;
        if top < 0.0 {
            return;
        }
        let mut breaks = std::mem::take(&mut self.breaks);
        for zone in &self.zones {
            zone.concrete.breaks(top, &mut breaks);
            for (i, start) in breaks.iter().enumerate() {
                if *start > top {
                    break;
                }
                // Position where the compression falls to each end of the piece.
                let at = |strain: Real| {
                    if plane.slope > 0.0 {
                        self.face - (top - strain) / plane.slope
                    } else if strain <= top {
                        Real::NEG_INFINITY
                    } else {
                        Real::INFINITY
                    }
                };
                let low = at(*start);
                let high = breaks.get(i + 1).map_or(Real::INFINITY, |end| at(*end));
                for [a, b] in &zone.edges {
                    self.side(
                        zone.concrete,
                        plane,
                        [*a, *b],
                        [low, high],
                        |strain, weight, u, v| {
                            visit(zone.concrete, strain, weight * zone.sign, u, v);
                        },
                    );
                }
            }
        }
        self.breaks = breaks;
    }

    /// Visits one side between two values of u.
    fn side(
        &self,
        concrete: &Concrete,
        plane: Plane,
        [a, b]: [[Real; 2]; 2],
        range: [Real; 2],
        mut visit: impl FnMut(Real, Real, Real, Real),
    ) {
        if a[0] == b[0] {
            return;
        }
        let [from, to] = [a[0], b[0]].map(|u| u.max(range[0]).min(range[1]));
        if from == to {
            return;
        }
        let slope = (b[1] - a[1]) / (b[0] - a[0]);
        let mut add = |u: Real, weight: Real| {
            let strain = plane.top + plane.slope * (self.face - u);
            visit(strain, weight, u, a[1] + slope * (u - a[0]));
        };
        let peak = concrete.power().filter(|_| plane.slope > 0.0);
        let limit = peak.map(|peak| self.face + (peak + plane.top) / plane.slope);
        match limit {
            // Far from the peak the curve is smooth.
            Some(limit) if limit - from.max(to) > self.height => {
                let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
                for (x, weight) in GAUSS_8 {
                    add(middle + half * x, half * weight);
                }
            }
            // With 1 − ε/peak = w², the integrand has no sharp end at the peak.
            Some(limit) if from.max(to) <= limit => {
                let [w0, w1] = [from, to].map(|u| math::sqrt((limit - u).max(0.0)));
                let (middle, half) = ((w0 + w1) / 2.0, (w1 - w0) / 2.0);
                for (x, weight) in GAUSS_8 {
                    let w = middle + half * x;
                    add(limit - w * w, -2.0 * w * half * weight);
                }
            }
            _ => {
                let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
                for (x, weight) in GAUSS_3 {
                    add(middle + half * x, half * weight);
                }
            }
        }
    }
}
