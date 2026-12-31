//! Cracked section under given forces: strains, stresses, stiffness, and crack width.
use super::integral::Turned;
use super::limits::Plane;
use super::local::WallCheck;
use super::parts::Section;
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

const MAX_STEPS: usize = 200;
/// Strain past which the section is taken as unable to resist the forces.
const RUNAWAY: Real = 0.5;

/// Equilibrium of a section whose concrete takes no tension.
#[derive(Clone, Debug, PartialEq)]
pub struct ServiceState {
    /// Strain at the origin, κy, and κz, 1/m: `ε = ε0 + κy z − κz y`.
    pub strains: [Real; 3],
    /// Direction of the most compressed face from the origin, rad from +y toward +z.
    pub angle: Real,
    /// Strain of the most compressed face, or the least tensioned.
    pub face_strain: Real,
    /// Strain of the opposite face.
    pub far_strain: Real,
    /// Largest compression in each concrete, Pa, positive: that of the outline first, and
    /// then those of the regions and of the concrete cast later, in order.
    pub concrete_stress: Vec<Real>,
    /// Strain and stress of each bar, in order; tension positive. The strain is that of the
    /// section there, without what a tendon had before.
    pub bars: Vec<[Real; 2]>,
    /// Least and greatest stress of each profile, in order, Pa; tension positive.
    pub profiles: Vec<[Real; 2]>,
    /// Walls of the profiles in compression that can buckle. The state counts them whole: a
    /// `share` under 1 says that one buckles before these forces, and that it is not valid.
    pub walls: Vec<WallCheck>,
}

/// Crack width at the bar with most tension and at the face beyond it, m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrackWidth {
    /// At the level of the bar.
    pub bar: Real,
    /// At the face.
    pub face: Real,
}

impl ServiceState {
    /// Width of cracks at a given `spacing`, m: spacing times strain, less `stiffening`, the
    /// mean strain that the concrete between cracks takes away. Codes give both values.
    ///
    /// # Errors
    /// `ENG-E-0010` for a spacing or a stiffening that is negative or not finite.
    pub fn crack_width(&self, spacing: Real, stiffening: Real) -> EResult<CrackWidth> {
        if finite(spacing, "crack spacing (m)")? < 0.0 || finite(stiffening, "stiffening")? < 0.0 {
            return Err(invalid("Crack spacing and stiffening cannot be negative."));
        }
        let bar = self.bars.iter().fold(0.0, |m: Real, b| m.max(b[0]));
        let width = |strain: Real| spacing * (strain - stiffening).max(0.0);
        Ok(CrackWidth {
            bar: width(bar),
            face: width(self.far_strain),
        })
    }

    /// Secant bending stiffness, N·m²: moment over curvature, both along the moment.
    /// `None` without moment, or when the curvature does not follow it.
    pub fn stiffness(&self, force: [Real; 3]) -> Option<Real> {
        let [_, my, mz] = force;
        let along = my * self.strains[1] + mz * self.strains[2];
        (along > 0.0).then(|| (my * my + mz * mz) / along)
    }
}

