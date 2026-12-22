//! Typed reading of `results/1`.
use crate::ApiError;
use serde::Deserialize;

/// Complete results of an analysis. Lists that the method does not produce are empty.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Results {
    /// One entry per load case.
    pub cases: Vec<CaseResults>,
    /// One entry per combination; in P-Delta, `pDelta` has gravity and lateral together.
    pub combinations: Vec<CombinationResults>,
    /// Vibration modes, by ascending frequency.
    pub modes: Vec<Mode>,
    /// Response spectrum: one per direction and, last, their combination.
    pub envelopes: Vec<Envelope>,
    #[serde(default)]
    buckling: Option<Buckling>,
    /// Causes of the warnings.
    #[serde(rename = "diagnostics")]
    warnings: Vec<Warning>,
    #[serde(skip)]
    document: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Warning {
    code: String,
    cause: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Buckling {
    modes: Vec<BucklingMode>,
}

/// Results of one case or combination.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CaseResults {
    /// Case name.
    pub case: String,
    /// Nodes.
    pub nodes: Vec<NodeResults>,
    /// Members and springs.
    pub members: Vec<MemberResults>,
    /// Walls and slabs.
    #[serde(default)]
    pub shells: Vec<ShellResults>,
}

/// Results of a combination.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CombinationResults {
    /// Combination identifier.
    pub id: String,
    /// Its values.
    pub results: CaseResults,
}

/// Global displacements and reactions of a node.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct NodeResults {
    /// Node identifier.
    pub id: u32,
    /// `[Ux, Uy, Uz, Rx, Ry, Rz]`, m and rad.
    pub displacements: [f64; 6],
    /// `[Fx, Fy, Fz, Mx, My, Mz]`, N and N·m.
    pub reactions: [f64; 6],
}

impl NodeResults {
    /// Displacement along X, m.
    pub fn ux(&self) -> f64 {
        self.displacements[0]
    }
    /// Displacement along Y, m.
    pub fn uy(&self) -> f64 {
        self.displacements[1]
    }
    /// Displacement along Z, m.
    pub fn uz(&self) -> f64 {
        self.displacements[2]
    }
    /// Rotation about X, rad.
    pub fn rx(&self) -> f64 {
        self.displacements[3]
    }
    /// Rotation about Y, rad.
    pub fn ry(&self) -> f64 {
        self.displacements[4]
    }
    /// Rotation about Z, rad.
    pub fn rz(&self) -> f64 {
        self.displacements[5]
    }
}

/// Internal force of a member, in its local axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Force {
    /// Axial force, positive in tension.
    N,
    /// Shear along local y.
    Vy,
    /// Shear along local z.
    Vz,
    /// Torsion.
    T,
    /// Moment about local y.
    My,
    /// Moment about local z.
    Mz,
}

/// Internal forces of a member or spring.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MemberResults {
    /// Member identifier.
    pub id: u32,
    /// Actions on both ends in local axes, by node and DOF of the element.
    #[serde(rename = "end_forces_local")]
    pub end_forces: Vec<f64>,
    /// Sections along the member.
    pub stations: Vec<Station>,
    extremes: Vec<Extremes>,
}

/// Internal forces at one section.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Station {
    /// x/L from the first node.
    pub position: f64,
    /// `[N, Vy, Vz, T, My, Mz]`, N and N·m.
    #[serde(rename = "forces_local")]
    pub forces: [f64; 6],
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Extremes {
    field: Force,
    max: Extreme,
    min: Extreme,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Extreme {
    value: f64,
}

impl MemberResults {
    /// Minimum and maximum of a force along the member.
    pub fn range(&self, force: Force) -> Option<(f64, f64)> {
        self.extremes
            .iter()
            .find(|e| e.field == force)
            .map(|e| (e.min.value, e.max.value))
    }
}

/// Internal forces of a wall or slab element.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ShellResults {
    /// Shell identifier.
    pub id: u32,
    /// The center and then the corners, in node order.
    pub points: Vec<ShellPoint>,
}

/// Forces per meter of width at a point of a shell.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ShellPoint {
    /// Natural coordinates, from -1 to 1.
    pub position: [f64; 2],
    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]`, N/m and N·m/m.
    pub resultants: [f64; 8],
}

/// Vibration mode.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Mode {
    /// Period, s; none for a rigid motion.
    pub period: Option<f64>,
    /// Frequency, Hz.
    pub frequency_hz: f64,
    /// Shape normalized to unit modal mass.
    pub shape: Vec<NodeResults>,
    /// One entry per direction.
    pub participation: Vec<Participation>,
}

/// Participation of a mode in one direction.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Participation {
    /// Global direction.
    pub direction: [f64; 3],
    /// Effective mass, kg.
    pub effective_mass: f64,
    /// Effective mass of this mode and the previous ones over the total.
    pub cumulative_mass_fraction: Option<f64>,
}

/// Buckling mode.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BucklingMode {
    /// Factor on the reference case at which the structure buckles.
    #[serde(rename = "eigenvalue")]
    pub factor: f64,
    /// Shape, without a physical magnitude.
    pub shape: Vec<NodeResults>,
}

/// Maximum values of a response spectrum analysis; they are not simultaneous.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Envelope {
    /// Direction; none for the combination of all of them.
    pub direction: Option<[f64; 3]>,
    /// Nodes.
    pub nodes: Vec<NodeResults>,
    /// Base shear, N.
    pub base_shear: f64,
}

// The engine writes ascending ids; the scan covers any other order.
fn find<T>(items: &[T], id: u32, key: fn(&T) -> u32) -> Option<&T> {
    match items.binary_search_by_key(&id, key) {
        Ok(found) => items.get(found),
        Err(_) => items.iter().find(|item| key(item) == id),
    }
}

impl CaseResults {
    /// Finds a node.
    pub fn node(&self, id: u32) -> Option<&NodeResults> {
        find(&self.nodes, id, |n| n.id)
    }
    /// Finds a member or spring.
    pub fn member(&self, id: u32) -> Option<&MemberResults> {
        find(&self.members, id, |m| m.id)
    }
    /// Finds a wall or slab element.
    pub fn shell(&self, id: u32) -> Option<&ShellResults> {
        find(&self.shells, id, |s| s.id)
    }
}

impl Results {
    pub(crate) fn read(document: String) -> Result<Self, ApiError> {
        let mut results: Self =
            serde_json::from_str(&document).map_err(|e| ApiError::InvalidInput(e.to_string()))?;
        results.document = document;
        Ok(results)
    }

    /// Finds a load case.
    pub fn case(&self, name: &str) -> Option<&CaseResults> {
        self.cases.iter().find(|c| c.case == name)
    }

    /// Finds a combination.
    pub fn combination(&self, id: &str) -> Option<&CaseResults> {
        self.combinations
            .iter()
            .find(|c| c.id == id)
            .map(|c| &c.results)
    }

    /// Buckling modes, by ascending factor.
    pub fn buckling_modes(&self) -> &[BucklingMode] {
        self.buckling.as_ref().map_or(&[], |b| &b.modes)
    }

    /// Warnings as `code: cause`.
    pub fn warnings(&self) -> impl Iterator<Item = String> + '_ {
        self.warnings
            .iter()
            .map(|w| format!("{}: {}", w.code, w.cause))
    }

    /// The original `results/1` document.
    pub fn to_json(&self) -> &str {
        &self.document
    }
}
