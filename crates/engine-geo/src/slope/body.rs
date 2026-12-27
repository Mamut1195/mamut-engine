//! The mass above a slip surface, cut into vertical slices.
use super::ground::{Column, DepthFrom, PorePressure, Strength};
use super::surface::{Node, Piece};
use super::{finite, invalid, Action, Point, Pull, SlipSurface, Slope};
use crate::earth_pressure::Seismic;
use engine_core::math;
use engine_core::{EResult, Real};

/// Forces on a slice, as if they acted at the middle of its base.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Load {
    /// Downward force, N/m.
    pub vertical: Real,
    /// Force toward the toe, N/m.
    pub downhill: Real,
    /// Moment of the forces about the middle of the base, in the sense that drives the slide.
    pub moment: Real,
}

impl Load {
    /// Adds a force at `dx` uphill of the middle of the base and `dy` above it.
    fn add(&mut self, vertical: Real, downhill: Real, dx: Real, dy: Real) {
        self.vertical += vertical;
        self.downhill += downhill;
        self.moment += vertical * dx - downhill * dy;
    }

    /// This load plus `share` of another one.
    pub fn plus(self, share: Real, other: Self) -> Self {
        Self {
            vertical: self.vertical + share * other.vertical,
            downhill: self.downhill + share * other.downhill,
            moment: self.moment + share * other.moment,
        }
    }
}

/// Side of a slice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Edge {
    /// Distance uphill, along the horizontal, from a fixed origin.
    pub uphill: Real,
    /// Level of the base.
    pub base: Real,
    /// Level of the surface of the ground inside the slice.
    pub top: Real,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Slice {
    /// Region of the ground at the middle of its base.
    pub region: usize,
    /// Uphill and downhill sides.
    pub edges: [Edge; 2],
    /// Middle of the base, with the horizontal distance uphill.
    pub middle: Point,
    /// Inclination of the base there, positive when it goes down toward the toe.
    pub cosine: Real,
    pub sine: Real,
    /// Length of the base.
    pub length: Real,
    /// Cohesion over the length of the base, N/m.
    pub cohesion: Real,
    /// Pore pressure over the length of the base, N/m.
    pub pore: Real,
    /// tan φ.
    pub friction: Real,
    /// Forces that do not depend on the factor of safety.
    pub load: Load,
    /// Forces that are divided by it.
    pub passive: Load,
}

/// Mass above a slip surface, cut into slices and ready for any method. See
/// [`Slope::body`].
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    /// From the upper end to the toe.
    pub(super) slices: Vec<Slice>,
    pub(super) axis: Option<Point>,
    /// +1 if uphill is toward +x, −1 otherwise.
    pub(super) uphill: Real,
    surface: Vec<Point>,
    depth: Real,
    pulls: Vec<Pull>,
}

impl Body {
    /// Forces of the anchors that cross the slip surface, in their order.
    pub fn pulls(&self) -> &[Pull] {
        &self.pulls
    }

    /// Points where the slices meet the slip surface, from the upper end to the toe.
    pub fn surface(&self) -> &[Point] {
        &self.surface
    }

    /// Greatest vertical depth of the slip surface at those points, m.
    pub fn depth(&self) -> Real {
        self.depth
    }
}

impl Slope {
    /// Checks the water, the loads and the earthquake, as [`Self::body`] does.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for loads or water out of
    /// range.
    pub fn check(&self) -> EResult<()> {
        if let Some(w) = &self.water {
            w.check(self.ground.range(), self.ground.tolerance())?;
        }
        for s in &self.surcharges {
            s.check(self.ground.range())?;
        }
        for a in &self.anchors {
            a.check()?;
        }
        if let Some(c) = &self.crack {
            c.check()?;
        }
        if let Some(seismic) = self.seismic {
            finite(seismic.horizontal, "horizontal seismic coefficient")?;
            if finite(seismic.vertical, "vertical seismic coefficient")? >= 1.0 {
                return Err(invalid("the vertical seismic coefficient must be below 1."));
            }
        }
        self.check_consolidated()
    }