impl Section {
    /// Finds the strains whose stresses balance `[axial, My, Mz]`.
    ///
    /// For service loads, build the section with [`super::Concrete::linear`] and
    /// [`super::Steel::linear`]. Any curve of stress against strain works; a stress block is
    /// not one.
    ///
    /// # Errors
    /// `ENG-E-0008` for nonfinite forces, `ENG-E-0010` for a stress block or no bars, and
    /// `ENG-E-0007` when no strains balance the forces.
    pub fn service_state(&self, force: [Real; 3]) -> EResult<ServiceState> {
        for value in force {
            finite(value, "force")?;
        }
        if !self.has_steel() {
            return Err(invalid("The section needs at least one bar or profile."));
        }
        let mut curves = self.zones.iter().map(|(_, c)| c);
        if curves.any(|c| c.as_block().is_some())
            || self
                .joined
                .iter()
                .any(|part| part.curve().as_block().is_some())
        {
            return Err(invalid(
                "A stress block only gives strength: a service state needs a curve.",
            ));
        }
        // Along y and along z: a strip of a slab is much wider than deep.
        let [size, depth] =
            [0.0, std::f64::consts::FRAC_PI_2].map(|angle| Turned::new(self, angle).height);
        let norm = |f: [Real; 3]| math::hypot(f[0], math::hypot(f[1], f[2]) / size);
        let missing = |f: [Real; 3]| [0, 1, 2].map(|i| force[i] - f[i]);
        let dot = |a: [Real; 3], b: [Real; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        // Tendons and parts with a strain of their own push before the section strains.
        let start = self.forces_at([0.0; 3]);
        let tolerance = 1e-10 * (norm(force) + norm(start));
        let mut x = [0.0; 3];
        let mut left = missing(start);
        for _ in 0..MAX_STEPS {
            if norm(left) <= tolerance {
                return Ok(self.describe(x));
            }
            let (mut turned, plane) = self.view(x);
            let Some(step) = solve(turned.stiffness(plane), left, size) else {
                break;
            };
            // The forces derive from a convex energy: along the step, the work of what is
            // missing decreases to zero at the best point.
            let work = dot(left, step);
            let (mut low, mut high, mut share) = (0.0, None, 1.0);
            for _ in 0..40 {
                let next = [0, 1, 2].map(|i| x[i] + share * step[i]);
                let now = missing(self.forces_at(next));
                let rate = dot(now, step);
                if rate.abs() <= 0.5 * work || high.is_none() && rate > 0.0 {
                    break;
                }
                if rate > 0.0 {
                    low = share;
                } else {
                    high = Some(share);
                }
                share = (low + high.unwrap_or(1.0)) / 2.0;
            }
            x = [0, 1, 2].map(|i| x[i] + share * step[i]);
            left = missing(self.forces_at(x));
            if x[0].abs().max(x[1].abs() * depth + x[2].abs() * size) > RUNAWAY {
                break;
            }
        }
        Err(EngineError::new(
            "ENG-E-0007",
            "No strains of the section balance these forces.",
        )
        .with("limit", "section_equilibrium")
        .with("force", force))
    }

    pub(super) fn forces_at(&self, x: [Real; 3]) -> [Real; 3] {
        let (mut turned, plane) = self.view(x);
        turned.forces(plane)
    }

    pub(super) fn stiffness_at(&self, x: [Real; 3]) -> [[Real; 3]; 3] {
        let (mut turned, plane) = self.view(x);
        turned.stiffness(plane)
    }

    fn view(&self, [origin, ky, kz]: [Real; 3]) -> (Turned<'_>, Plane) {
        let slope = math::hypot(ky, kz);
        let mut turned = Turned::new(
            self,
            if slope > 0.0 {
                math::atan2(-ky, kz)
            } else {
                0.0
            },
        );
        turned.buckled = false;
        let top = turned.top(origin, slope);
        (turned, Plane { top, slope })
    }

    fn describe(&self, strains: [Real; 3]) -> ServiceState {
        let (turned, plane) = self.view(strains);
        let mut least = vec![0.0; self.zones.len()];
        for (point, zone) in self.corners(turned.height) {
            let strain = strains[0] + strains[1] * point[1] - strains[2] * point[0];
            least[zone] = strain.min(least[zone]);
        }
        let stress = |(e, (_, concrete)): (&Real, &(_, super::Concrete))| concrete.peak_stress(-e);
        let mut concrete_stress: Vec<_> = least.iter().zip(&self.zones).map(stress).collect();
        let mut profiles = Vec::new();
        for part in &self.joined {
            let range = part.stresses(strains);
            if part.steel {
                profiles.push(range);
            } else {
                concrete_stress.push(-range[0].min(0.0));
            }
        }
        ServiceState {
            walls: self.walls(strains, false),
            strains,
            angle: if plane.slope > 0.0 {
                math::atan2(-strains[1], strains[2])
            } else {
                0.0
            },
            face_strain: plane.top,
            far_strain: plane.top + plane.slope * turned.height,
            concrete_stress,
            bars: turned.bar_states(plane),
            profiles,
        }
    }
}

/// Solves a symmetric system of three unknowns with moments and curvatures scaled by `size`.
pub(super) fn solve(k: [[Real; 3]; 3], b: [Real; 3], size: Real) -> Option<[Real; 3]> {
    let scale = [1.0, 1.0 / size, 1.0 / size];
    let mut a = [[0.0; 4]; 3];
    let mut largest: Real = 0.0;
    for i in 0..3 {
        for j in 0..3 {
            a[i][j] = k[i][j] * scale[i] * scale[j];
        }
        a[i][3] = b[i] * scale[i];
        largest = largest.max(a[i][i]);
    }
    if largest <= 0.0 {
        return None;
    }
    // A fully cracked or yielded direction keeps a trace of stiffness, so the step exists.
    for (i, row) in a.iter_mut().enumerate() {
        row[i] += 1e-10 * largest;
    }
    for i in 0..3 {
        let pivot = (i..3).max_by(|p, q| a[*p][i].abs().total_cmp(&a[*q][i].abs()))?;
        a.swap(i, pivot);
        if a[i][i] == 0.0 {
            return None;
        }
        for r in i + 1..3 {
            let ratio = a[r][i] / a[i][i];
            let row = a[i];
            for (value, above) in a[r].iter_mut().zip(row) {
                *value -= ratio * above;
            }
        }
    }
    let mut x = [0.0; 3];
    for i in (0..3).rev() {
        let known: Real = (i + 1..3).map(|j| a[i][j] * x[j]).sum();
        x[i] = (a[i][3] - known) / a[i][i];
    }
    Some([0, 1, 2].map(|i| x[i] * scale[i]))
}
