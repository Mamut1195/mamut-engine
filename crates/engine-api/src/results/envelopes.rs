//! Envelopes of [`Structure::load_envelope`](crate::Structure::load_envelope), and their units.
use super::{Drift, GroundPressure, MemberPressure, Scale};
use engine_core::units::UnitExpression;
use serde::Deserialize;

/// Greatest and least value of every response over some cases and combinations, each with the
/// one that gives it and with what acts at the same time.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LoadEnvelope {
    /// Identifier.
    pub id: String,
    /// Its cases and combinations. On a tie, the first one governs.
    pub of: Vec<String>,
    /// Nodes.
    pub nodes: Vec<NodePeaks>,
    /// Members and springs.
    pub members: Vec<LinePeaks>,
    /// Walls and slabs.
    #[serde(default)]
    pub shells: Vec<ShellPeaks>,
    /// Stories.
    #[serde(default)]
    pub stories: Vec<StoryPeaks>,
    /// Strips.
    #[serde(default)]
    pub strips: Vec<LinePeaks<String>>,
    /// Ground under walls and slabs.
    #[serde(default)]
    pub ground: Vec<GroundPeaks>,
    /// Ground along Winkler members, one per bed of `member_beds`.
    #[serde(default)]
    pub member_ground: Vec<MemberGroundPeaks>,
}

/// Both extremes of a row of responses.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RowPeaks {
    /// Where each response is greatest.
    pub maximum: Peaks,
    /// Where each response is least.
    pub minimum: Peaks,
}

/// One extreme of each response of a row.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Peaks {
    /// Row `i` has all the responses when the `i`-th is extreme: its own value is in the place
    /// `i`. `None` where a spectrum does not say what acts with it.
    pub rows: Vec<Vec<Option<f64>>>,
    /// Case or combination of each row.
    pub from: Vec<String>,
    /// Where along the member or strip, x/L; only in [`LinePeaks::extremes`].
    #[serde(default)]
    pub at: Vec<f64>,
}

impl Peaks {
    /// The extreme of the response in place `i`.
    pub fn value(&self, i: usize) -> Option<f64> {
        *self.rows.get(i)?.get(i)?
    }
}

/// Node of an envelope.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct NodePeaks {
    /// Node identifier.
    pub id: u32,
    /// `[Ux, Uy, Uz, Rx, Ry, Rz]`.
    pub displacements: RowPeaks,
    /// `[Fx, Fy, Fz, Mx, My, Mz]`.
    pub reactions: RowPeaks,
}

/// Member or strip of an envelope.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LinePeaks<I = u32> {
    /// Identifier.
    pub id: I,
    /// At each section that all the cases have.
    pub stations: Vec<StationPeaks>,
    /// Over all its sections, also those where the diagrams of only one combination turn.
    pub extremes: RowPeaks,
}

/// Section of a member or strip in an envelope: `[N, Vy, Vz, T, My, Mz]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StationPeaks {
    /// x/L from the start.
    pub position: f64,
    /// Where each force is greatest.
    pub maximum: Peaks,
    /// Where each force is least.
    pub minimum: Peaks,
}

/// Wall or slab of an envelope.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ShellPeaks {
    /// Shell identifier.
    pub id: u32,
    /// The center and then the corners, in node order.
    pub points: Vec<ShellPointPeaks>,
}