    /// Mass above a slip surface, cut into at least `slices` slices.
    ///
    /// Thirty slices give the factor of safety within about 0.1 % for a circle, and the error
    /// falls with the square of their number.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for loads or water out of
    /// range, no slices, and a slip surface that does not cut the ground, goes below it, leaves
    /// by its sides, comes out steeper than vertical, or is shallower than the crack.
    pub fn body(&self, surface: &SlipSurface, slices: usize) -> EResult<Body> {
        if !(1..=10_000).contains(&slices) {
            return Err(invalid("give between 1 and 10 000 slices."));
        }
        self.check()?;
        let tolerance = self.ground.tolerance();
        let seismic = self.seismic.unwrap_or(Seismic {
            horizontal: 0.0,
            vertical: 0.0,
        });
        let cut = Cut {
            slope: self,
            surface,
            tolerance,
        };
        let (mut span, uphill) = cut.span()?;
        if let Some(crack) = &self.crack {
            cut.crack(&mut span, uphill, crack.depth)?;
        }
        cut.check_ends(span, uphill)?;
        let mut xs = cut.slices(span, slices);
        if uphill > 0.0 {
            xs.reverse();
        }
        let mut result = Vec::with_capacity(xs.len() - 1);
        for pair in xs.windows(2) {
            result.push(cut.slice([pair[0], pair[1]], uphill, seismic)?);
        }
        cut.standing_water_on_faces(&mut result, span, uphill);
        cut.crack_water(&mut result);
        let pulls = cut.anchors(&mut result, uphill);
        for s in &result {
            for v in [
                s.load.vertical,
                s.load.downhill,
                s.load.moment,
                s.cohesion,
                s.pore,
            ] {
                finite(v, "force on a slice (N/m)")?;
            }
        }
        let mut points = Vec::with_capacity(xs.len());
        points.push([xs[0], result[0].edges[0].base]);
        points.extend(
            result
                .iter()
                .map(|s| [uphill * s.edges[1].uphill, s.edges[1].base]),
        );
        let depth = result
            .iter()
            .flat_map(|s| s.edges)
            .fold(0.0, |d: Real, e| d.max(e.top - e.base));
        Ok(Body {
            slices: result,
            axis: surface.axis().map(|a| [uphill * a[0], a[1]]),
            uphill,
            surface: points,
            depth,
            pulls,
        })
    }
}

/// A slip surface through a slope.
struct Cut<'a> {
    slope: &'a Slope,
    surface: &'a SlipSurface,
    tolerance: Real,
}

