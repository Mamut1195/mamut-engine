//! Results of the analyses of vibration.
use super::*;

/// Amplitude and phase of some values at each frequency: in time, each one is
/// `amplitude · cos(ωt + phase)`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Waves<T> {
    /// Greatest value of the cycle.
    pub amplitude: Vec<T>,
    /// Angle ahead of the cosine, rad.
    pub phase: Vec<T>,
}

/// Steady vibration at some frequencies, without the static loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Harmonic {
    /// Frequencies, Hz.
    pub frequencies: Vec<f64>,
    /// Frequencies of the modes, Hz; none in the direct solution.
    pub natural_frequencies: Vec<f64>,
    /// Elastic force on the ground, global `[X, Y, Z]`; the dampers that reach it add theirs.
    pub base_force: Waves<[f64; 3]>,
    /// The greatest one along each global axis that has some.
    pub peaks: Vec<HarmonicPeak>,
    /// The requested nodes.
    pub nodes: Vec<HarmonicNode>,
    /// The requested members and springs.
    pub members: Vec<HarmonicMember>,
    /// Force of each damper.
    pub dampers: Vec<DamperWave>,
}

/// Greatest force on the ground along a global axis.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HarmonicPeak {
    /// Case with every value at that instant of the cycle; they act together.
    pub case: String,
    /// Case half a cycle later.
    pub opposite: String,
    /// Frequency, Hz.
    pub frequency: f64,
    /// Global direction.
    pub direction: [f64; 3],
}

/// Vibration of a node.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HarmonicNode {
    /// Node identifier.
    pub id: u32,
    /// Relative to the ground: length and rad.
    pub displacements: Waves<[f64; 6]>,
    /// Absolute: length per s² and rad/s².
    pub accelerations: Waves<[f64; 6]>,
    /// Elastic: force and moment.
    pub reactions: Waves<[f64; 6]>,
}

/// Vibration of a member.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HarmonicMember {
    /// Member or spring identifier.
    pub id: u32,
    /// In the order of [`MemberResults::end_forces`].
    #[serde(rename = "end_forces_local")]
    pub end_forces: Waves<Vec<f64>>,
}

/// Force of a damper at each frequency, positive in tension.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DamperWave {
    /// Identifier.
    pub id: String,
    /// Greatest value of the cycle.
    pub amplitude: Vec<f64>,
    /// Angle ahead of the cosine, rad.
    pub phase: Vec<f64>,
}

/// Force of a damper in each step, positive in tension.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DamperHistory {
    /// Identifier.
    pub id: String,
    /// Forces.
    pub forces: Vec<f64>,
}

impl Harmonic {
    /// Finds a requested node.
    pub fn node(&self, id: u32) -> Option<&HarmonicNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
    /// Finds a requested member or spring.
    pub fn member(&self, id: u32) -> Option<&HarmonicMember> {
        self.members.iter().find(|m| m.id == id)
    }
}

impl Scale {
    /// Amplitudes with their units; phases have none.
    pub(super) fn harmonic(&self, found: &mut Harmonic, identities: &[Identity]) {
        let radian = UnitSystem::Si.unit(Dimension::ANGLE);
        for value in found.base_force.amplitude.iter_mut().flatten() {
            *value = self.force.from_si(*value);
        }
        for node in &mut found.nodes {
            let motions = [&mut node.displacements, &mut node.accelerations];
            for row in motions.into_iter().flat_map(|w| &mut w.amplitude) {
                six(row, self.length, radian);
            }
            for row in &mut node.reactions.amplitude {
                six(row, self.force, self.moment);
            }
        }
        for member in &mut found.members {
            for row in &mut member.end_forces.amplitude {
                self.end_forces(member.id, row, identities);
            }
        }
        for value in found.dampers.iter_mut().flat_map(|d| &mut d.amplitude) {
            *value = self.force.from_si(*value);
        }
    }
}
