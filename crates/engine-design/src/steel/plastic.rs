//! Plastic strength of a whole profile under axial force, both moments, both shears, and
//! torsion.
//!
//! The surface of the axial force and both moments is exact: for each neutral axis the solid
//! regions are integrated on each side, and the strength along a demand is the least of a
//! convex function. Shear and torsion take a field of stresses in equilibrium with them, and
//! von Mises leaves the rest of the yield stress to the other three. That field is uniform
//! along each plate between the middles of its neighbors, as in the usual shear areas, and it
//! is not the best one for the moments: among those of that kind the result is on the safe
//! side.
use super::midline::Midline;
use super::profile::Profile;
use super::region::{cross, dot, integral, minus, positive_part, Point, Region};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

type Vector = [Real; 3];

/// Shear and torsion of a section, with the signs of the analysis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shear {
    /// Force along y, N, through the shear center.
    pub y: Real,
    /// Force along z, N, through the shear center.
    pub z: Real,
    /// Uniform torsion about the shear center, N·m. That of warping bends the flanges, and it
    /// is not in this surface.
    pub torsion: Real,
}

/// Fully plastic section of a material that yields at the same stress in tension and
/// compression and does not harden.
#[derive(Clone, Debug)]
pub struct PlasticSection {
    /// Regions about the centroid.
    regions: Vec<Region>,
    /// Forces of each region under a unit stress, in the units of [`Self::size`].
    whole: Vec<Vector>,
    line: Midline,
    shear_center: Point,
    flows: Vec<Real>,
    cells: Real,
    plastic_torsion: Real,
    yield_stress: Real,
    /// Share of the yield stress left in each plate.
    left: Vec<Real>,
    /// Length that makes a force of a moment.
    size: Real,
}

