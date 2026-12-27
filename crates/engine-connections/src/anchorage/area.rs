//! Areas and widths that a concrete body covers inside an outline, exact for any polygon.
use super::shear::Edge;
use crate::model::Point;
use crate::polygon;
use engine_core::Real;

/// Distances closer than this part of the largest one count as equal.
pub(super) const SAME: Real = 1e-9;

/// Area of an outline that squares around some points cover, each point once. `half` is half
/// the side of the squares, which follow the axes.
pub(super) fn covered(outline: &[Point], at: &[Point], half: Real) -> Real {
    let mut cuts: Vec<Real> = at.iter().flat_map(|p| [p[0] - half, p[0] + half]).collect();
    cuts.sort_by(Real::total_cmp);
    let mut area = 0.0;
    for strip in cuts.windows(2) {
        let (left, right) = (strip[0], strip[1]);
        if right <= left {
            continue;
        }
        let middle = (left + right) / 2.0;
        let inside = at.iter().filter(|p| (p[0] - middle).abs() < half);
        let spans = inside.map(|p| [p[1] - half, p[1] + half]).collect();
        let strip = polygon::clip(outline, [-left, 1.0, 0.0]);
        let strip = polygon::clip(&strip, [right, -1.0, 0.0]);
        for [low, high] in joined(spans) {
            let part = polygon::clip(&strip, [-low, 0.0, 1.0]);
            let part = polygon::clip(&part, [high, 0.0, -1.0]);
            if !part.is_empty() {
                area += polygon::area(&part);
            }
        }
    }
    area
}

/// Spans that do not overlap and cover the same as the given ones, in order.
pub(super) fn joined(mut spans: Vec<[Real; 2]>) -> Vec<[Real; 2]> {
    spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut found: Vec<[Real; 2]> = Vec::new();
    for [low, high] in spans {
        match found.last_mut() {
            Some(last) if low <= last[1] => last[1] = last[1].max(high),
            _ => found.push([low, high]),
        }
    }
    found
}

/// Groups of points whose squares overlap, by their places.
pub(super) fn clusters(at: &[Point], half: Real) -> Vec<Vec<usize>> {
    let mut free: Vec<usize> = (0..at.len()).collect();
    let mut found = Vec::new();
    while !free.is_empty() {
        let mut group = vec![free.remove(0)];
        let mut next = 0;
        while next < group.len() {
            let p = at[group[next]];
            let near = |i: &usize| (0..2).all(|k| (at[*i][k] - p[k]).abs() < 2.0 * half);
            let (reached, rest): (Vec<usize>, Vec<usize>) = free.into_iter().partition(near);
            group.extend(reached);
            free = rest;
            next += 1;
        }
        group.sort_unstable();
        found.push(group);
    }
    found
}

/// Largest gap between neighbors.
pub(super) fn widest_gap(mut values: Vec<Real>) -> Real {
    values.sort_by(Real::total_cmp);
    values.windows(2).fold(0.0, |m, w| m.max(w[1] - w[0]))
}

/// Distance from an inner point to the outline.
pub(super) fn edge_distance(outline: &[Point], p: Point) -> Real {
    let mut nearest = Real::INFINITY;
    for (a, b) in polygon::sides(outline) {
        let along = [b[0] - a[0], b[1] - a[1]];
        let to = [p[0] - a[0], p[1] - a[1]];
        let length = along[0] * along[0] + along[1] * along[1];
        let share = ((to[0] * along[0] + to[1] * along[1]) / length).clamp(0.0, 1.0);
        let gap = engine_core::math::hypot(to[0] - share * along[0], to[1] - share * along[1]);
        nearest = nearest.min(gap);
    }
    nearest
}

/// Side of an outline: a point, and the unit vectors along it and out of the concrete.
#[derive(Clone, Copy)]
pub(super) struct Side {
    from: Point,
    pub length: Real,
    pub along: Point,
    pub outward: Point,
}

/// Concrete along a side that a body takes.
pub(super) struct Along {
    /// Its width up to the corners, m.
    pub width: Real,
    /// Least concrete behind and in front of a point, m.
    pub beyond: [Real; 2],
}

pub(super) fn sides(outline: &[Point]) -> Vec<Side> {
    let side = |(a, b): (Point, Point)| {
        let d = [b[0] - a[0], b[1] - a[1]];
        let length = engine_core::math::hypot(d[0], d[1]);
        let along = d.map(|v| v / length);
        // The outline goes counterclockwise.
        let outward = [along[1], -along[0]];
        Side {
            from: a,
            length,
            along,
            outward,
        }
    };
    polygon::sides(outline).map(side).collect()
}

impl Side {
    /// Place along the side and distance to its line; negative beyond it.
    pub fn view(&self, p: Point) -> [Real; 2] {
        let d = [p[0] - self.from[0], p[1] - self.from[1]];
        let across = d[0] * self.outward[0] + d[1] * self.outward[1];
        [d[0] * self.along[0] + d[1] * self.along[1], -across]
    }

    /// Point at a place along the side and a distance to its line.
    pub fn point(&self, place: Real, distance: Real) -> Point {
        [0, 1].map(|i| self.from[i] + place * self.along[i] - distance * self.outward[i])
    }

    /// A force toward and along the side.
    pub fn load(&self, force: Point) -> Edge {
        let part = |d: Point| force[0] * d[0] + force[1] * d[1];
        Edge {
            toward: part(self.outward),
            parallel: part(self.along),
        }
    }

    /// Concrete at both sides of a point that spreads `spread` along the side for each unit
    /// toward it, up to its line at a distance: how far it goes backward and forward, up to
    /// `spread × distance`. A corner cuts it.
    pub fn reach(&self, outline: &[Point], p: Point, distance: Real, spread: Real) -> [Real; 2] {
        // Rays p + r (outward ± spread along): the region between them.
        let half_plane = |n: Point, offset: Real| [offset - n[0] * p[0] - n[1] * p[1], n[0], n[1]];
        let mix = |a: Real, b: Real| [0, 1].map(|i| a * self.outward[i] + b * self.along[i]);
        let mut region = polygon::clip(outline, half_plane(mix(spread, -1.0), 0.0));
        region = polygon::clip(&region, half_plane(mix(spread, 1.0), 0.0));
        region = polygon::clip(&region, half_plane(mix(-1.0, 0.0), distance));
        let place = self.view(p)[0];
        let most = spread * distance;
        let mut found: [Real; 2] = [0.0; 2];
        for corner in region {
            let along = self.view(corner)[0] - place;
            found = [found[0].max(-along), found[1].max(along)];
        }
        found.map(|v: Real| if v >= most * (1.0 - SAME) { most } else { v })
    }

    /// Concrete along the side of points at a distance whose bodies overlap.
    pub fn body(&self, outline: &[Point], points: &[Point], distance: Real, spread: Real) -> Along {
        let mut beyond = [Real::INFINITY; 2];
        let mut spans = Vec::with_capacity(points.len());
        for p in points {
            let [back, front] = self.reach(outline, *p, distance, spread);
            beyond = [beyond[0].min(back), beyond[1].min(front)];
            let place = self.view(*p)[0];
            spans.push([place - back, place + front]);
        }
        let width = joined(spans).iter().map(|[a, b]| b - a).sum();
        Along { width, beyond }
    }

    /// Whether what spreads from a point toward the line meets the side itself.
    pub fn faces(&self, p: Point, spread: Real) -> bool {
        let [place, distance] = self.view(p);
        let half = spread * distance;
        distance > 0.0 && place + half > 0.0 && place - half < self.length
    }
}
