//! Strength of a section: demand against capacity, moment at an axial force, and curves.
use super::integral::{Forces, Turned};
use super::limits::{Plane, Reduction, StrainLimits};
use super::local::WallCheck;
use super::parts::Section;
use super::root::{narrow, Sample};
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};
use std::f64::consts::PI;

/// Relative size of a force that counts as zero.
const ZERO: Real = 1e-12;
/// Directions tried when the search from the direction of the demand finds none.
const FALLBACK_ANGLES: usize = 72;
/// Angles and limit planes of the grid of the last resort.
const GRID: [usize; 2] = [90, 60];
/// Points of a cell from which Newton starts, as shares of its sides.
const STARTS: [[Real; 2]; 5] = [[0.5, 0.5], [0.1, 0.1], [0.9, 0.1], [0.1, 0.9], [0.9, 0.9]];

/// Point of the strength surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrengthPoint {
    /// Reduced strength `[axial, My, Mz]`, N and N·m.
    pub force: [Real; 3],
    /// Reduction factor already in `force`.
    pub factor: Real,
    /// Direction of the most compressed face from the origin, rad from +y toward +z. The
    /// neutral axis is perpendicular to it.
    pub angle: Real,
    /// Strain of the most compressed face of the outline, negative in compression.
    pub face_strain: Real,
    /// Strain of the bar, or profile, farthest from that face, positive in tension. It does
    /// not count the strain that it had before the section worked.
    pub bar_strain: Real,
    /// Whether the compression cap governs instead of the strains.
    pub capped: bool,
    /// Strain at the origin, κy, and κz of the section, 1/m: `ε = ε0 + κy z − κz y`.
    pub strains: [Real; 3],
}

/// Reinforced concrete section ready to give its strength.
#[derive(Clone, Debug)]
pub struct SectionStrength {
    section: Section,
    limits: StrainLimits,
    reduction: Reduction,
    /// Forces in pure tension and uniform compression, the same for every angle.
    poles: [Forces; 2],
    size: Real,
}

/// Forces and limit parameter of one evaluation.
type At = (Forces, Real);

impl SectionStrength {
    /// Applies limits and a reduction to a section. Moments are taken about its origin;
    /// [`Section::centered`] puts it at the centroid.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a section without bars.
    pub fn new(section: Section, limits: StrainLimits, reduction: Reduction) -> EResult<Self> {
        let section = section.checked()?;
        let (limits, reduction) = (limits.checked()?, reduction.checked()?);
        let size = {
            let seen = [0.0, PI / 2.0].map(|angle| Turned::new(&section, angle).height);
            seen[0].max(seen[1])
        };
        let mut strength = Self {
            section,
            limits,
            reduction,
            poles: [[0.0; 3]; 2],
            size,
        };
        let mut turned = strength.turned(0.0);
        let poles = [0.0, StrainLimits::END].map(|t| strength.at(&mut turned, t).0);
        for value in poles.iter().flatten() {
            finite(*value, "section force")?;
        }
        if poles[0][0] <= 0.0 || poles[1][0] >= 0.0 {
            return Err(invalid(
                "The section needs strength in both tension and compression.",
            ));
        }
        strength.poles = poles;
        Ok(strength)
    }

    /// The same section and limits without their reduction.
    ///
    /// # Errors
    /// Those of [`Self::new`].
    pub fn unreduced(&self) -> EResult<Self> {
        Self::new(self.section.clone(), self.limits, Reduction::none())
    }

    /// Resultant of the bars in tension at a point of this section, N, without its factor.
    pub fn bar_tension(&self, point: &StrengthPoint) -> Real {
        let turned = self.turned(point.angle);
        let slope = (point.bar_strain - point.face_strain) / turned.bar_depth;
        let states = turned.bar_states(Plane {
            top: point.face_strain,
            slope,
        });
        let bars = self.section.bars().zip(states);
        bars.map(|(bar, [_, stress])| bar.area * stress.max(0.0))
            .sum()
    }

