//! Safety factor by strength reduction.
use crate::element::SolidElement;
use crate::problem::{NewtonSettings, SolidLoads, SolidProblem, SolidState};
use crate::{finite, invalid};
use engine_core::{EResult, Real};

/// How the factor is searched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReductionSettings {
    /// First factor tried.
    pub first: Real,
    /// Factors searched, smallest and largest.
    pub range: [Real; 2],
    /// Width of the final interval, relative to the factor.
    pub precision: Real,
    /// Search of the equilibrium in each trial. Its `smallest_step` decides how close to the
    /// full load a trial gives up.
    pub newton: NewtonSettings,
}

impl Default for ReductionSettings {
    fn default() -> Self {
        Self {
            first: 1.0,
            range: [0.1, 20.0],
            precision: 0.01,
            newton: NewtonSettings {
                steps: 1,
                smallest_step: 0.1,
                ..NewtonSettings::default()
            },
        }
    }
}

/// One factor tried.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trial {
    /// Divisor of the strength.
    pub factor: Real,
    /// Fraction of the loads for which there was equilibrium; 1 if it holds.
    pub reached: Real,
    /// Largest displacement component at that fraction, m. It soars near collapse.
    pub largest_displacement: Real,
}

/// Result of a strength reduction.
#[derive(Clone, Debug, PartialEq)]
pub struct StrengthReduction {
    /// Largest factor found with equilibrium: the safety factor, on the safe side.
    pub factor: Real,
    /// Smallest factor found without equilibrium; None if the body still holds at the end of
    /// the range.
    pub collapse: Option<Real>,
    /// Trials in the order made.
    pub trials: Vec<Trial>,
    /// Equilibrium with the strength divided by `factor`. Its plastic strain draws the
    /// mechanism.
    pub state: SolidState,
}

impl SolidProblem {
    /// Divides the strength of every material by growing factors until the loads find no
    /// equilibrium, as Zienkiewicz and Griffiths did for slopes. No surface is assumed: the
    /// mechanism comes out by itself.
    ///
    /// Mohr–Coulomb materials with less dilatancy than friction take in each trial the
    /// associated strength that collapses alike (Davis B; see
    /// [`crate::Strength::associated`]): their own flow makes the factor jump with the mesh.
    /// Drucker–Prager ones keep theirs.
    ///
    /// Each trial applies the loads from the unloaded body. The answer depends on the mesh:
    /// a coarse one is too strong, so repeat it with a finer one. Give materials without
    /// strength, like a wall, an elastic law.
    ///
    /// ENG-E-0010 if no material has strength or there is no equilibrium at the smallest factor
    /// of the range.
    pub fn strength_reduction(
        &self,
        loads: &SolidLoads,
        settings: &ReductionSettings,
    ) -> EResult<StrengthReduction> {
        self.strength_reduction_with_check(loads, settings, &mut || Ok(()))
    }
    /// [`Self::strength_reduction`] that calls `check` before each iteration and stops at its
    /// error, to cancel a long search.
    pub fn strength_reduction_with_check(
        &self,
        loads: &SolidLoads,
        settings: &ReductionSettings,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<StrengthReduction> {
        let ReductionSettings {
            first,
            range: [low, high],
            precision,
            newton,
        } = *settings;
        finite(&[first, low, high, precision], "Strength reduction")?;
        if !(0.0 < low && low <= first && first <= high && precision > 0.0) {
            return Err(invalid(
                "Strength reduction: requires 0 < smallest ≤ first ≤ largest factor and a precision above zero.",
            ));
        }
        let start = self.initial_state();
        let mut trials = Vec::new();
        let mut holds = |factor: Real| -> EResult<Option<SolidState>> {
            let elements = weaken(self.elements(), factor)?;
            let done = self.advance_with(&elements, &start, loads, &newton, check)?;
            trials.push(Trial {
                factor,
                reached: done.reached,
                largest_displacement: done
                    .state
                    .displacements
                    .iter()
                    .fold(0.0, |m, u| m.max(u.abs())),
            });
            Ok(done.is_complete().then_some(done.state))
        };
        let mut stable: Option<(Real, SolidState)> = None;
        let mut collapse: Option<Real> = None;
        let mut factor = first;
        loop {
            match holds(factor)? {
                Some(state) => stable = Some((factor, state)),
                None => collapse = Some(factor),
            }
            factor = match (&stable, collapse) {
                (Some((s, _)), Some(c)) if c - s <= precision * s => break,
                (Some((s, _)), Some(c)) => 0.5 * (s + c),
                (Some((s, _)), None) if *s >= high => break,
                (Some((s, _)), None) => (1.3 * s).min(high),
                (None, Some(c)) if c <= low => {
                    return Err(invalid(format!(
                        "Strength reduction: there is no equilibrium even with the strength divided by {low}; check the loads, the strength, and its units."
                    )))
                }
                (None, Some(c)) => (c / 1.3).max(low),
                (None, None) => break,
            };
        }
        match stable {
            Some((factor, state)) => Ok(StrengthReduction {
                factor,
                collapse,
                trials,
                state,
            }),
            None => Err(invalid("Strength reduction: no trial was made.")),
        }
    }
}

fn weaken(elements: &[SolidElement], factor: Real) -> EResult<Vec<SolidElement>> {
    let mut any = false;
    let weak = elements
        .iter()
        .map(|e| {
            Ok(match e.weakened(factor)? {
                Some(weak) => {
                    any = true;
                    weak
                }
                None => e.clone(),
            })
        })
        .collect::<EResult<_>>()?;
    if !any {
        return Err(invalid(
            "Strength reduction: no material has strength; give one a Mohr-Coulomb or Drucker-Prager law.",
        ));
    }
    Ok(weak)
}
