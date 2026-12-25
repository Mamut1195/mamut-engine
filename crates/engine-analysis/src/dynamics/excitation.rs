//! What excites the structure, and how it changes in time.

use super::invalid;
use crate::finite;
use crate::patterns::multiply;
use engine_assembly::LinearSystem;
use engine_contracts::{CaseRef, MassKind};
use engine_core::{EResult, Real};
use engine_linalg::LinAlgBackend;
use engine_loads::mass::rigid_translation;

/// Source of a vibration, multiplied by a function of time or frequency.
#[derive(Clone, Debug, PartialEq)]
pub enum Excitation {
    /// All the loads of a case, on nodes, members, and surfaces. The function has no units.
    Case(CaseRef),
    /// Acceleration of the ground along a global direction, normalized. The function is in
    /// m/s².
    Ground([Real; 3]),
}

/// Straight segments between points `[t, value]`, and zero before the first and after the
/// last.
///
/// Two points at the same instant are a jump. A force that starts suddenly has a first
/// value other than zero, and one that never ends needs its last point after the analysis.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeFunction {
    points: Vec<[Real; 2]>,
}

impl TimeFunction {
    /// Points in order of time, in s.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 with fewer than two points, times that go back, or more than two points at
    /// one instant; ENG-E-0008 for nonfinite values.
    pub fn new(points: Vec<[Real; 2]>) -> EResult<Self> {
        finite(points.as_flattened())?;
        if points.len() < 2 || points[0][0] == points[points.len() - 1][0] {
            return Err(invalid(
                "a function of time needs points at two instants or more.",
            ));
        }
        if points.windows(2).any(|p| p[1][0] < p[0][0])
            || points.windows(3).any(|p| p[2][0] == p[0][0])
        {
            return Err(invalid(
                "the points of a function go in order of time, with two at most at one instant.",
            ));
        }
        Ok(Self { points })
    }

    /// Values at equal steps from t = 0.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 with a step that is not positive or fewer than two values; ENG-E-0008 for
    /// nonfinite values.
    pub fn uniform(step: Real, values: &[Real]) -> EResult<Self> {
        finite(&[step])?;
        if step <= 0.0 {
            return Err(invalid("the time between points must be positive."));
        }
        let points = values.iter().enumerate();
        Self::new(points.map(|(i, &v)| [i as Real * step, v]).collect())
    }

    /// Points `[t, value]`, in order.
    pub fn points(&self) -> &[[Real; 2]] {
        &self.points
    }

    /// Values at both ends of an interval without points inside, extended from its segment.
    pub(super) fn across(&self, [start, end]: [Real; 2]) -> [Real; 2] {
        let middle = start + (end - start) / 2.0;
        let next = self.points.partition_point(|p| p[0] <= middle);
        if next == 0 || next == self.points.len() {
            return [0.0; 2];
        }
        let ([t0, v0], [t1, v1]) = (self.points[next - 1], self.points[next]);
        [start, end].map(|t| {
            let part = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
            v0 * (1.0 - part) + v1 * part
        })
    }
}

/// One term of the excitation: `scale · function(t − delay)`. Several can share a source.
#[derive(Clone, Debug)]
pub struct ExcitationHistory<'a> {
    /// What acts.
    pub source: Excitation,
    /// How it changes.
    pub function: &'a TimeFunction,
    /// Factor of the function.
    pub scale: Real,
    /// Time when the function starts, s. If negative, its first part is lost.
    pub delay: Real,
}

/// Force on the model of one unit source.
#[derive(Clone, Debug)]
pub(super) struct Force {
    pub global: Vec<Real>,
    /// Rigid motion of the ground, for a ground acceleration.
    pub ground: Option<Vec<Real>>,
    /// Mass that a ground acceleration moves along its direction, kg.
    pub ground_mass: Option<Real>,
}

/// Position of every item in the list of different ones, in order of appearance.
pub(super) fn distinct<'a>(
    sources: impl Iterator<Item = &'a Excitation>,
) -> (Vec<Excitation>, Vec<usize>) {
    let mut found: Vec<Excitation> = Vec::new();
    let mut positions = Vec::new();
    for source in sources {
        let known = found.iter().position(|f| f == source);
        positions.push(known.unwrap_or(found.len()));
        if known.is_none() {
            found.push(source.clone());
        }
    }
    (found, positions)
}

/// Global force of each source.
pub(super) fn forces<B: LinAlgBackend>(
    system: &LinearSystem<B>,
    kind: MassKind,
    sources: &[Excitation],
) -> EResult<Vec<Force>> {
    let constraints = system.constraints();
    let prescribed = constraints.prescribed_values();
    if prescribed.iter().flatten().any(|v| *v != 0.0) {
        return Err(invalid(
            "the model has imposed displacements; solve them in a static case.",
        ));
    }
    let force = |source: &Excitation| match source {
        Excitation::Case(case) => Ok(Force {
            global: system.global_force(case, 1.0)?,
            ground: None,
            ground_mass: None,
        }),
        Excitation::Ground(direction) => {
            let translation = rigid_translation(system.dof_map(), *direction)?;
            let free = constraints.free_dofs().iter();
            let free: Vec<_> = free.map(|i| translation[i.0 as usize]).collect();
            // The mass at the supports does not excite the structure.
            let relative = constraints.expand(&free)?;
            let mut global = multiply(system.global_mass(kind), &relative)?;
            let mass = relative.iter().zip(&global).map(|(r, f)| r * f).sum();
            global.iter_mut().for_each(|f| *f = -*f);
            Ok(Force {
                global,
                ground: Some(translation),
                ground_mass: Some(mass),
            })
        }
    };
    sources.iter().map(force).collect()
}