    /// Walls of the profiles that are compressed at a point of this section, with the part of
    /// each one that works.
    pub fn walls(&self, point: &StrengthPoint) -> Vec<WallCheck> {
        self.section.walls(point.strains, true)
    }

    /// The section it was built from.
    pub fn section(&self) -> &Section {
        &self.section
    }

    /// Reduced strength in pure tension, N.
    pub fn pure_tension(&self) -> Real {
        self.poles[0][0] * self.pole_factor(0.0)
    }

    /// Reduced strength in uniform compression with its cap, N, negative.
    pub fn pure_compression(&self) -> Real {
        self.cap()
    }

    /// Demand divided by strength when the three forces grow together: up to 1 it resists.
    ///
    /// # Errors
    /// As [`Self::strength_along`].
    pub fn utilization(&self, demand: [Real; 3]) -> EResult<Real> {
        let Some(point) = self.strength_along(demand)? else {
            return Ok(0.0);
        };
        Ok(self.norm(demand) / self.norm(point.force))
    }

    /// Strength reached by scaling `[axial, My, Mz]`; `None` for a demand of zero.
    ///
    /// # Errors
    /// `ENG-E-0008` for nonfinite forces and `ENG-E-0007` if the search finds no strength.
    pub fn strength_along(&self, demand: [Real; 3]) -> EResult<Option<StrengthPoint>> {
        for value in demand {
            finite(value, "demand")?;
        }
        let norm = self.norm(demand);
        if norm == 0.0 {
            return Ok(None);
        }
        let ray = demand.map(|v| v / norm);
        let (angle, (force, t)) = self.on_ray(ray)?;
        let mut point = self.point(angle, t, force);
        // The search ends on the ray to rounding; the point is put exactly on it.
        let mut along = self.norm(point.force);
        if ray[0] < 0.0 && along * ray[0] < self.cap() {
            along = self.cap() / ray[0];
            point.capped = true;
        }
        point.force = ray.map(|v| v * along);
        Ok(Some(point))
    }

    /// Bending strength about the axis of `[My, Mz]` with a fixed axial force, for example a
    /// demand or the direction of a plastic hinge.
    ///
    /// `None` when the section does not resist the axial force, or resists it only with
    /// moment in other directions. With a reduction, the axial force is the reduced one.
    ///
    /// # Errors
    /// `ENG-E-0008` for nonfinite values and `ENG-E-0010` for a direction of zero.
    pub fn moment_strength(
        &self,
        axial: Real,
        direction: [Real; 2],
    ) -> EResult<Option<StrengthPoint>> {
        finite(axial, "axial force (N)")?;
        finite(direction[0], "direction")?;
        finite(direction[1], "direction")?;
        let norm = math::hypot(direction[0], direction[1]);
        if norm == 0.0 {
            return Err(invalid("The direction of the moment cannot be zero."));
        }
        if axial <= self.cap() || axial >= self.pure_tension() {
            return Ok(None);
        }
        let d = direction.map(|v| v / norm);
        let found = self.search(d, |turned| Some(self.with_axial(turned, axial)));
        let found = found.or_else(|| {
            self.on_grid(|force| {
                [
                    force[0] - axial,
                    (force[2] * d[0] - force[1] * d[1]) / self.size,
                    force[1] * d[0] + force[2] * d[1],
                ]
            })
        });
        Ok(found.map(|(angle, (force, t))| self.point(angle, t, force)))
    }

    /// Strength with a fixed axial force when the section can only bend toward one direction,
    /// as a wall held by the floors. An asymmetric section then has moment about both axes.
    ///
    /// `angle` is that of the compressed face, as in [`Self::curve`]. `None` when the section
    /// does not resist the axial force. With a reduction, the axial force is the reduced one.
    ///
    /// # Errors
    /// `ENG-E-0008` for nonfinite values.
    pub fn strength_toward(&self, axial: Real, angle: Real) -> EResult<Option<StrengthPoint>> {
        finite(axial, "axial force (N)")?;
        finite(angle, "angle (rad)")?;
        if axial <= self.cap() || axial >= self.pure_tension() {
            return Ok(None);
        }
        let (force, t) = self.with_axial(&mut self.turned(angle), axial);
        Ok(Some(self.point(angle, t, force)))
    }

