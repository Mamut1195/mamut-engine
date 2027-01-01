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
    /// Whether it turns, and its values are moments.
    #[serde(default)]
    pub rotation: bool,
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
    /// Whether it turns, and its values are moments: positive where the second node turns
    /// faster than the first one about the direction.
    #[serde(default)]
    pub rotation: bool,
    /// Forces.
    pub forces: Vec<f64>,
}

/// States in time of a nonlinear response. Every list has one value per instant of `index`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StateHistories {
    /// Instants: the time is this number by [`TimeHistory::time_step`].
    pub index: Vec<usize>,
    /// The requested hinges.
    pub hinges: Vec<HingeHistory>,
    /// The requested isolators.
    pub isolators: Vec<IsolatorHistory>,
    /// Every story, if they were requested.
    pub stories: Vec<StoryHistory>,
}

/// A plastic hinge in time, with the values of [`HingeState`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HingeHistory {
    /// Member.
    pub member: u32,
    /// Its end.
    pub end: crate::HingeEnd,
    /// Plastic rotation about local `[y, z]`, rad.
    pub plastic_rotation: Vec<[f64; 2]>,
    /// Moment about local `[y, z]`.
    pub moment: Vec<[f64; 2]>,
    /// Axial force, positive in tension.
    pub axial_force: Vec<f64>,
    /// Rotation consumed from its curves, rad.
    pub traveled: Vec<f64>,
    /// Moments over what it resists then with its axial force: 1 while it turns.
    pub usage: Vec<f64>,
    /// First instant where it has turned, written or not; `None` if it never does.
    #[serde(default)]
    pub first_turn: Option<usize>,
}

/// An isolator in time, with the values of [`IsolatorState`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct IsolatorHistory {
    /// Identifier.
    pub id: u32,
    /// Horizontal displacement along X and Y.
    pub displacement: Vec<[f64; 2]>,
    /// Horizontal force along X and Y.
    pub force: Vec<[f64; 2]>,
    /// Axial force, positive in tension.
    pub axial_force: Vec<f64>,
    /// Vertical elongation.
    pub elongation: Vec<f64>,
}

/// Drifts of a story in time: in each instant, that of the vertical line where its size is
/// greatest, with its sign. Empty without lines.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StoryHistory {
    /// Identifier.
    pub id: String,
    /// Along X.
    #[serde(default)]
    pub drift_x: Vec<f64>,
    /// Along Y.
    #[serde(default)]
    pub drift_y: Vec<f64>,
}

/// Energy of a group of parts in each step since t = 0, force by length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GroupEnergy {
    /// Identifier.
    pub id: String,
    /// Work of its elements, recoverable or not.
    pub work: Vec<f64>,
    /// Energy spent by its dampers and by the damping of its parts.
    pub damped: Vec<f64>,
}

impl StateHistories {
    /// Finds a requested hinge.
    pub fn hinge(&self, member: u32, end: crate::HingeEnd) -> Option<&HingeHistory> {
        let mut hinges = self.hinges.iter();
        hinges.find(|h| h.member == member && h.end == end)
    }
    /// Finds a requested isolator.
    pub fn isolator(&self, id: u32) -> Option<&IsolatorHistory> {
        self.isolators.iter().find(|i| i.id == id)
    }
    /// Finds a story.
    pub fn story(&self, id: &str) -> Option<&StoryHistory> {
        self.stories.iter().find(|s| s.id == id)
    }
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
    pub(super) fn states(&self, found: &mut StateHistories) {
        for hinge in &mut found.hinges {
            for value in hinge.moment.iter_mut().flatten() {
                *value = self.moment.from_si(*value);
            }
            for value in &mut hinge.axial_force {
                *value = self.force.from_si(*value);
            }
        }
        for isolator in &mut found.isolators {
            let lengths = isolator.displacement.iter_mut().flatten();
            for value in lengths.chain(&mut isolator.elongation) {
                *value = self.length.from_si(*value);
            }
            let forces = isolator.force.iter_mut().flatten();
            for value in forces.chain(&mut isolator.axial_force) {
                *value = self.force.from_si(*value);
            }
        }
    }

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
        for damper in &mut found.dampers {
            let unit = if damper.rotation {
                self.moment
            } else {
                self.force
            };
            for value in &mut damper.amplitude {
                *value = unit.from_si(*value);
            }
        }
    }
}

