//! Loads that act together with the state of a stage without staying.
use super::solve::{PartState, StageState, Track};
use super::{invalid, Job};
use crate::finite;
use engine_contracts::MemberLoad;
use engine_core::{EResult, Real};

/// State of a stage with its own factors, and loads that act then and go.
///
/// Without second order the structure is linear, so the state of the stage splits in two that
/// add up: the effect of the tendons since they were stressed, and the rest.
///
/// With [`super::Job::second_order`] nothing adds up. With both factors 1, the loads act on the
/// structure as the stage leaves it. With others, the construction is followed again with every
/// load, settlement, and shrinkage by `factor` and the forces that the tendons had by
/// `prestress_factor`, and the loads act on what results.
#[derive(Clone, Debug, PartialEq)]
pub struct Combination {
    /// Name.
    pub id: String,
    /// Position of the stage.
    pub stage: usize,
    /// What multiplies everything of the stage except its prestress.
    pub factor: Real,
    /// What multiplies the effect of the tendons.
    pub prestress_factor: Real,
    /// Cases of the model, by position, and their factors, on the structure of the stage and
    /// with the modulus of that time.
    pub loads: Vec<(usize, Real)>,
    /// Whether the forces of the members include the part of the tendons that balances itself
    /// in each section, their force at its distance from the axis. Without it, the moments of
    /// prestress are the secondary ones, and a section that has the tendons as steel resists
    /// the result.
    pub primary: bool,
}

/// `loads` multiplied by a factor, added to a list.
fn append(list: &mut Vec<MemberLoad>, loads: &[MemberLoad], factor: Real) -> EResult<()> {
    if factor != 0.0 {
        for load in loads {
            list.push(load.scaled(factor)?);
        }
    }
    Ok(())
}

pub(super) fn add(sum: &mut [Real], values: &[Real], factor: Real) {
    for (sum, v) in sum.iter_mut().zip(values) {
        *sum += factor * v;
    }
}

impl Track {
    /// `self += factor · other`, for two states of the same structure.
    pub(super) fn add(&mut self, other: &Track, factor: Real) -> EResult<()> {
        add(&mut self.u, &other.u, factor);
        add(&mut self.nodal, &other.nodal, factor);
        for (mine, theirs) in self.twist.iter_mut().zip(&other.twist) {
            add(mine, theirs, factor);
        }
        for (mine, theirs) in self.parts.iter_mut().zip(&other.parts) {
            let Some(theirs) = theirs else { continue };
            let mine = mine.get_or_insert_with(|| PartState {
                w: vec![0.0; theirs.w.len()],
                strain: [0.0; 6],
                loads: vec![],
                nodal: vec![0.0; theirs.nodal.len()],
                born: vec![],
            });
            add(&mut mine.w, &theirs.w, factor);
            add(&mut mine.strain, &theirs.strain, factor);
            add(&mut mine.nodal, &theirs.nodal, factor);
            append(&mut mine.loads, &theirs.loads, factor)?;
        }
        for (mine, theirs) in self.tendons.iter_mut().zip(&other.tendons) {
            let Some(theirs) = theirs else { continue };
            add(
                mine.get_or_insert_with(|| vec![0.0; theirs.len()]),
                theirs,
                factor,
            );
        }
        Ok(())
    }
}

impl Combination {
    pub(super) fn check(&self, job: &Job<'_>) -> EResult<()> {
        finite(&[self.factor, self.prestress_factor])?;
        finite(&self.loads.iter().map(|l| l.1).collect::<Vec<_>>())?;
        if self.stage >= job.stages.len() {
            return Err(invalid(format!(
                "combination {} is of a stage that does not exist.",
                self.id
            )));
        }
        Ok(())
    }

    /// Whether the loads act on the stage as it is.
    pub(super) fn plain(&self) -> bool {
        self.pair() == [1.0, 1.0]
    }

    pub(super) fn pair(&self) -> [Real; 2] {
        [self.factor, self.prestress_factor]
    }

    /// The state of the stage by its factors, on top of that of the loads.
    pub(super) fn track(&self, state: &StageState, live: Track) -> EResult<Track> {
        let mut sum = live;
        sum.add(&state.total, self.factor)?;
        if let Some(prestress) = &state.prestress {
            sum.add(prestress, self.prestress_factor - self.factor)?;
        }
        Ok(sum)
    }
}