    /// Depth from the most compressed face to the neutral axis at a point of this section, m,
    /// up to its height in that direction.
    pub fn compression_depth(&self, point: &StrengthPoint) -> Real {
        let turned = self.turned(point.angle);
        let [face, bar] = [point.face_strain, point.bar_strain];
        if face >= 0.0 {
            return 0.0;
        }
        if bar <= face {
            return turned.height;
        }
        (turned.bar_depth * face / (face - bar)).min(turned.height)
    }

    /// Height of the outline along a direction from +y toward +z, m.
    pub fn height(&self, angle: Real) -> Real {
        self.turned(angle).height
    }

    /// Interaction curve for one direction of compression, from pure tension to compression.
    ///
    /// `angle` goes from +y toward +z, rad: 0 compresses the +y face and gives `Mz` positive.
    /// Beyond the cap, the axial force stays at the cap.
    ///
    /// # Errors
    /// `ENG-E-0008` for a nonfinite angle and `ENG-E-0010` for fewer than two points.
    pub fn curve(&self, angle: Real, points: usize) -> EResult<Vec<StrengthPoint>> {
        finite(angle, "angle (rad)")?;
        if points < 2 {
            return Err(invalid("A curve needs at least two points."));
        }
        let mut turned = self.turned(angle);
        Ok((0..points)
            .map(|i| {
                let t = StrainLimits::END * i as Real / (points - 1) as Real;
                let (force, _) = self.at(&mut turned, t);
                let mut point = self.point(angle, t, force);
                if point.force[0] < self.cap() {
                    point.force[0] = self.cap();
                    point.capped = true;
                }
                point
            })
            .collect())
    }

    /// Unreduced forces and limit parameter where the reduced axial force is `axial`.
    fn with_axial(&self, turned: &mut Turned<'_>, axial: Real) -> At {
        let mut eval = |t: Real| {
            let (force, _) = self.at(turned, t);
            let factor = self.factor(turned, t);
            Sample {
                x: t,
                f: force[0] * factor - axial,
                value: (force, t),
            }
        };
        let ends = [eval(0.0), eval(StrainLimits::END)];
        let tolerance = 1e-13 * (self.poles[0][0] - self.poles[1][0]);
        blend(narrow(ends[0], ends[1], tolerance, eval))
    }