impl Cut<'_> {
    /// Parts of the slip surface that lie at least `depth` below the ground, from left to right.
    fn below(&self, depth: Real) -> Vec<[Real; 2]> {
        let mut parts: Vec<[Real; 2]> = Vec::new();
        let [first, last] = self.surface.range();
        let mut cuts = Vec::new();
        for c in self.slope.ground.columns() {
            let (left, right) = (c.left.max(first), c.right.min(last));
            if right <= left {
                continue;
            }
            let top = c.surface();
            cuts.clear();
            cuts.push(left);
            self.surface.crossings(
                [c.left, top.at_left - depth],
                c.slope(top),
                left,
                right,
                &mut cuts,
            );
            cuts.push(right);
            for pair in cuts.windows(2) {
                let x = 0.5 * (pair[0] + pair[1]);
                if c.at(top, x) - depth <= self.surface.piece(x).y(x) {
                    continue;
                }
                match parts.last_mut() {
                    Some(part) if part[1] == pair[0] => part[1] = pair[1],
                    _ => parts.push([pair[0], pair[1]]),
                }
            }
        }
        parts.retain(|p| p[1] - p[0] > self.tolerance);
        parts
    }

    /// Ends of the part with the largest area, and the sense of uphill.
    fn span(&self) -> EResult<([Real; 2], Real)> {
        let mut best: Option<([Real; 2], Real, Real)> = None;
        for part in self.below(0.0) {
            // Area, and its product by the slope of the base, whose sign is that of the drive.
            let (mut area, mut drive) = (0.0, 0.0);
            for c in self.slope.ground.columns() {
                for piece in self.surface.pieces() {
                    let [from, to] = piece.range();
                    let left = c.left.max(from).max(part[0]);
                    let right = c.right.min(to).min(part[1]);
                    if right > left {
                        let (_, _, nodes) = piece.nodes(left, right);
                        let run = piece.y(right) - piece.y(left);
                        for n in nodes {
                            area += (c.at(c.surface(), n.x) - n.y) * n.dx;
                        }
                        let middle = 0.5 * (left + right);
                        drive += (c.at(c.surface(), middle) - piece.y(middle)) * run;
                    }
                }
            }
            if best.is_none_or(|b| area > b.1) {
                best = Some((part, area, drive));
            }
        }
        let Some((part, _, drive)) = best else {
            return Err(invalid("the slip surface does not pass below the ground."));
        };
        let [a, b] = part.map(|x| self.surface.piece(x).y(x));
        let rise = if (b - a).abs() > self.tolerance {
            b - a
        } else {
            drive
        };
        if rise == 0.0 {
            return Err(invalid(
                "the mass is symmetric and has no side toward which to slide.",
            ));
        }
        Ok((part, rise.signum()))
    }

    /// Moves the upper end to where the ground is as deep as the crack.
    fn crack(&self, span: &mut [Real; 2], uphill: Real, depth: Real) -> EResult<()> {
        let parts = self.below(depth);
        let mut inside = parts
            .iter()
            .filter(|p| p[1] > span[0] && p[0] < span[1])
            .copied();
        let part = if uphill > 0.0 {
            inside.next_back()
        } else {
            inside.next()
        };
        let part = part.ok_or_else(|| {
            invalid("the crack is deeper than the slip surface; reduce its depth.")
        })?;
        if uphill > 0.0 {
            span[1] = part[1];
        } else {
            span[0] = part[0];
        }
        Ok(())
    }

    fn check_ends(&self, span: [Real; 2], uphill: Real) -> EResult<()> {
        let sides = self.slope.ground.range();
        let limits = self.surface.range();
        for (i, x) in span.into_iter().enumerate() {
            let cracked = self.slope.crack.is_some() && (i == 1) == (uphill > 0.0);
            let y = self.surface.piece(x).y(x);
            // The lowest level: on a vertical face the surface may come out at any height.
            let depth = self.slope.ground.surface_at(x)?[0] - y;
            if cracked || depth <= 1e3 * self.tolerance {
                continue;
            }
            if (x - sides[i]).abs() <= self.tolerance {
                return Err(invalid(format!(
                    "the slip surface leaves by the side of the ground at x = {x} m; extend the \
                     regions."
                )));
            }
            if (x - limits[i]).abs() <= self.tolerance {
                return Err(invalid(format!(
                    "the slip surface ends inside the ground at x = {x} m: extend the polyline, \
                     lower the center of the circle, or add a crack."
                )));
            }
        }
        Ok(())
    }

    /// Sides of the slices from left to right: where something changes, and in between at
    /// distances along the base that give at least `count` slices.
    fn slices(&self, span: [Real; 2], count: usize) -> Vec<Real> {
        let [first, last] = span;
        let mut xs = vec![first, last];
        for piece in self.surface.pieces() {
            xs.extend(piece.range());
        }
        for s in &self.slope.surcharges {
            xs.extend([s.from, s.to]);
        }
        for c in self.slope.ground.columns() {
            let (left, right) = (c.left.max(first), c.right.min(last));
            if right <= left {
                continue;
            }
            xs.extend([left, right]);
            for s in &c.strata {
                let through = [c.left, s.bottom.at_left];
                self.surface
                    .crossings(through, c.slope(s.bottom), left, right, &mut xs);
            }
            let before = self.slope.consolidated.as_ref();
            let before = before.and_then(|c| c.water.as_ref());
            let waters = self.slope.water.iter().chain(before);
            for w in waters.flat_map(|water| water.line.windows(2)) {
                let (from, to) = (w[0][0].max(left), w[1][0].min(right));
                if to <= from {
                    continue;
                }
                xs.extend([from, to]);
                let slope = (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]);
                self.surface.crossings(w[0], slope, from, to, &mut xs);
                let lines = c.strata.iter().map(|s| s.top).chain([c.floor()]);
                for line in lines {
                    let own = c.slope(line);
                    let gap = line.at_left + own * (w[0][0] - c.left) - w[0][1];
                    let x = w[0][0] + gap / (slope - own);
                    if x > from && x < to {
                        xs.push(x);
                    }
                }
            }
        }
        xs.retain(|x| *x >= first && *x <= last);
        xs.sort_by(Real::total_cmp);
        // The ends must stay as they are.
        let mut kept: Vec<Real> = Vec::with_capacity(xs.len());
        for x in xs {
            if kept.last().is_none_or(|k| x - k > self.tolerance) {
                kept.push(x);
            }
        }
        if kept.len() > 1 {
            kept.pop();
        }
        kept.push(last);
        let length = |a: Real, b: Real| self.piece_between(a, b).length(a, b);
        let total: Real = kept.windows(2).map(|p| length(p[0], p[1])).sum();
        let mut all = vec![first];
        for pair in kept.windows(2) {
            let share = length(pair[0], pair[1]) / total * count as Real;
            let n = (share.ceil() as usize).clamp(1, count);
            all.extend(
                self.piece_between(pair[0], pair[1])
                    .split(pair[0], pair[1], n),
            );
            all.push(pair[1]);
        }
        all
    }

    fn piece_between(&self, a: Real, b: Real) -> &Piece {
        self.surface.piece(0.5 * (a + b))
    }

    fn column(&self, x: Real) -> &Column {
        let columns = self.slope.ground.columns();
        let i = columns.partition_point(|c| c.left <= x);
        &columns[i.max(1) - 1]
    }

    /// Slice between two `x`, the uphill one first.
    fn slice(&self, sides: [Real; 2], uphill: Real, seismic: Seismic) -> EResult<Slice> {
        let [up, down] = sides;
        let (left, right) = (up.min(down), up.max(down));
        let piece = self.piece_between(left, right);
        let (middle, tangent, nodes) = piece.nodes(left, right);
        let c = self.column(middle[0]);
        let base_of = |x: Real, y: Real| {
            c.strata
                .iter()
                .rposition(|s| y >= c.at(s.bottom, x) - self.tolerance)
        };
        let Some(base) = base_of(middle[0], middle[1]) else {
            return Err(invalid(format!(
                "the slip surface goes below the ground given at x = {} m; make it shallower or \
                 add the soil that is there.",
                middle[0]
            )));
        };
        let soil = self.slope.ground.regions()[c.strata[base].region].soil;
        let surcharge: Real = self
            .slope
            .surcharges
            .iter()
            .filter(|s| s.from < middle[0] && middle[0] < s.to)
            .map(|s| s.pressure)
            .sum();
        let mut load = Load::default();
        let (mut cohesion, mut pore, mut length) = (0.0, 0.0, 0.0);
        for n in nodes {
            let dx = uphill * (n.x - middle[0]);
            let top = c.at(c.surface(), n.x);
            let level = self.slope.water.as_ref().map(|w| w.at(n.x).0);
            let (weight, moment) = self.weight(c, &n, level);
            let vertical = weight * (1.0 - seismic.vertical) + surcharge;
            load.add(vertical * n.dx, 0.0, dx, 0.0);
            // The horizontal inertia acts at the height of each weight.
            let inertia = seismic.horizontal * n.dx;
            load.downhill += inertia * weight;
            load.moment -= inertia * (moment - weight * middle[1]);
            if let (Some(w), Some(level)) = (&self.slope.water, level) {
                let pressure = w.unit_weight * (level - top).max(0.0) * n.dx;
                let toward_right = pressure * c.slope(c.surface());
                load.add(pressure, -uphill * toward_right, dx, top - middle[1]);
            }
            length += n.ds;
            pore += n.ds
                * match soil.pore_pressure {
                    PorePressure::None => 0.0,
                    PorePressure::Ratio(ratio) => ratio * weight,
                    PorePressure::Water => self
                        .slope
                        .water
                        .as_ref()
                        .map_or(0.0, |w| w.pore_pressure(n.x, n.y)),
                };
            cohesion += n.ds
                * match soil.strength {
                    Strength::MohrCoulomb { cohesion, .. } => cohesion,
                    Strength::Undrained {
                        strength,
                        gradient,
                        from,
                    } => {
                        let depth = match from {
                            DepthFrom::Surface => top - n.y,
                            DepthFrom::RegionTop => c.at(c.strata[base].top, n.x) - n.y,
                            DepthFrom::Level(y) => y - n.y,
                        };
                        let value = strength + gradient * depth;
                        if value < 0.0 {
                            return Err(invalid(format!(
                                "the undrained strength is negative at x = {}, y = {} m; change \
                                 its gradient or its origin.",
                                n.x, n.y
                            )));
                        }
                        value
                    }
                };
        }
        let edge = |x: Real| Edge {
            uphill: uphill * x,
            base: piece.y(x),
            top: c.at(c.surface(), x),
        };
        Ok(Slice {
            region: c.strata[base].region,
            edges: [edge(up), edge(down)],
            middle: [uphill * middle[0], middle[1]],
            cosine: tangent[0],
            sine: uphill * tangent[1],
            length,
            cohesion,
            pore,
            friction: match soil.strength {
                Strength::MohrCoulomb { friction_angle, .. } => math::tan(friction_angle),
                Strength::Undrained { .. } => 0.0,
            },
            load,
            passive: Load::default(),
        })
    }

    /// Weight above a point of the base per unit of width, and its first moment about `y = 0`.
    fn weight(&self, c: &Column, n: &Node, water: Option<Real>) -> (Real, Real) {
        let (mut weight, mut moment) = (0.0, 0.0);
        // What does not drain keeps the water that it had.
        let kept = self.slope.consolidated.as_ref();
        let before = kept.and_then(|c| Some((c, c.water.as_ref()?.at(n.x).0)));
        for s in c.strata.iter().rev() {
            let (low, high) = (c.at(s.bottom, n.x).max(n.y), c.at(s.top, n.x));
            if high <= low {
                continue;
            }
            let soil = &self.slope.ground.regions()[s.region].soil;
            let mut level = water;
            if let Some((_, old)) = before.filter(|(c, _)| c.undrained[s.region].is_some()) {
                level = Some(level.map_or(old, |w| w.max(old)));
            }
            let split = level.map_or(low, |w| w.clamp(low, high));
            for (from, to, unit) in [
                (low, split, soil.saturated_unit_weight),
                (split, high, soil.unit_weight),
            ] {
                let part = unit * (to - from);
                weight += part;
                moment += part * 0.5 * (from + to);
            }
        }
        (weight, moment)
    }

    /// Pushes of the standing water on the vertical faces of the ground, which no slice sees.
    fn standing_water_on_faces(&self, slices: &mut [Slice], span: [Real; 2], uphill: Real) {
        let Some(water) = &self.slope.water else {
            return;
        };
        for pair in self.slope.ground.columns().windows(2) {
            let x = pair[0].right;
            if x < span[0] || x > span[1] {
                continue;
            }
            let (left, right) = (pair[0].surface().at_right, pair[1].surface().at_left);
            // The slice behind the face has it as one of its sides.
            let inward = (right - left).signum();
            let Some(slice) = slices.iter_mut().find(|s| {
                let i = usize::from(inward * uphill > 0.0);
                (uphill * s.edges[i].uphill - x).abs() <= self.tolerance
            }) else {
                continue;
            };
            let level = water.at(x).0;
            let base = self.surface.piece(x).y(x);
            let (low, high) = (left.min(right).max(base), left.max(right).min(level));
            if high <= low {
                continue;
            }
            // Trapezoid of pressure between the two levels.
            let (p, q) = (
                water.unit_weight * (level - low),
                water.unit_weight * (level - high),
            );
            let force = 0.5 * (p + q) * (high - low);
            let height = low + (high - low) * (p + 2.0 * q) / (3.0 * (p + q));
            slice
                .load
                .add(0.0, -uphill * inward * force, 0.0, height - slice.middle[1]);
        }
    }

    /// Push of the water in the crack on the uppermost slice.
    fn crack_water(&self, slices: &mut [Slice]) {
        if let Some(crack) = &self.slope.crack {
            let slice = &mut slices[0];
            let force = 0.5 * crack.water_unit_weight * crack.water * crack.water;
            let height = slice.edges[0].base + crack.water / 3.0 - slice.middle[1];
            slice.load.add(0.0, force, 0.0, height);
        }
    }

    /// Pulls of the anchors, on the slice whose base they cross.
    fn anchors(&self, slices: &mut [Slice], uphill: Real) -> Vec<Pull> {
        let mut pulls = Vec::new();
        for (anchor, a) in self.slope.anchors.iter().enumerate() {
            let length = a.length();
            let direction = [
                (a.end[0] - a.head[0]) / length,
                (a.end[1] - a.head[1]) / length,
            ];
            // Last point, from the head, where it goes from above the slip surface to below.
            let mut place: Option<(Real, Point)> = None;
            for piece in self.surface.pieces() {
                for s in crossings_along(piece, a.head, direction, length) {
                    let p = [a.head[0] + s * direction[0], a.head[1] + s * direction[1]];
                    if place.is_none_or(|(best, _)| s > best) {
                        place = Some((s, p));
                    }
                }
            }
            let holds = |x: Real, s: &Slice| {
                let (p, q) = (s.edges[0].uphill, s.edges[1].uphill);
                uphill * x <= p && uphill * x >= q
            };
            // The head must be in the mass, or on its face.
            let inside = slices.iter().any(|s| {
                holds(a.head[0], s) && {
                    let x = a.head[0];
                    a.head[1] >= self.surface.piece(x).y(x) - self.tolerance
                }
            });
            let Some((s, p)) = place.filter(|_| inside) else {
                continue;
            };
            let Some(slice) = slices.iter_mut().find(|s| holds(p[0], s)) else {
                continue;
            };
            let beyond = length - s;
            let (force, limit) = a.available(beyond);
            pulls.push(Pull {
                anchor,
                force,
                limit,
                beyond,
            });
            let load = match a.action {
                Action::Active => &mut slice.load,
                Action::Passive => &mut slice.passive,
            };
            load.add(
                -force * direction[1],
                -uphill * force * direction[0],
                uphill * p[0] - slice.middle[0],
                p[1] - slice.middle[1],
            );
        }
        pulls
    }
}

