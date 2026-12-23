//! Forces of the section for a plane of strains.
//!
//! The concrete integral goes along the sides of the polygon (Green's theorem), split where
//! the curve changes: it is exact for polynomial curves, whatever the shape or the angle.
use super::limits::Plane;
use super::material::{Concrete, Steel};
use super::shape::{Bar, Shape};
use engine_core::math;
use engine_core::Real;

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
    concrete: &'a Concrete,
    steel: &'a Steel,
    direction: [Real; 2],
    /// Sides as `[u, v]` of both ends.
    edges: Vec<[[Real; 2]; 2]>,
    /// Bars as `(area, u, v)`.
    bars: Vec<(Real, Real, Real)>,
    face: Real,
    /// Depth from the compressed face to the opposite one, m.
    pub height: Real,
    /// Depth from the compressed face to the farthest bar, m.
    pub bar_depth: Real,
    breaks: Vec<Real>,
}

impl<'a> Turned<'a> {
    pub fn new(
        shape: &Shape,
        bars: &[Bar],
        concrete: &'a Concrete,
        steel: &'a Steel,
        angle: Real,
    ) -> Self {
        let direction = [math::cos(angle), math::sin(angle)];
        let [c, s] = direction;
        let turn = |p: [Real; 2]| [p[0] * c + p[1] * s, p[1] * c - p[0] * s];
        let edges: Vec<_> = shape.edges().map(|(a, b)| [turn(a), turn(b)]).collect();
        let bars: Vec<_> = bars
            .iter()
            .map(|b| {
                let [u, v] = turn([b.y, b.z]);
                (b.area, u, v)
            })
            .collect();
        let ends =
            |f: fn(Real, Real) -> Real, start| edges.iter().fold(start, |m, e| f(m, e[0][0]));
        let face = ends(Real::max, Real::NEG_INFINITY);
        let far = ends(Real::min, Real::INFINITY);
        let farthest = bars.iter().fold(Real::INFINITY, |m, b| m.min(b.1));
        Self {
            concrete,
            steel,
            direction,
            edges,
            bars,
            face,
            height: face - far,
            bar_depth: face - farthest,
            breaks: Vec::new(),
        }
    }

    /// Strain of the bar farthest from the compressed face.
    pub fn bar_strain(&self, plane: Plane) -> Real {
        plane.top + plane.slope * self.bar_depth
    }

    pub fn forces(&mut self, plane: Plane) -> Forces {
        // Resultant and first moments along u and v.
        let mut sum = self.concrete_sums(plane);
        for (area, u, v) in &self.bars {
            let strain = plane.top + plane.slope * (self.face - u);
            // The bar takes the place of the concrete.
            let stress = self.steel.stress(strain) + self.concrete.stress(-strain, -plane.top);
            let force = stress * area;
            sum[0] += force;
            sum[1] += force * u;
            sum[2] += force * v;
        }
        let [c, s] = self.direction;
        [sum[0], sum[1] * s + sum[2] * c, sum[2] * s - sum[1] * c]
    }

    fn concrete_sums(&mut self, plane: Plane) -> [Real; 3] {
        let mut sum = [0.0; 3];
        let top = -plane.top;
        if top <= 0.0 {
            return sum;
        }
        let mut breaks = std::mem::take(&mut self.breaks);
        self.concrete.breaks(top, &mut breaks);
        for (i, start) in breaks.iter().enumerate() {
            if *start > top {
                break;
            }
            // Distance from the face where the compression falls to each end of the piece.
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
            for [a, b] in &self.edges {
                self.side(plane, *a, *b, [low, high], &mut sum);
            }
        }
        self.breaks = breaks;
        sum
    }

    /// Adds one side between two values of u.
    fn side(
        &self,
        plane: Plane,
        a: [Real; 2],
        b: [Real; 2],
        range: [Real; 2],
        sum: &mut [Real; 3],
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
            // Inside the piece even if the end rounds to the other side of the change.
            let stress = self.concrete.stress(-strain, -plane.top) * weight;
            let v = a[1] + slope * (u - a[0]);
            // Compression is negative, and so is the integral of v along the outline.
            sum[0] += stress * v;
            sum[1] += stress * v * u;
            sum[2] += stress * v * v / 2.0;
        };
        let peak = self.concrete.power().filter(|_| plane.slope > 0.0);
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