    /// Angle and unreduced forces where a ray of unit norm leaves the section strength.
    fn on_ray(&self, ray: [Real; 3]) -> EResult<(Real, At)> {
        let [n, my, mz] = ray;
        let scale = self.poles[0][0] - self.poles[1][0];
        // Moments are measured from the line to the pole on that side. It is a linear change,
        // so rays stay rays, and a pure compression meets its pole even off center.
        let pole = match n {
            n if n > 0.0 => Some(0),
            n if n < 0.0 => Some(1),
            _ => None,
        };
        let shift = pole.map_or([0.0; 2], |i| {
            let p: Forces = self.poles[i];
            [p[1] / p[0], p[2] / p[0]]
        });
        let shifted = |f: Forces| [f[1] - f[0] * shift[0], f[2] - f[0] * shift[1]];
        let m = shifted([n, my, mz]);
        let size = math::hypot(m[0], m[1]);
        if let (Some(i), true) = (pole, size <= ZERO * self.size) {
            let t = if i == 0 { 0.0 } else { StrainLimits::END };
            return Ok((0.0, (self.poles[i], t)));
        }
        let d = m.map(|v| v / size);
        let sheared = |f: Forces| {
            let m = shifted(f);
            [f[0], m[0], m[1]]
        };
        let found = self.search_with(d, sheared, |turned| {
            let mut eval = |t: Real| {
                let (force, _) = self.at(turned, t);
                let m = shifted(force);
                Sample {
                    x: t,
                    f: force[0] * size - (m[0] * d[0] + m[1] * d[1]) * n,
                    value: (force, t),
                }
            };
            let mut ends = [eval(0.0), eval(StrainLimits::END)];
            let tolerance = 1e-13 * scale * (size + n.abs() * self.size);
            // An asymmetric section can have the pole of the other side beyond the ray; then
            // the search starts where the axial force is zero.
            let wrong = [ends[0].f < 0.0, ends[1].f > 0.0];
            if wrong[0] || wrong[1] {
                let by_axial = |s: Sample<At>| Sample {
                    f: s.value.0[0],
                    ..s
                };
                let [zero, _] = narrow(by_axial(ends[0]), by_axial(ends[1]), 1e-13 * scale, |t| {
                    by_axial(eval(t))
                });
                let start = eval(zero.x);
                if wrong[0] && n < 0.0 && start.f > 0.0 {
                    ends[0] = start;
                } else if wrong[1] && n > 0.0 && start.f < 0.0 {
                    ends[1] = start;
                } else {
                    return None;
                }
            }
            Some(blend(narrow(ends[0], ends[1], tolerance, eval)))
        });
        let found = found.or_else(|| {
            let largest = size.max(n.abs() * self.size);
            self.on_grid(|force| {
                let m = shifted(force);
                let along = m[0] * d[0] + m[1] * d[1];
                [
                    (force[0] * size - along * n) / largest,
                    (m[1] * d[0] - m[0] * d[1]) / self.size,
                    force[0] * n + along * size / (self.size * self.size),
                ]
            })
        });
        found.ok_or_else(|| {
            EngineError::new(
                "ENG-E-0007",
                "The search found no strength in the direction of the demand.",
            )
        })
    }

    /// Last resort for very asymmetric sections, where one angle can hold two answers and the
    /// nested search follows the wrong one: looks at angle and limit plane together.
    ///
    /// `residual` takes reduced forces and gives two that must vanish and one that must be
    /// positive. Newton starts from the cells of a grid where both change sign.
    fn on_grid(&self, residual: impl Fn(Forces) -> [Real; 3]) -> Option<(Real, At)> {
        let scale = self.poles[0][0] - self.poles[1][0];
        let steps = [
            2.0 * PI / GRID[0] as Real,
            StrainLimits::END / GRID[1] as Real,
        ];
        let rows: Vec<Vec<[Real; 3]>> = (0..=GRID[0])
            .map(|i| {
                let mut turned = self.turned(i as Real * steps[0]);
                (0..=GRID[1])
                    .map(|j| {
                        let t = j as Real * steps[1];
                        let factor = self.factor(&turned, t);
                        residual(self.at(&mut turned, t).0.map(|v| v * factor))
                    })
                    .collect()
            })
            .collect();
        for (i, pair) in rows.windows(2).enumerate() {
            for j in 0..GRID[1] {
                let corners = [pair[0][j], pair[0][j + 1], pair[1][j], pair[1][j + 1]];
                let changes = |k: usize| {
                    corners.iter().any(|c| c[k] <= 0.0) && corners.iter().any(|c| c[k] >= 0.0)
                };
                if !(changes(0) && changes(1) && corners.iter().any(|c| c[2] > 0.0)) {
                    continue;
                }
                for [a, b] in STARTS {
                    let start = [(i as Real + a) * steps[0], (j as Real + b) * steps[1]];
                    let found = self.newton(&residual, start, steps, 1e-11 * scale);
                    if found.is_some() {
                        return found;
                    }
                }
            }
        }
        None
    }