/// Distances from `head`, up to `length`, where a line goes from above a piece to below it.
fn crossings_along(piece: &Piece, head: Point, direction: Point, length: Real) -> Vec<Real> {
    let roots: Vec<Real> = match *piece {
        Piece::Arc { center, radius } => {
            // Going out of the circle is the larger root.
            let r = [head[0] - center[0], head[1] - center[1]];
            let b = r[0] * direction[0] + r[1] * direction[1];
            let root = b * b - (r[0] * r[0] + r[1] * r[1] - radius * radius);
            if root < 0.0 {
                return Vec::new();
            }
            let s = -b + math::sqrt(root);
            vec![s]
                .into_iter()
                .filter(|s| r[1] + s * direction[1] <= 0.0)
                .collect()
        }
        Piece::Segment { from, to } => {
            let d = [to[0] - from[0], to[1] - from[1]];
            // Positive when it goes down through the segment.
            let across = direction[0] * d[1] - direction[1] * d[0];
            if across <= 0.0 {
                return Vec::new();
            }
            let r = [from[0] - head[0], from[1] - head[1]];
            let s = (r[0] * d[1] - r[1] * d[0]) / across;
            let x = head[0] + s * direction[0];
            vec![s]
                .into_iter()
                .filter(|_| x >= from[0] && x <= to[0])
                .collect()
        }
    };
    roots
        .into_iter()
        .filter(|s| (0.0..=length).contains(s))
        .collect()
}
