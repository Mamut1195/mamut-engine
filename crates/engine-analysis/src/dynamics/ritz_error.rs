//! Error of [`super::fast_nonlinear`]: the same motion with more vectors.
//!
//! A pass integrates without reading the elements of the whole model for the caller, so it
//! costs little. The vectors of a pass are those of the one before and at least half as many
//! more. Two passes that agree can still miss a shape that neither has, so the last one also
//! has to satisfy the equations of the whole structure: [`Pass::residual`].
//! Measurements in `provenance/ENG-ANL-018.md`.

use super::direct_history::Observer;
use super::fast_nonlinear::Reduced;
use super::nonlinear_history::MAX_RITZ_RESIDUAL;
use super::peak;
use crate::finite;
use engine_core::{EResult, Real};
use engine_linalg::LinAlgBackend;

/// Error of a given number of vectors above which there should be more.
pub const MAX_RITZ_ERROR: Real = 0.05;
/// Vectors of a pass from which there is not another one: the direct integration is then
/// quicker.
const MOST: usize = 400;
/// Least vectors that a pass adds.
const MORE: usize = 16;
/// Change between two passes with which the last one is a reference.
const REFERENCE: Real = 0.02;
/// Part of the greatest motion below which that of a node is not a scale for its own error.
const STILL: Real = 0.01;

/// Error of the fast nonlinear analysis, measured against more vectors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RitzError {
    /// Greatest difference in time of a displacement, over the greatest one: in the whole
    /// structure, and in each observed node over its own.
    pub displacements: Real,
    /// The same for the absolute accelerations, along the axes that have mass.
    pub accelerations: Real,
    /// The same for the force on the ground: X and Y over the greatest of both, and Z over
    /// the greatest of all.
    pub base_force: Real,
    /// Vectors that it was measured against.
    pub reference: usize,
    /// Whether those are enough: their own change was small, and they satisfy the equations of
    /// the whole structure. If not, the error can be greater.
    pub settled: bool,
}

impl RitzError {
    /// Greatest of the three.
    pub fn greatest(&self) -> Real {
        self.displacements
            .max(self.accelerations)
            .max(self.base_force)
    }
}

/// Number of vectors of the next pass.
pub(super) fn next(count: usize) -> usize {
    count + (count / 2).max(MORE)
}

/// Where the motion is compared.
pub(super) struct Places<'a> {
    /// Free displacements along an axis that have mass.
    massive: Vec<usize>,
    /// Their motion with each unit source.
    ground: Vec<Vec<Real>>,
    observed: &'a [Observer],
    /// Axes along which each observed node moves some mass. The integration gives an
    /// acceleration along the others that changes its sign in every step and means nothing.
    carried: Vec<Vec<usize>>,
}

impl<'a> Places<'a> {
    /// `heavy` are the free displacements with mass, and `along`, those that move along an axis.
    pub fn new(
        heavy: &[usize],
        along: impl Fn(usize) -> bool,
        ground: Vec<Vec<Real>>,
        observed: &'a [Observer],
    ) -> Self {
        let carried = observed.iter().map(|o| {
            let rows = o.rows.iter().filter(|(axis, row)| {
                let mut terms = row.iter().filter(|(_, c)| *c != 0.0);
                *axis < 3 && terms.any(|(i, _)| heavy.binary_search(&(i.0 as usize)).is_ok())
            });
            rows.map(|(axis, _)| *axis).collect()
        });
        Self {
            massive: heavy.iter().copied().filter(|&k| along(k)).collect(),
            ground,
            carried: carried.collect(),
            observed,
        }
    }

    /// Greatest displacement of the masses, and of each observed node.
    pub fn displacements(&self, free: &[Real]) -> Vec<Real> {
        let all = peak(self.massive.iter().map(|&k| free[k]));
        let nodes = self.observed.iter();
        let nodes = nodes.map(|o| peak(o.read(free).into_iter().take(3)));
        std::iter::once(all).chain(nodes).collect()
    }

    /// The same for the accelerations, with that of the ground from each source.
    pub fn accelerations(&self, free: &[Real], ground: &[Real]) -> Vec<Real> {
        let all = peak(self.massive.iter().map(|&k| {
            let sources = self.ground.iter().zip(ground);
            free[k] + sources.map(|(unit, g)| unit[k] * g).sum::<Real>()
        }));
        let nodes = self.observed.iter().zip(&self.carried).map(|(o, axes)| {
            let own = o.read(free);
            peak(axes.iter().map(|&i| {
                let sources = o.ground.iter().zip(ground);
                own[i] + sources.map(|(unit, g)| unit[i] * g).sum::<Real>()
            }))
        });
        std::iter::once(all).chain(nodes).collect()
    }
}