    /// Newton with differences, shortened until the residual decreases.
    fn newton(
        &self,
        residual: &impl Fn(Forces) -> [Real; 3],
        mut x: [Real; 2],
        steps: [Real; 2],
        tolerance: Real,
    ) -> Option<(Real, At)> {
        let eval = |x: [Real; 2]| {
            let mut turned = self.turned(x[0]);
            let factor = self.factor(&turned, x[1]);
            let at = self.at(&mut turned, x[1]);
            (residual(at.0.map(|v| v * factor)), at)
        };
        let size = |r: [Real; 3]| math::hypot(r[0], r[1]);
        let (mut r, mut at) = eval(x);
        for _ in 0..60 {
            if size(r) <= tolerance {
                return (r[2] > 0.0).then_some((x[0], at));
            }
            let h = [1e-7, if x[1] > 1.0 { -1e-7 } else { 1e-7 }];
            let (a, b) = (eval([x[0] + h[0], x[1]]).0, eval([x[0], x[1] + h[1]]).0);
            let j = [
                [(a[0] - r[0]) / h[0], (b[0] - r[0]) / h[1]],
                [(a[1] - r[1]) / h[0], (b[1] - r[1]) / h[1]],
            ];
            let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
            if det == 0.0 {
                return None;
            }
            let step = [
                (r[1] * j[0][1] - r[0] * j[1][1]) / det,
                (r[0] * j[1][0] - r[1] * j[0][0]) / det,
            ];
            let longest = (step[0] / steps[0]).abs().max((step[1] / steps[1]).abs());
            let mut share = 1.0 / longest.max(1.0);
            loop {
                let next = [
                    x[0] + share * step[0],
                    (x[1] + share * step[1]).clamp(0.0, StrainLimits::END),
                ];
                let (tried, value) = eval(next);
                if size(tried) < size(r) {
                    (x, r, at) = (next, tried, value);
                    break;
                }
                share /= 2.0;
                if share < 1e-6 {
                    return None;
                }
            }
        }
        None
    }