/// Point of a wall or slab in an envelope.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ShellPointPeaks {
    /// Natural coordinates.
    pub position: [f64; 2],
    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]`, per width.
    pub resultants: RowPeaks,
}

/// Story of an envelope, with the forces of [`StoryResults`](super::StoryResults).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StoryPeaks {
    /// Story identifier.
    pub id: String,
    /// Just above the lower level.
    pub bottom: RowPeaks,
    /// Just below the upper level.
    pub top: RowPeaks,
    /// Drift along X; none without two nodes on a vertical line.
    pub drift_x: Option<DriftPeaks>,
    /// Drift along Y.
    pub drift_y: Option<DriftPeaks>,
    /// The part of each group.
    pub groups: Vec<GroupPeaks>,
}

/// Group of a story in an envelope.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GroupPeaks {
    /// Group identifier.
    pub id: String,
    /// Just above the lower level.
    pub bottom: RowPeaks,
    /// Just below the upper level.
    pub top: RowPeaks,
}

/// Extreme drifts of a story.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DriftPeaks {
    /// The greatest.
    pub max: DriftPeak,
    /// The least.
    pub min: DriftPeak,
}

/// Drift and what gives it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DriftPeak {
    /// Its value and its line.
    #[serde(flatten)]
    pub drift: Drift,
    /// Case or combination.
    pub from: String,
}

/// Bed of ground in an envelope.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GroundPeaks {
    /// Bed identifier.
    pub id: String,
    /// Force of the ground on the shells, global axes.
    pub force: RowPeaks,
    /// Pressure at its nodes.
    pub pressure: PressurePeaks,
}

/// Ground along the members of a bed in an envelope.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MemberGroundPeaks {
    /// Bed identifier.
    pub id: String,
    /// Force of the ground on the members, global axes.
    pub force: RowPeaks,
    /// Its moment about their middle.
    pub moment: RowPeaks,
    /// Pressure at the stations, if the bed has a width.
    #[serde(default)]
    pub pressure: Option<MemberPressurePeaks>,
}

/// Extreme pressures along the members of a bed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MemberPressurePeaks {
    /// The greatest.
    pub max: MemberPressurePeak,
    /// The least; negative where the ground would have to pull.
    pub min: MemberPressurePeak,
}

/// Pressure along a member and what gives it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MemberPressurePeak {
    /// Its value and its place.
    #[serde(flatten)]
    pub pressure: MemberPressure,
    /// Case or combination.
    pub from: String,
}

/// Extreme pressures of a bed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PressurePeaks {
    /// The greatest.
    pub max: PressurePeak,
    /// The least; negative where the ground would have to pull.
    pub min: PressurePeak,
}

/// Pressure and what gives it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PressurePeak {
    /// Its value and its node.
    #[serde(flatten)]
    pub pressure: GroundPressure,
    /// Case or combination.
    pub from: String,
}

impl Peaks {
    fn scale(&mut self, units: &[Option<UnitExpression>]) {
        for row in &mut self.rows {
            for (value, unit) in row.iter_mut().zip(units) {
                *value = match (*value, unit) {
                    (Some(value), Some(unit)) => Some(unit.from_si(value)),
                    (value, _) => value,
                };
            }
        }
    }
}

impl RowPeaks {
    fn scale(&mut self, units: &[Option<UnitExpression>]) {
        self.maximum.scale(units);
        self.minimum.scale(units);
    }
}

impl<I> LinePeaks<I> {
    fn scale(&mut self, units: &[Option<UnitExpression>]) {
        for station in &mut self.stations {
            station.maximum.scale(units);
            station.minimum.scale(units);
        }
        self.extremes.scale(units);
    }
}

impl LoadEnvelope {
    pub(super) fn scale(&mut self, to: &Scale) {
        let (length, force, moment) = (Some(to.length), Some(to.force), Some(to.moment));
        let global = [force, force, force, moment, moment, moment];
        for node in &mut self.nodes {
            let units = [length, length, length, None, None, None];
            node.displacements.scale(&units);
            node.reactions.scale(&global);
        }
        self.members.iter_mut().for_each(|m| m.scale(&global));
        self.strips.iter_mut().for_each(|s| s.scale(&global));
        for point in self.shells.iter_mut().flat_map(|s| &mut s.points) {
            // A moment per width is a force.
            let (n, m) = (Some(to.per_length), force);
            point.resultants.scale(&[n, n, n, m, m, m, n, n]);
        }
        for story in &mut self.stories {
            story.bottom.scale(&global);
            story.top.scale(&global);
            for group in &mut story.groups {
                group.bottom.scale(&global);
                group.top.scale(&global);
            }
        }
        for bed in &mut self.member_ground {
            bed.force.scale(&[force; 3]);
            bed.moment.scale(&[moment; 3]);
            if let Some(ends) = &mut bed.pressure {
                for peak in [&mut ends.max, &mut ends.min] {
                    peak.pressure.pressure = to.stress.from_si(peak.pressure.pressure);
                }
            }
        }
        for bed in &mut self.ground {
            bed.force.scale(&[force; 3]);
            for peak in [&mut bed.pressure.max, &mut bed.pressure.min] {
                peak.pressure.pressure = to.stress.from_si(peak.pressure.pressure);
            }
        }
    }
}