fn scalar(a: Vector, b: Vector) -> Real {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn plus(a: Vector, share: Real, b: Vector) -> Vector {
    [0, 1, 2].map(|k| a[k] + share * b[k])
}

/// Two unit vectors perpendicular to a unit one and to each other.
fn frame(a: Vector) -> [Vector; 2] {
    let k = if a[0].abs() < 0.7 { 0 } else { 1 };
    let mut other = [0.0; 3];
    other[k] = 1.0;
    let b = plus(other, -scalar(a, other), a);
    let size = math::sqrt(scalar(b, b));
    let b = b.map(|v| v / size);
    let c = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    [b, c]
}

/// Root of a function that never decreases, and the last point where it was looked at. A
/// function that stays on one side gives its far end.
fn rise<T>(mut f: impl FnMut(Real) -> (Real, T), tolerance: Real) -> T {
    let (at_zero, value) = f(0.0);
    if at_zero.abs() <= tolerance {
        return value;
    }
    let sign = if at_zero < 0.0 { 1.0 } else { -1.0 };
    let (mut a, mut fa) = (0.0, at_zero);
    let mut b = sign;
    let (mut fb, mut last) = f(b);
    while fb * at_zero > 0.0 && b.abs() < 1e9 {
        (a, fa) = (b, fb);
        b *= 4.0;
        (fb, last) = f(b);
    }
    for step in 0..200 {
        if fb.abs() <= tolerance || (b - a).abs() <= 1e-12 * (1.0 + b.abs()) || fa * fb > 0.0 {
            break;
        }
        // Secant, and every third time the middle.
        let secant = b - fb * (b - a) / (fb - fa);
        let x = if step % 3 == 2 || (secant - a) * (secant - b) >= 0.0 {
            (a + b) / 2.0
        } else {
            secant
        };
        let (fx, value) = f(x);
        last = value;
        if (fx > 0.0) == (fb > 0.0) {
            (b, fb) = (x, fx);
        } else {
            // The newest point stays in b.
            (a, fa) = (b, fb);
            (b, fb) = (x, fx);
        }
    }
    last
}

impl PlasticSection {
    /// Section of one yield stress, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a stress that is not finite and positive.
    pub fn new(profile: &Profile, yield_stress: Real) -> EResult<Self> {
        positive(yield_stress, "yield stress (Pa)")?;
        let p = profile.properties();
        let centered = |region: &Region| Region {
            points: region
                .points
                .iter()
                .map(|q| minus(*q, p.gross.centroid))
                .collect(),
            plate: region.plate,
        };
        let plates = profile.regions.iter().map(|r| r.plate + 1).max();
        let size = math::sqrt(p.gross.principal[0] / p.gross.area);
        let regions: Vec<_> = profile.regions.iter().map(centered).collect();
        Ok(Self {
            whole: regions.iter().map(|r| resultant(&r.points, size)).collect(),
            regions,
            line: profile.line.clone(),
            shear_center: p.shear_center,
            flows: profile.torsion.flows.clone(),
            cells: profile.torsion.cells,
            plastic_torsion: profile.torsion.plastic,
            yield_stress,
            left: vec![1.0; plates.unwrap_or(0)],
            size,
        })
    }

    /// Axial strength, N, equal in tension and compression.
    pub fn axial_strength(&self) -> Real {
        self.dissipation([1.0, 0.0, 0.0]).0
    }

    /// Strength to a shear along `[y, z]` without other forces, N.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a direction that is not finite or is zero.
    pub fn shear_strength(&self, direction: [Real; 2]) -> EResult<Real> {
        let [y, z] = unit(direction)?;
        let largest = self.shear_field([y, z]).map_or(Real::INFINITY, |field| {
            field.iter().fold(0.0, |m: Real, t| m.max(t.abs()))
        });
        Ok(self.shear_yield() / largest)
    }

    /// Shear stress in each plate for a unit force along `[y, z]`. `None` if they cannot carry it.
    pub(super) fn shear_stresses(&self, direction: [Real; 2]) -> EResult<Option<Vec<Real>>> {
        Ok(self.shear_field(unit(direction)?))
    }

    /// Strength to uniform torsion without other forces, N·m. A cell carries a constant flow
    /// around it; an open profile, stresses that change sign across the thickness.
    pub fn torsion_strength(&self) -> Real {
        self.shear_yield() / self.torsion_ratio()
    }

    fn shear_yield(&self) -> Real {
        self.yield_stress / math::sqrt(3.0)
    }

    /// Largest shear stress of a unit of torsion.
    fn torsion_ratio(&self) -> Real {
        if self.cells > 0.0 {
            let walls = self.line.walls.iter().zip(&self.flows);
            walls.fold(0.0, |m: Real, (w, q)| m.max((q / w.thickness).abs())) / self.cells
        } else {
            1.0 / self.plastic_torsion
        }
    }

    /// The section that remains for the axial force and the moments with some shear and
    /// torsion. `None` when these alone pass its strength. They replace those of an earlier
    /// call.
    ///
    /// # Errors
    /// `ENG-E-0008` for forces that are not finite.
    pub fn with_shear(&self, shear: Shear) -> EResult<Option<Self>> {
        let Some(field) = self.field_of(shear)? else {
            return Ok(None);
        };
        Ok(self.after(&field, shear.torsion))
    }

    /// Shear stress in each plate for both shears, without torsion.
    fn field_of(&self, shear: Shear) -> EResult<Option<Vec<Real>>> {
        for value in [shear.y, shear.z, shear.torsion] {
            finite(value, "shear or torsion")?;
        }
        let size = math::hypot(shear.y, shear.z);
        if size == 0.0 {
            return Ok(Some(vec![0.0; self.left.len()]));
        }
        let field = self.shear_field([shear.y / size, shear.z / size]);
        Ok(field.map(|f| f.into_iter().map(|t| t * size).collect()))
    }

    /// The section after some shear stresses and a torsion take their part.
    fn after(&self, field: &[Real], torsion: Real) -> Option<Self> {
        let limit = self.shear_yield();
        let worst = self.worst_shear(field, torsion);
        if worst.iter().any(|t| *t > limit * (1.0 + 1e-12)) {
            return None;
        }
        let mut reduced = self.clone();
        for (left, stress) in reduced.left.iter_mut().zip(&worst) {
            let ratio = stress / limit;
            *left = math::sqrt((1.0 - ratio * ratio).max(0.0));
        }
        Some(reduced)
    }

    /// Largest shear stress of each plate.
    fn worst_shear(&self, field: &[Real], torsion: Real) -> Vec<Real> {
        let mut worst = vec![0.0; field.len()];
        let ratio = self.torsion_ratio();
        for (wall, flow) in self.line.walls.iter().zip(&self.flows) {
            // Around a cell the torsion adds to the shear with its sign. In an open wall it has
            // both signs, one on each side of the middle.
            let stress = if self.cells > 0.0 {
                (field[wall.plate] + torsion * flow / self.cells / wall.thickness).abs()
            } else {
                field[wall.plate].abs() + torsion.abs() * ratio
            };
            worst[wall.plate] = stress.max(worst[wall.plate]);
        }
        worst
    }

    /// Shear stress in each plate for a unit force through the shear center, uniform along
    /// each plate, with the least largest value. `None` if the plates cannot carry it.
    fn shear_field(&self, [y, z]: Point) -> Option<Vec<Real>> {
        let count = self.left.len();
        // Force and torsion of a unit stress in each plate.
        let mut unit = vec![[0.0; 3]; count];
        let mut area = vec![0.0; count];
        for wall in &self.line.walls {
            let [a, b] = self.line.ends(wall).map(|p| minus(p, self.shear_center));
            let along = minus(b, a);
            let part = [along[0], along[1], cross(a, b) / self.size];
            unit[wall.plate] = plus(unit[wall.plate], wall.thickness, part);
            area[wall.plate] += wall.thickness * self.line.length(wall);
        }
        let force = [y, z, 0.0];
        let mut weight = vec![1.0; count];
        let mut best: Option<(Real, Vec<Real>)> = None;
        for _ in 0..200 {
            // Least weighted squares in equilibrium.
            let mut matrix = [[0.0; 3]; 3];
            for ((c, a), w) in unit.iter().zip(&area).zip(&weight) {
                for i in 0..3 {
                    for j in 0..3 {
                        matrix[i][j] += c[i] * c[j] / (a * w);
                    }
                }
            }
            let trace = matrix[0][0] + matrix[1][1] + matrix[2][2];
            let x = solve(matrix, force, 1e-11 * trace)?;
            let field: Vec<_> = unit
                .iter()
                .zip(&area)
                .zip(&weight)
                .map(|((c, a), w)| scalar(*c, x) / (a * w))
                .collect();
            let sum = unit
                .iter()
                .zip(&field)
                .fold([0.0; 3], |sum, (c, t)| plus(sum, *t, *c));
            let error = plus(sum, -1.0, force);
            if scalar(error, error) > 1e-12 {
                break;
            }
            let largest = field.iter().fold(0.0, |m: Real, t| m.max(t.abs()));
            if best.as_ref().is_none_or(|(least, _)| largest < *least) {
                best = Some((largest, field.clone()));
            }
            // Lawson: more weight where the stress is high tends to the least maximum.
            for (w, t) in weight.iter_mut().zip(&field) {
                *w = (*w * t.abs() / largest).max(1e-6);
            }
            let top = weight.iter().copied().fold(0.0, Real::max);
            for w in &mut weight {
                *w /= top;
            }
        }
        best.map(|(_, field)| field)
    }

    /// Work per unit of the strain plane `[ε0, κy, κz]` about the centroid, with the moments
    /// as forces, and the forces that do it. It is the largest work of any stresses that do
    /// not pass yield.
    fn dissipation(&self, plane: Vector) -> (Real, Vector) {
        let [axial, turn_y, turn_z] = plane;
        let slope = [-turn_z / self.size, turn_y / self.size];
        let mut force = [0.0; 3];
        let mut part = Vec::new();
        for (region, whole) in self.regions.iter().zip(&self.whole) {
            let stress = self.yield_stress * self.left[region.plate];
            // Most plates are whole on one side of the neutral axis.
            let strain = |p: &Point| axial + dot(slope, *p);
            if region.points.iter().all(|p| strain(p) >= 0.0) {
                force = plus(force, 2.0 * stress, *whole);
            } else if region.points.iter().any(|p| strain(p) >= 0.0) {
                positive_part(&region.points, axial, slope, &mut part);
                force = plus(force, 2.0 * stress, resultant(&part, self.size));
            }
            force = plus(force, -stress, *whole);
        }
        (scalar(force, plane), force)
    }

    /// Least of the dissipation minus the work of `held` over the planes `start + r t + s u`.
    ///
    /// It is convex: for each r the best s, and then the best r, are roots of functions that
    /// never decrease.
    fn least(&self, start: Vector, [t, u]: [Vector; 2], held: Vector) -> (Real, Vector) {
        let tolerance = 1e-12 * self.yield_stress * self.area();
        let inner = |r: Real| {
            let from = plus(start, r, t);
            rise(
                |s| {
                    let (work, force) = self.dissipation(plus(from, s, u));
                    let push = plus(force, -1.0, held);
                    let value = work - scalar(held, plus(from, s, u));
                    (scalar(push, u), (value, force))
                },
                tolerance,
            )
        };
        rise(
            |r| {
                let (value, force) = inner(r);
                (scalar(plus(force, -1.0, held), t), (value, force))
            },
            tolerance,
        )
    }

    fn area(&self) -> Real {
        self.whole.iter().map(|w| w[0]).sum()
    }

    /// Number that multiplies `[N, My, Mz]` to reach the strength, with the moments about the
    /// centroid; infinite without forces. Shear counts if the section comes from
    /// [`Self::with_shear`], and then it does not grow.
    ///
    /// # Errors
    /// `ENG-E-0008` for forces that are not finite.
    pub fn load_factor(&self, forces: [Real; 3]) -> EResult<Real> {
        for value in forces {
            finite(value, "force")?;
        }
        let scaled = [forces[0], forces[1] / self.size, forces[2] / self.size];
        let largest = scaled.iter().fold(0.0, |m: Real, v| m.max(v.abs()));
        if largest == 0.0 {
            return Ok(Real::INFINITY);
        }
        let scaled = scaled.map(|v| v / largest);
        let size = math::sqrt(scalar(scaled, scaled));
        let ray = scaled.map(|v| v / size);
        Ok(self.least(ray, frame(ray), [0.0; 3]).0 / size / largest)
    }

    /// Largest moment, N·m, about the axis `[my, mz]` with a fixed axial force. `None` when
    /// the axial force alone passes the strength.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values that are not finite or a direction of zero.
    pub fn moment_strength(&self, axial: Real, direction: [Real; 2]) -> EResult<Option<Real>> {
        finite(axial, "axial force (N)")?;
        let [y, z] = unit(direction)?;
        if axial.abs() > self.axial_strength() {
            return Ok(None);
        }
        let others = [[0.0, -z, y], [1.0, 0.0, 0.0]];
        let (value, _) = self.least([0.0, y, z], others, [axial, 0.0, 0.0]);
        Ok(Some(value.max(0.0) * self.size))
    }

    /// Demand over strength when axial force, moments, shear, and torsion grow together: up
    /// to 1 the section resists.
    ///
    /// # Errors
    /// `ENG-E-0008` for forces that are not finite and `ENG-E-0010` for a shear that no plate
    /// can carry.
    pub fn utilization(&self, forces: [Real; 3], shear: Shear) -> EResult<Real> {
        let along = 1.0 / self.load_factor(forces)?;
        if shear == Shear::default() {
            return Ok(along);
        }
        let Some(field) = self.field_of(shear)? else {
            return Err(invalid(
                "No plate of the profile carries shear in that direction.",
            ));
        };
        // Zero on the surface and positive inside, for demands divided by a ratio.
        let margin = |ratio: Real| -> EResult<Real> {
            let part: Vec<_> = field.iter().map(|t| t / ratio).collect();
            Ok(match self.after(&part, shear.torsion / ratio) {
                Some(section) => (section.load_factor(forces)? * ratio).min(2.0) - 1.0,
                None => -1.0,
            })
        };
        // Growing one after the other it resists this: a plate with a share t of its shear
        // keeps √(1 − t²) of its yield stress, more than 1 − t.
        let worst = self.worst_shear(&field, shear.torsion);
        let transverse = worst.into_iter().fold(0.0, Real::max) / self.shear_yield();
        let (mut low, mut high) = (along.max(transverse), along + transverse);
        let mut ends = [margin(low)?, margin(high)?.max(0.0)];
        if ends[0] >= 0.0 {
            return Ok(low);
        }
        for step in 0..100 {
            if high - low <= 1e-10 * high {
                break;
            }
            // Between both ends, and every other time in the middle.
            let share = if step % 2 == 0 {
                (ends[0] / (ends[0] - ends[1])).clamp(0.0, 1.0)
            } else {
                0.5
            };
            // A little beyond the root, so that both ends come near it.
            let ratio =
                (low + share * (high - low)).clamp(low + 2e-11 * high, high * (1.0 - 2e-11));
            let found = margin(ratio)?;
            if found >= 0.0 {
                (high, ends[1]) = (ratio, found);
            } else {
                (low, ends[0]) = (ratio, found);
            }
        }
        Ok(high)
    }
}

/// Axial force and both moments, over `size`, of a unit stress on a polygon.
fn resultant(points: &[Point], size: Real) -> Vector {
    let area = integral(points, 0, |_| [1.0])[0];
    let [y, z] = integral(points, 1, |p| p);
    [area, z / size, -y / size]
}

fn unit(direction: [Real; 2]) -> EResult<[Real; 2]> {
    let size = math::hypot(
        finite(direction[0], "direction")?,
        finite(direction[1], "direction")?,
    );
    if size == 0.0 {
        return Err(invalid("A direction cannot be zero."));
    }
    Ok(direction.map(|v| v / size))
}

/// Solution of a symmetric system without the unknowns whose pivot is below `least`.
fn solve(mut a: [[Real; 3]; 3], mut b: Vector, least: Real) -> Option<Vector> {
    if least.is_nan() || least <= 0.0 {
        return None;
    }
    let mut done = [false; 3];
    for _ in 0..3 {
        let pick = (0..3)
            .filter(|k| !done[*k])
            .max_by(|i, j| a[*i][*i].total_cmp(&a[*j][*j]))?;
        done[pick] = true;
        if a[pick][pick] <= least {
            a[pick] = [0.0; 3];
            for row in &mut a {
                row[pick] = 0.0;
            }
            b[pick] = 0.0;
            a[pick][pick] = 1.0;
            continue;
        }
        let row = a[pick];
        for i in (0..3).filter(|i| *i != pick) {
            let share = a[i][pick] / row[pick];
            a[i] = plus(a[i], -share, row);
            b[i] -= share * b[pick];
        }
    }
    Some([0, 1, 2].map(|k| b[k] / a[k][k]))
}