    fn search(
        &self,
        d: [Real; 2],
        solve: impl FnMut(&mut Turned<'_>) -> Option<At>,
    ) -> Option<(Real, At)> {
        self.search_with(d, |f| f, solve)
    }

    /// Turns the neutral axis until the moment of `solve`, seen through `view`, has the
    /// direction `d`.
    fn search_with(
        &self,
        d: [Real; 2],
        view: impl Fn(Forces) -> Forces,
        mut solve: impl FnMut(&mut Turned<'_>) -> Option<At>,
    ) -> Option<(Real, At)> {
        let scale = (self.poles[0][0] - self.poles[1][0]) * self.size;
        let along = |f: Forces| {
            let f = view(f);
            f[1] * d[0] + f[2] * d[1]
        };
        // Moment across d: it grows as the compressed face turns from y to z.
        let mut eval = |angle: Real| {
            let at = solve(&mut self.turned(angle));
            let across = at.map(|(force, _)| {
                let f = view(force);
                f[2] * d[0] - f[1] * d[1]
            });
            Sample {
                x: angle,
                f: across.unwrap_or(Real::NAN),
                value: at,
            }
        };
        let tolerance = 1e-13 * scale;
        let finish = |[low, high]: [Sample<Option<At>>; 2]| {
            let pair = [(low.f, low.value?), (high.f, high.value?)];
            // A jump is a change of branch in `solve`, not an answer.
            let forward = pair.iter().all(|(_, at)| along(at.0) > 0.0)
                && (low.f - high.f).abs() <= 1e-9 * scale;
            let sample = |(f, value)| Sample { x: 0.0, f, value };
            forward.then(|| (low.x, blend(pair.map(sample))))
        };
        let opposite = |a: &Sample<Option<At>>, b: &Sample<Option<At>>| {
            (a.f <= 0.0 && b.f > 0.0) || (a.f > 0.0 && b.f <= 0.0)
        };
        // Compression on this side gives a moment along d in a symmetric section.
        let start = math::atan2(-d[0], d[1]);
        let first = eval(start);
        let side = if first.f > 0.0 { -1.0 } else { 1.0 };
        let (mut last, mut step) = (first, PI / 36.0);
        if first.f.abs() <= tolerance {
            if let Some(found) = finish([first; 2]) {
                return Some(found);
            }
        }
        while step < PI && !last.f.is_nan() {
            let next = eval(start + side * step);
            if opposite(&last, &next) {
                if let Some(found) = finish(narrow(last, next, tolerance, &mut eval)) {
                    return Some(found);
                }
                break;
            }
            last = next;
            step *= 2.0;
        }
        // A section far from symmetric: every direction. Where the moment along d enters the
        // surface instead of leaving it, the one across d decreases, and it does not count.
        let samples: Vec<_> = (0..=FALLBACK_ANGLES)
            .map(|i| eval(start + 2.0 * PI * i as Real / FALLBACK_ANGLES as Real))
            .collect();
        samples
            .windows(2)
            .filter(|w| w[0].f <= 0.0 && w[1].f > 0.0)
            .filter_map(|w| finish(narrow(w[0], w[1], tolerance, &mut eval)))
            .min_by(|a, b| along(a.1 .0).total_cmp(&along(b.1 .0)))
    }

    pub(super) fn turned(&self, angle: Real) -> Turned<'_> {
        Turned::new(&self.section, angle)
    }

    pub(super) fn plane(&self, turned: &Turned<'_>, t: Real) -> Plane {
        match &turned.reach {
            Some(reach) => turned.joined_plane(reach, &self.limits, t),
            None => self.limits.plane(t, turned.height, turned.bar_depth),
        }
    }

    fn at(&self, turned: &mut Turned<'_>, t: Real) -> At {
        let plane = self.plane(turned, t);
        (turned.forces(plane), t)
    }

    fn factor(&self, turned: &Turned<'_>, t: Real) -> Real {
        self.reduction
            .factor(turned.bar_strain(self.plane(turned, t)))
    }

    pub(super) fn limits(&self) -> &StrainLimits {
        &self.limits
    }

    /// Largest reduced compression, N, negative.
    fn cap(&self) -> Real {
        self.pole_factor(StrainLimits::END) * self.reduction.compression_cap * self.poles[1][0]
    }

    /// Factor of a uniform strain, which does not depend on the depth.
    fn pole_factor(&self, t: Real) -> Real {
        if self.section.joined.is_empty() {
            return self.reduction.factor(self.limits.plane(t, 1.0, 1.0).top);
        }
        self.factor(&self.turned(0.0), t)
    }

    fn point(&self, angle: Real, t: Real, force: Forces) -> StrengthPoint {
        let turned = self.turned(angle);
        let plane = self.plane(&turned, t);
        self.point_at(&turned, plane, force)
    }

    /// Point of a plane of strains with its unreduced forces.
    pub(super) fn point_at(
        &self,
        turned: &Turned<'_>,
        plane: Plane,
        force: Forces,
    ) -> StrengthPoint {
        let factor = self.reduction.factor(turned.bar_strain(plane));
        StrengthPoint {
            force: force.map(|v| v * factor),
            factor,
            angle: turned.angle,
            face_strain: plane.top,
            bar_strain: turned.bar_strain(plane),
            capped: false,
            strains: turned.strains(plane),
        }
    }

    /// Size of a force, with moments divided by the size of the section, N.
    fn norm(&self, force: [Real; 3]) -> Real {
        math::hypot(force[0], math::hypot(force[1], force[2]) / self.size)
    }
}

/// Value at the root between two samples of opposite sign.
fn blend([a, b]: [Sample<At>; 2]) -> At {
    if a.f == b.f {
        return a.value;
    }
    let share = a.f / (a.f - b.f);
    let mix = |p: Real, q: Real| p + (q - p) * share;
    let ((p, t), (q, u)) = (a.value, b.value);
    ([0, 1, 2].map(|i| mix(p[i], q[i])), mix(t, u))
}
