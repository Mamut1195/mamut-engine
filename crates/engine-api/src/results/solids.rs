//! Results of `solids`, and their units. Nodes and cells are counted from 0, as in the mesh.
//! Vectors have the axes of the domain: two in the plane and three in space.
use super::masonry::Convert;
use super::Scale;
use serde::Deserialize;

/// Results of `solids`, each list in the order given.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidResults {
    /// `None` when the input lists its nodes and cells.
    #[serde(default)]
    pub mesh: Option<SolidMesh>,
    /// Flows of water.
    #[serde(default)]
    pub seepage: Vec<SolidFlow>,
    /// Heat runs.
    #[serde(default)]
    pub heat: Vec<SolidHeatRun>,
    /// Stages of loads.
    #[serde(default)]
    pub stages: Vec<SolidStage>,
    /// Safety factors.
    #[serde(default)]
    pub strength_reductions: Vec<SolidReduction>,
}

/// Mesh that the engine made from blocks.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidMesh {
    /// Coordinates.
    pub nodes: Vec<Vec<f64>>,
    /// Nodes of each cell.
    pub cells: Vec<Vec<usize>>,
}

/// Steady seepage.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidFlow {
    /// ID.
    pub flow: String,
    /// At each node.
    pub heads: Vec<f64>,
    /// At each node.
    pub pore_pressures: Vec<f64>,
    /// Of the places with a head and of the exits.
    pub discharges: Vec<SolidDischarge>,
    /// Of the integration points.
    pub largest_gradient: SolidGradient,
    /// Points of the surface on the sides of the cells, without order.
    #[serde(default)]
    pub free_surface: Vec<Vec<f64>>,
    /// If asked for.
    #[serde(default)]
    pub points: Vec<SolidFlowPoint>,
}

/// Water that crosses a place.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidDischarge {
    /// ID.
    pub place: String,
    /// That enters the body, volume per second; negative where it leaves.
    pub inflow: f64,
}

/// Largest gradient of a flow.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidGradient {
    /// Change of head per length.
    pub gradient: f64,
    /// Where it is.
    pub cell: usize,
    /// Of the integration point.
    pub position: Vec<f64>,
}

/// Seepage at an integration point.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidFlowPoint {
    /// Where it is.
    pub cell: usize,
    /// Coordinates.
    pub position: Vec<f64>,
    /// Change of head per length.
    pub gradient: Vec<f64>,
    /// Of Darcy, length per second.
    pub velocity: Vec<f64>,
}

/// Heat run. Temperatures are in the degrees of the input.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidHeatRun {
    /// ID.
    pub run: String,
    /// At the end of each interval, or the steady one.
    pub states: Vec<SolidHeatState>,
    /// Of all the steps; `None` in a steady run.
    #[serde(default)]
    pub largest: Option<SolidHeatPeak>,
}

/// Temperatures of the body at one time.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidHeatState {
    /// `None` in a steady run.
    #[serde(default)]
    pub interval: Option<String>,
    /// Since the start, s.
    #[serde(default)]
    pub time: Option<f64>,
    /// At each node.
    pub temperatures: Vec<f64>,
    /// If asked for.
    #[serde(default)]
    pub points: Vec<SolidHeatPoint>,
}

/// Highest temperature of a heat run.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidHeatPeak {
    /// In the degrees of the input.
    pub temperature: f64,
    /// Where it is.
    pub node: usize,
    /// When, s.
    pub time: f64,
}

/// Heat at an integration point.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidHeatPoint {
    /// Where it is.
    pub cell: usize,
    /// Coordinates.
    pub position: Vec<f64>,
    /// K/m in every system.
    pub gradient: Vec<f64>,
    /// W/m² in every system.
    pub flux: Vec<f64>,
}

/// Stage of loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidStage {
    /// ID.
    pub stage: String,
    /// Part of the change of load that found equilibrium: under 1, the results are those of
    /// that load.
    pub reached: f64,
    /// Why there are no results.
    #[serde(default)]
    pub reason: Option<String>,
    /// Everything else; `None` with a reason.
    #[serde(flatten)]
    pub state: Option<SolidState>,
}