/// Some random values.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RandomValues<T> {
    /// Root of the mean square.
    pub rms: T,
    /// Mean frequency, Hz.
    pub frequency: T,
    /// Greatest value expected in the duration.
    pub peak: T,
}

/// Stationary random vibration, without the mean.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RandomVibration {
    /// Frequencies of the modes, Hz.
    pub natural_frequencies: Vec<f64>,
    /// Damping ratio of each mode.
    pub damping_ratios: Vec<f64>,
    /// Time of the expected extremes, s.
    pub duration: f64,
    /// Elastic force on the ground, global `[X, Y, Z]`.
    pub base_force: RandomValues<[f64; 3]>,
    /// The requested nodes.
    pub nodes: Vec<RandomNode>,
}

/// Random vibration of a node.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RandomNode {
    /// Node identifier.
    pub id: u32,
    /// Absolute, with the weight of the options: length per s² and rad/s².
    pub accelerations: RandomValues<[f64; 6]>,
}

/// Trains of forces along a line of members.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MovingLoads {
    /// Positions of the unit force, from the start of the line.
    pub positions: Vec<f64>,
    /// Periods of the modes, s; none without crossings with a speed.
    pub periods: Vec<f64>,
    /// Influence line of each control.
    pub influence: Vec<InfluenceLine>,
    /// Crossings.
    pub crossings: Vec<TrainCrossing>,
}

/// Value of a control for a unit force at each position, without the static loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct InfluenceLine {
    /// Control.
    pub control: String,
    /// Name of the value: `N`, `Vy`…, or `Ux`, `Uy`….
    pub component: String,
    /// Values.
    pub values: Vec<f64>,
}

/// A train that went along the line, with the static loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TrainCrossing {
    /// Identifier.
    pub id: String,
    /// Speed, length/s; `None` in a static crossing.
    #[serde(default)]
    pub speed: Option<f64>,
    /// Time between steps, s; `None` in a static crossing.
    #[serde(default)]
    pub time_step: Option<f64>,
    /// Place of the first force in each step, from the start of the line.
    pub fronts: Vec<f64>,
    /// Extremes of the controls.
    pub controls: Vec<ControlExtremes>,
    /// Motion of the requested nodes. A static crossing has only their displacements.
    pub nodes: Vec<NodeHistory>,
}

/// Both extremes of a control.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ControlExtremes {
    /// Control.
    pub control: String,
    /// Greatest value.
    pub maximum: ControlExtreme,
    /// Least value.
    pub minimum: ControlExtreme,
}

/// Extreme of a control.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ControlExtreme {
    /// Case with everything that acts with it.
    pub case: String,
    /// Value.
    pub value: f64,
    /// Place of the first force, from the start of the line.
    pub front: f64,
}

/// Vibration by people.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Footfall {
    /// Frequencies of the modes, Hz.
    pub natural_frequencies: Vec<f64>,
    /// Greatest RMS of a translation, if something moves: that from rest if there is a walk.
    pub worst: Option<FootfallWorst>,
    /// The requested nodes.
    pub nodes: Vec<FootfallNode>,
}

/// Greatest RMS acceleration.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootfallWorst {
    /// Node.
    pub node: u32,
    /// Component.
    pub dof: String,
    /// Steps per second.
    pub pace: f64,
    /// Length per s².
    pub rms: f64,
}

/// Vibration of a node by people.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootfallNode {
    /// Node identifier.
    pub id: u32,
    /// Accelerations at each pace.
    pub paces: Vec<FootfallPace>,
    /// Velocity after one step, length/s and rad/s.
    #[serde(default)]
    pub impulse: Option<FootfallMotion>,
}

/// Accelerations of a node at a pace: length per s² and rad/s².
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootfallPace {
    /// Steps per second.
    pub pace: f64,
    /// RMS of the steady vibration.
    pub rms: [f64; 6],
    /// Peak of the steady vibration.
    pub peak: [f64; 6],
    /// Steady vibration, one row per harmonic.
    pub harmonics: Waves<[f64; 6]>,
    /// During a walk from rest; its RMS is the greatest running one.
    #[serde(default)]
    pub from_rest: Option<FootfallMotion>,
}

