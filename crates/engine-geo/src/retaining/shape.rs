//! Areas of convex shapes in the section of the wall, and their part on one side of a line.
use crate::footing::Point;
use engine_core::Real;

/// Area of a shape and its first moments, or its weight and theirs.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Area {
    pub size: Real,
    /// `∫x`.
    pub x: Real,
    /// `∫y`.
    pub y: Real,
}

impl Area {
    /// Of a counterclockwise polygon; zero for one that clipping left empty.
    pub fn of(polygon: &[Point]) -> Self {
        let mut area = Self::default();
        let Some(&o) = polygon.first() else {
            return area;
        };
        // Triangles from the first vertex, so that far axes lose no digits.
        for pair in polygon[1..].windows(2) {
            let (p, q) = (pair[0], pair[1]);
            let size = ((p[0] - o[0]) * (q[1] - o[1]) - (q[0] - o[0]) * (p[1] - o[1])) / 2.0;
            area.size += size;
            area.x += size * (o[0] + p[0] + q[0]) / 3.0;
            area.y += size * (o[1] + p[1] + q[1]) / 3.0;
        }
        area
    }

    fn times(self, factor: Real) -> Self {
        Self {
            size: self.size * factor,
            x: self.x * factor,
            y: self.y * factor,
        }
    }
}

/// Convex shape of one material.
#[derive(Clone, Debug)]
pub(super) struct Body {
    /// Counterclockwise.
    pub shape: Vec<Point>,
    pub unit_weight: Real,
}

impl Body {
    /// Its weight with the first moments, or that of its part where `f ≥ 0`; see [`clip`].
    pub fn weight(&self, part: Option<[Real; 3]>) -> Area {
        let area = match part {
            Some(f) => Area::of(&clip(&self.shape, f)),
            None => Area::of(&self.shape),
        };
        area.times(self.unit_weight)
    }
}

/// Weight of several bodies, or of their parts where `f ≥ 0`.
pub(super) fn weigh(bodies: &[Body], part: Option<[Real; 3]>) -> Area {
    bodies.iter().fold(Area::default(), |mut sum, body| {
        let w = body.weight(part);
        sum.size += w.size;
        sum.x += w.x;
        sum.y += w.y;
        sum
    })
}

/// Part of a convex polygon where `f₀ + f₁x + f₂y ≥ 0`.
pub(super) fn clip(polygon: &[Point], f: [Real; 3]) -> Vec<Point> {
    let value = |p: Point| f[0] + f[1] * p[0] + f[2] * p[1];
    let mut kept = Vec::with_capacity(polygon.len() + 1);
    for (i, &p) in polygon.iter().enumerate() {
        let q = polygon[(i + 1) % polygon.len()];
        let (a, b) = (value(p), value(q));
        if a >= 0.0 {
            kept.push(p);
        }
        if (a < 0.0) != (b < 0.0) {
            let t = a / (a - b);
            kept.push([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
        }
    }
    kept
}
