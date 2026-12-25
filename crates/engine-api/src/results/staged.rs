//! Results of `stagedConstruction` that are not those of a case.
use super::{CaseResults, Results, Scale};
use serde::Deserialize;

/// Stages, tendons, and columns of [`Structure::staged_construction`].
///
/// [`Structure::staged_construction`]: crate::Structure::staged_construction
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct StagedResults {
    /// In order; the accumulated results of each one are [`Results::case`] with its id.
    pub stages: Vec<StageResults>,
    /// Tendons after stressing.
    #[serde(default)]
    pub tendons: Vec<TendonResults>,
    /// Shortening of columns, if it was asked for.
    #[serde(default)]
    pub columns: Vec<ColumnShortening>,
}

/// A stage.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StageResults {
    /// Its identifier.
    pub id: String,
    /// When it happens.
    pub time: f64,
    /// Sum of the loads that act by then, global axes.
    pub load: [f64; 3],
    /// Force of each stressed tendon at its end.
    #[serde(default)]
    pub tendons: Vec<TendonForce>,
    /// What changes in it, with the time since the one before, if it was asked for.
    pub change: Option<CaseResults>,
}

/// Force of a tendon in a stage.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TendonForce {
    /// The tendon.
    pub id: String,
    /// One per chord.
    pub forces: Vec<f64>,
}

/// Tendon cut into chords.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TendonResults {
    /// Its identifier.
    pub id: String,
    /// Distance of both ends of each chord along the line of the tendon.
    pub places: Vec<[f64; 2]>,
    /// Member or shell that holds each chord.
    pub parts: Vec<u32>,
    /// Force of each chord just after stressing, or before the transfer.
    pub stressed: Vec<f64>,
    /// Extension of the steel at the jacks, without the shortening of the structure; none with
    /// a given force.
    pub elongation: Option<f64>,
}

/// Shortening of a column.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ColumnShortening {
    /// Its identifier.
    pub id: String,
    /// From the lowest node up.
    pub levels: Vec<LevelShortening>,
}

/// Shortening of a column at one of its nodes; lengths positive down.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LevelShortening {
    /// The node.
    pub node: u32,
    /// Stage that builds it.
    pub stage: String,
    /// How much the level below had gone down when this one was built.
    pub before: f64,
    /// How much this node goes down since it was built.
    pub after: f64,
    /// `after` less that of the reference column.
    pub differential: f64,
    /// How much higher to build it, so that it ends at its design level.
    pub raised: f64,
    /// How much longer to make the column below it.
    pub longer: f64,
}

impl Scale {
    pub(super) fn staged(&self, staged: &mut StagedResults) {
        for stage in &mut staged.stages {
            stage.load = stage.load.map(|v| self.force.from_si(v));
            for force in stage.tendons.iter_mut().flat_map(|t| &mut t.forces) {
                *force = self.force.from_si(*force);
            }
        }
        for tendon in &mut staged.tendons {
            for place in tendon.places.as_flattened_mut() {
                *place = self.length.from_si(*place);
            }
            for force in &mut tendon.stressed {
                *force = self.force.from_si(*force);
            }
            tendon.elongation = tendon.elongation.map(|v| self.length.from_si(v));
        }
        for level in staged.columns.iter_mut().flat_map(|c| &mut c.levels) {
            for value in [
                &mut level.before,
                &mut level.after,
                &mut level.differential,
                &mut level.raised,
                &mut level.longer,
            ] {
                *value = self.length.from_si(*value);
            }
        }
    }
}

impl Results {
    /// Forces of a tendon at the end of a stage of
    /// [`Structure::staged_construction`](crate::Structure::staged_construction), one per
    /// chord; none before it is stressed.
    pub fn tendon_forces(&self, stage: &str, tendon: &str) -> Option<&[f64]> {
        let stages = &self.staged.as_ref()?.stages;
        let stage = stages.iter().find(|s| s.id == stage)?;
        let found = stage.tendons.iter().find(|t| t.id == tendon)?;
        Some(&found.forces)
    }
}