/// Peak and RMS, by component.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct FootfallMotion {
    /// Greatest value.
    pub peak: [f64; 6],
    /// RMS.
    pub rms: [f64; 6],
}

impl RandomVibration {
    /// Finds a requested node.
    pub fn node(&self, id: u32) -> Option<&RandomNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
}

impl MovingLoads {
    /// Finds a crossing.
    pub fn crossing(&self, id: &str) -> Option<&TrainCrossing> {
        self.crossings.iter().find(|c| c.id == id)
    }
}

impl TrainCrossing {
    /// Finds the extremes of a control.
    pub fn control(&self, id: &str) -> Option<&ControlExtremes> {
        self.controls.iter().find(|c| c.control == id)
    }
    /// Finds a requested node.
    pub fn node(&self, id: u32) -> Option<&NodeHistory> {
        self.nodes.iter().find(|n| n.id == id)
    }
}

impl Footfall {
    /// Finds a requested node.
    pub fn node(&self, id: u32) -> Option<&FootfallNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
}

impl Scale {
    pub(super) fn random_vibration(&self, found: &mut RandomVibration) {
        let radian = UnitSystem::Si.unit(Dimension::ANGLE);
        let base = &mut found.base_force;
        for value in base.rms.iter_mut().chain(&mut base.peak) {
            *value = self.force.from_si(*value);
        }
        for node in &mut found.nodes {
            six(&mut node.accelerations.rms, self.length, radian);
            six(&mut node.accelerations.peak, self.length, radian);
        }
    }

    pub(super) fn node_history(&self, node: &mut NodeHistory) {
        let radian = UnitSystem::Si.unit(Dimension::ANGLE);
        // Seconds in every system: an acceleration scales as a length.
        let rows = node.displacements.iter_mut().chain(&mut node.velocities);
        for row in rows.chain(&mut node.accelerations) {
            six(row, self.length, radian);
        }
        for value in node.parts.iter_mut().flat_map(|p| &mut p.constant) {
            *value = self.length.from_si(*value);
        }
    }

    pub(super) fn moving_loads(&self, found: &mut MovingLoads) {
        let unit = |component: &str| match component {
            "N" | "Vy" | "Vz" => self.force,
            "T" | "My" | "Mz" => self.moment,
            "Ux" | "Uy" | "Uz" => self.length,
            _ => UnitSystem::Si.unit(Dimension::ANGLE),
        };
        let mut units = std::collections::BTreeMap::new();
        for line in &mut found.influence {
            let unit = unit(&line.component);
            for value in &mut line.values {
                // For a unit force of the structure.
                *value = unit.from_si(*value * self.force.to_si(1.0));
            }
            units.insert(line.control.clone(), unit);
        }
        let length = |value: &mut f64| *value = self.length.from_si(*value);
        found.positions.iter_mut().for_each(length);
        for crossing in &mut found.crossings {
            crossing.speed.iter_mut().for_each(length);
            crossing.fronts.iter_mut().for_each(length);
            for control in &mut crossing.controls {
                let unit = units.get(&control.control);
                for extreme in [&mut control.maximum, &mut control.minimum] {
                    length(&mut extreme.front);
                    if let Some(unit) = unit {
                        extreme.value = unit.from_si(extreme.value);
                    }
                }
            }
            for node in &mut crossing.nodes {
                self.node_history(node);
            }
        }
    }

    pub(super) fn footfall(&self, found: &mut Footfall) {
        let radian = UnitSystem::Si.unit(Dimension::ANGLE);
        let motion = |motion: &mut FootfallMotion| {
            six(&mut motion.peak, self.length, radian);
            six(&mut motion.rms, self.length, radian);
        };
        if let Some(worst) = &mut found.worst {
            worst.rms = self.length.from_si(worst.rms);
        }
        for node in &mut found.nodes {
            node.impulse.iter_mut().for_each(motion);
            for pace in &mut node.paces {
                pace.from_rest.iter_mut().for_each(motion);
                let rows = pace.harmonics.amplitude.iter_mut();
                for row in rows.chain([&mut pace.rms, &mut pace.peak]) {
                    six(row, self.length, radian);
                }
            }
        }
    }
}