/// Response with a number of vectors, in the instants read.
#[derive(Default)]
pub(super) struct Pass {
    /// Coordinates of the displacements and of the accelerations.
    pub motion: Vec<[Vec<Real>; 2]>,
    pub base_force: Vec<[Real; 3]>,
    /// Greatest [`Places::displacements`] and [`Places::accelerations`] in time.
    pub peaks: [Vec<Real>; 2],
    pub residual: Real,
    /// Whether it found equilibrium until the end.
    pub complete: bool,
}

/// Raises each value to the other one. The first time, `most` can be empty.
pub(super) fn raise(most: &mut Vec<Real>, values: &[Real]) {
    most.resize(values.len(), 0.0);
    most.iter_mut()
        .zip(values)
        .for_each(|(m, v)| *m = m.max(*v));
}

/// Largest ratio of some differences over their scales.
fn ratio(differences: &[Real], scales: &[Real]) -> Real {
    let floor = STILL * scales.first().copied().unwrap_or(0.0);
    let pairs = differences.iter().zip(scales);
    pairs.fold(0.0, |most, (d, s)| {
        let scale = s.max(floor);
        if *d > 0.0 {
            most.max(d / scale)
        } else {
            most
        }
    })
}

/// Differences between a response and one with more vectors.
fn compare<B: LinAlgBackend>(
    space: &Reduced<'_, B>,
    places: &Places<'_>,
    few: &Pass,
    many: &Pass,
) -> EResult<[Real; 3]> {
    let mut left = [vec![], vec![]];
    let without = |few: &[Real], many: &[Real]| {
        let few = few.iter().copied().chain(std::iter::repeat(0.0));
        let rest: Vec<_> = many.iter().zip(few).map(|(m, f)| m - f).collect();
        space.sum(&rest)
    };
    for (few, many) in few.motion.iter().zip(&many.motion) {
        let [u, a] = [0, 1].map(|k| without(&few[k], &many[k]));
        raise(&mut left[0], &places.displacements(&u));
        raise(&mut left[1], &places.accelerations(&a, &[]));
    }
    let [mut force, mut most]: [[Real; 3]; 2] = [[0.0; 3]; 2];
    let start = many.base_force.first().copied().unwrap_or_default();
    for (few, many) in few.base_force.iter().zip(&many.base_force) {
        for i in 0..3 {
            force[i] = force[i].max((many[i] - few[i]).abs());
            most[i] = most[i].max((many[i] - start[i]).abs());
        }
    }
    // Without a vertical motion that along Z is only a small effect of the others.
    let flat = most[0].max(most[1]);
    let scales = [flat, flat, flat.max(most[2])];
    let found = [
        ratio(&left[0], &many.peaks[0]),
        ratio(&left[1], &many.peaks[1]),
        ratio(&force, &scales),
    ];
    finite(&found)?;
    Ok(found)
}

/// Adds vectors until the response settles, and measures the error of the ones that it leaves
/// in `space`: the first ones, or the last ones if there is a `tolerance`.
#[allow(clippy::type_complexity)]
pub(super) fn settle<'a, B: LinAlgBackend>(
    space: &mut Reduced<'a, B>,
    places: &Places<'_>,
    tolerance: Option<Real>,
    pass: &mut dyn FnMut(&mut Reduced<'a, B>, &mut dyn FnMut() -> EResult<()>) -> EResult<Pass>,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<RitzError> {
    let asked = space.len();
    let first = pass(space, check)?;
    let mut last: Option<Pass> = None;
    // Against the first pass.
    let mut error = [0.0; 3];
    let (mut change, mut settled);
    loop {
        let before = space.len();
        let previous = last.as_ref().unwrap_or(&first);
        space.grow(next(before), false, check)?;
        if space.len() == before {
            // Every shape that the loads and the forces reach.
            (change, settled) = ([0.0; 3], previous.residual <= MAX_RITZ_RESIDUAL);
            break;
        }
        let now = pass(space, check)?;
        change = compare(space, places, previous, &now)?;
        error = match last {
            Some(_) => compare(space, places, &first, &now)?,
            None => change,
        };
        let limit = tolerance.unwrap_or_else(|| REFERENCE.max(peak(error) / 10.0));
        settled = peak(change) <= limit && now.residual <= MAX_RITZ_RESIDUAL && now.complete;
        last = Some(now);
        if settled || space.len() >= MOST {
            break;
        }
    }
    let reference = space.len();
    if tolerance.is_none() {
        change = error;
        space.keep(asked)?;
    }
    let [displacements, accelerations, base_force] = change;
    Ok(RitzError {
        displacements,
        accelerations,
        base_force,
        reference,
        settled,
    })
}
