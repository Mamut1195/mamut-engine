//! Improvement of a slip surface as a polyline.
use super::search::pattern_search;
use super::{finite, invalid, not_negative, Method, Point, SlipSurface, Slope, Warning};
use engine_core::{EResult, Real};

/// Relative size, to the width of the slide, of the last step.
const LAST_STEP: Real = 1e-4;

/// How to refine a slip surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Refinement {
    /// Points of the polyline in which a circle is turned, ends included. A polyline keeps its
    /// own points.
    pub vertices: usize,
    /// Least vertical depth of the slide, m.
    pub minimum_depth: Real,
    /// Slices of each surface.
    pub slices: usize,
}

impl Default for Refinement {
    /// Ten vertices and forty slices, without least depth.
    fn default() -> Self {
        Self {
            vertices: 10,
            minimum_depth: 0.0,
            slices: 40,
        }
    }
}

/// Refined slip surface.
#[derive(Clone, Debug, PartialEq)]
pub struct Refined {
    /// The polyline.
    pub surface: SlipSurface,
    /// Its factor of safety.
    pub factor: Real,
    /// Factor of the polyline from which it started.
    pub initial: Real,
    /// Surfaces that were tried.
    pub evaluated: usize,
}

impl Slope {
    /// Moves the vertices of a slip surface, and slides its ends along the ground, while the
    /// factor of safety falls. Start from [`Slope::critical_circle`], or from a polyline through
    /// a weak layer.
    ///
    /// The surface stays concave upward, so that the mass can move, and a step is not taken if
    /// it brings a kind of [`Warning`] that the start did not have: otherwise the search ends in
    /// solutions that the ground cannot have. It finds the lowest factor near the start, not
    /// among all the surfaces.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for less than three
    /// vertices or more than 100, a method that needs an axis, a start that is not concave or is
    /// too shallow, and the errors of the start.
    pub fn refine(
        &self,
        start: &SlipSurface,
        options: &Refinement,
        method: &Method,
    ) -> EResult<Refined> {
        if matches!(method, Method::Fellenius | Method::Bishop) {
            return Err(invalid(
                "refine with Janbu, Spencer or Morgenstern-Price: the others need the axis of a \
                 circle.",
            ));
        }
        not_negative(options.minimum_depth, "least depth of the slide (m)")?;
        let points = self.vertices(start, options.vertices)?;
        let count = points.len();
        if !(3..=100).contains(&count) {
            return Err(invalid(
                "a refined surface needs between 3 and 100 vertices.",
            ));
        }
        let width = points[count - 1][0] - points[0][0];
        let gap = 0.05 * width / count as Real;
        // The ends move along the ground: only their x counts.
        let rises = points[count - 1][1] > points[0][1];
        let polyline = |at: &[Real]| -> Option<Vec<Point>> {
            let mut points: Vec<Point> = at.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
            let level = |x: Real, upper: bool| {
                let levels = self.ground.surface_at(x).ok()?;
                Some(levels[usize::from(upper)])
            };
            points[0][1] = level(points[0][0], !rises)?;
            points[count - 1][1] = level(points[count - 1][0], rises)?;
            let mut slope = Real::NEG_INFINITY;
            for p in points.windows(2) {
                let run = p[1][0] - p[0][0];
                let next = (p[1][1] - p[0][1]) / run;
                if run < gap || next < slope - 1e-9 {
                    return None;
                }
                slope = next;
            }
            Some(points)
        };
        let solve = |points: Vec<Point>| {
            let surface = SlipSurface::polyline(points)?;
            let body = self.body(&surface, options.slices)?;
            if body.depth() < options.minimum_depth {
                return Err(invalid("the start is shallower than the least depth."));
            }
            self.solve_cut(&body, &surface, options.slices, method)
        };
        let at: Vec<Real> = points.iter().flatten().copied().collect();
        let first = solve(polyline(&at).ok_or_else(|| {
            invalid("the start must be concave upward, with its vertices apart from each other.")
        })?)?;
        let known = |w: &Warning| first.warnings.iter().any(|k| w.is_like(k));
        let mut evaluated = 1;
        let mut steps = vec![0.25 * width / count as Real; at.len()];
        steps[1] = 0.0;
        steps[2 * count - 1] = 0.0;
        let (factor, at) = pattern_search(
            first.factor,
            at,
            &steps,
            LAST_STEP * width / steps[0],
            |at| {
                let Some(points) = polyline(at) else {
                    return Real::INFINITY;
                };
                evaluated += 1;
                solve(points)
                    .ok()
                    .filter(|s| s.warnings.iter().all(known))
                    .map_or(Real::INFINITY, |s| s.factor)
            },
        );
        let points = polyline(&at).ok_or_else(|| invalid("the refined surface is not valid."))?;
        Ok(Refined {
            surface: SlipSurface::polyline(points)?,
            factor: finite(factor, "factor of safety")?,
            initial: first.factor,
            evaluated,
        })
    }

    /// Points of the part of a slip surface below the ground, from left to right.
    fn vertices(&self, surface: &SlipSurface, count: usize) -> EResult<Vec<Point>> {
        // Without the crack, to have the ends at the surface.
        let mut free = self.clone();
        free.crack = None;
        let body = free.body(surface, 1)?;
        let ends = body.surface();
        let (p, q) = (ends[0], ends[ends.len() - 1]);
        let (left, right) = if p[0] < q[0] { (p, q) } else { (q, p) };
        let mut points = vec![left];
        if let Some(own) = surface.as_polyline() {
            points.extend(
                own.into_iter()
                    .filter(|r| r[0] > left[0] && r[0] < right[0]),
            );
        } else {
            let piece = surface.piece(left[0]);
            let inner = piece.split(left[0], right[0], count.clamp(2, 101) - 1);
            points.extend(inner.map(|x| [x, piece.y(x)]));
        }
        points.push(right);
        Ok(points)
    }
}