/// Body in equilibrium.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidState {
    /// Of each node.
    pub displacements: Vec<Vec<f64>>,
    /// Of the ground on each support, along its axes.
    pub reactions: Vec<SolidReaction>,
    /// Of all the supports, each node once.
    pub total_reaction: Vec<f64>,
    /// Smooth, at the nodes of each material.
    pub stresses: Vec<SolidStresses>,
    /// Estimated for the whole body, relative.
    pub stress_error: f64,
    /// The one with most of that error.
    pub worst_cell: usize,
    /// `None` without tension.
    #[serde(default)]
    pub largest_tension: Option<SolidStressPeak>,
    /// `None` without compression.
    #[serde(default)]
    pub largest_compression: Option<SolidStressPeak>,
    /// Largest accumulated one of each cell; empty if nothing yields.
    #[serde(default)]
    pub plastic_strains: Vec<f64>,
    /// If asked for.
    #[serde(default)]
    pub points: Vec<SolidStressPoint>,
}

/// Force on a support.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidReaction {
    /// ID of its place.
    pub place: String,
    /// Zero along the axes that it does not hold.
    pub force: Vec<f64>,
}

/// Effective stresses of a material.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidStresses {
    /// ID.
    pub material: String,
    /// Those of its cells.
    pub nodes: Vec<usize>,
    /// At each of `nodes`: xx, yy, zz, xy, and in space also yz and zx, tension positive.
    pub stresses: Vec<Vec<f64>>,
    /// At each of `nodes`, the three principal ones, from the largest to the smallest, tension
    /// positive. In the plane, one of them is zz.
    pub principal: Vec<[f64; 3]>,
}

/// Largest principal stress.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidStressPeak {
    /// Without sign.
    pub stress: f64,
    /// Where it is.
    pub node: usize,
    /// Where it is.
    pub material: String,
}

/// Stress at an integration point.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidStressPoint {
    /// Where it is.
    pub cell: usize,
    /// Coordinates.
    pub position: Vec<f64>,
    /// Effective, as in [`SolidStresses`].
    pub stress: Vec<f64>,
    /// Accumulated.
    pub plastic_strain: f64,
}

/// Safety factor by strength reduction.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidReduction {
    /// The one whose loads act.
    pub stage: String,
    /// The largest one with equilibrium.
    pub factor: f64,
    /// The smallest one without it; `None` if the body held at the largest one asked for.
    #[serde(default)]
    pub collapse: Option<f64>,
    /// In the order made.
    pub trials: Vec<SolidTrial>,
    /// Of each node, with the strength over `factor`.
    pub displacements: Vec<Vec<f64>>,
    /// Of each cell, with the strength over `factor`.
    pub plastic_strains: Vec<f64>,
}

/// Factor tried in a strength reduction.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SolidTrial {
    /// What divides the strength.
    pub factor: f64,
    /// Part of the loads with equilibrium.
    pub reached: f64,
    /// Along one axis.
    pub largest_displacement: f64,
}

impl SolidResults {
    pub(super) fn scale(&mut self, to: &Scale) {
        if let Some(mesh) = &mut self.mesh {
            mesh.nodes.convert(to.length);
        }
        self.seepage.iter_mut().for_each(|part| part.scale(to));
        let states = self.heat.iter_mut().flat_map(|run| &mut run.states);
        for point in states.flat_map(|state| &mut state.points) {
            point.position.convert(to.length);
        }
        let states = self.stages.iter_mut().flat_map(|stage| &mut stage.state);
        states.for_each(|part| part.scale(to));
        for reduction in &mut self.strength_reductions {
            reduction.displacements.convert(to.length);
            for trial in &mut reduction.trials {
                trial.largest_displacement.convert(to.length);
            }
        }
    }
}

impl SolidFlow {
    fn scale(&mut self, to: &Scale) {
        self.heads.convert(to.length);
        self.pore_pressures.convert(to.stress);
        for discharge in &mut self.discharges {
            for _ in 0..3 {
                discharge.inflow.convert(to.length);
            }
        }
        self.largest_gradient.position.convert(to.length);
        self.free_surface.convert(to.length);
        for point in &mut self.points {
            point.position.convert(to.length);
            point.velocity.convert(to.length);
        }
    }
}

impl SolidState {
    fn scale(&mut self, to: &Scale) {
        self.displacements.convert(to.length);
        for reaction in &mut self.reactions {
            reaction.force.convert(to.force);
        }
        self.total_reaction.convert(to.force);
        for material in &mut self.stresses {
            material.stresses.convert(to.stress);
            let principal = material.principal.iter_mut().flatten();
            principal.for_each(|v| v.convert(to.stress));
        }
        for peak in [&mut self.largest_tension, &mut self.largest_compression] {
            peak.iter_mut().for_each(|p| p.stress.convert(to.stress));
        }
        for point in &mut self.points {
            point.position.convert(to.length);
            point.stress.convert(to.stress);
        }
    }
}
