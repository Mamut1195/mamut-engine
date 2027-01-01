//! Vibration: what the analyses in time share with the steady ones.
use super::*;
use crate::{DampingState, Force, HingeEnd};
use engine_core::math;

/// Damping proportional to mass and stiffness. A mode between two frequencies with the same
/// ratio has less, and one outside has more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rayleigh {
    /// Factor of the mass, 1/s, and of the stiffness, s.
    Factors([f64; 2]),
    /// The ratios at two frequencies, Hz.
    Through {
        /// Both frequencies.
        frequencies: [f64; 2],
        /// The ratio of each one.
        ratios: [f64; 2],
    },
}

/// Viscous damper.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Damper {
    /// Identifier of its force in the results.
    pub id: String,
    /// Node where it starts.
    pub node: u32,
    /// Node where it ends; `None` is the ground.
    pub other_node: Option<u32>,
    /// Global direction.
    pub direction: [f64; 3],
    /// Force per velocity, or moment per angular velocity.
    pub coefficient: f64,
    /// Whether it works with the rotations of the nodes about the direction, rad.
    pub rotation: bool,
}

/// Damping of the material of some members and shells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartDamping {
    /// Members and springs.
    pub members: Vec<u32>,
    /// Walls and slabs.
    pub shells: Vec<u32>,
    /// Viscous damping over their stiffness, s.
    pub stiffness: f64,
    /// Imaginary stiffness over the real one; only for [`Structure::harmonic`].
    pub loss_factor: f64,
    /// Whether the plastic rotation of the hinges does not count, so that the damping never adds
    /// to what they resist. Only for the bars of a [`NonlinearHistory`].
    pub elastic_part: bool,
}

/// Damping in some places, which couples the modes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalDamping {
    /// Dampers.
    pub dampers: Vec<Damper>,
    /// Members and shells.
    pub parts: Vec<PartDamping>,
}

/// Rule of a [`DirectIntegration`]. All of them are stable with any step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum StepRule {
    /// Newmark with constant average acceleration, without numerical damping.
    #[default]
    AverageAcceleration,
    /// Newmark with other factors: more than 1/2 in `gamma` removes energy.
    Newmark {
        /// At least `(gamma + 1/2)²/4`.
        beta: f64,
        /// At least 1/2.
        gamma: f64,
    },
    /// Hilber, Hughes, and Taylor, from −1/3 to 0: damps what the step cannot follow.
    HhtAlpha(f64),
}

/// Integration of the whole matrices, with every mode and damping anywhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DirectIntegration {
    /// Rule.
    pub rule: StepRule,
    /// Integration steps in each one of the results; 0 is the same as 1.
    pub substeps: usize,
    /// Damping besides that of Rayleigh.
    pub damping: LocalDamping,
}

/// Damper whose force is `coefficient · |v|^exponent`.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerDamper {
    /// Its coefficient is a force by (time/length)^exponent.
    pub damper: Damper,
    /// Above zero; 1 is a linear damper.
    pub exponent: f64,
}

/// Structure that yields, cracks, or slides while it moves.
#[derive(Clone, Debug, PartialEq)]
pub struct NonlinearHistory {
    /// Greatest unbalanced force over the greatest force.
    pub tolerance: f64,
    /// Iterations before a step is halved.
    pub max_iterations: usize,
    /// Axial forces act on the deformed shape, as in [`PushoverOptions::second_order`].
    pub second_order: bool,
    /// Besides those of [`DirectIntegration::damping`].
    pub dampers: Vec<PowerDamper>,
    /// Fast nonlinear analysis: the structure moves as a sum of this number of shapes. Only
    /// isolators, nonlinear springs, and dampers can be nonlinear. The engine measures the
    /// error, [`crate::TimeHistory::ritz_error`], and warns above 5 %.
    pub ritz_vectors: Option<usize>,
    /// The same with as many shapes as it needs for that error to be up to this one, such as
    /// 0.02. Not with [`Self::ritz_vectors`].
    pub ritz_tolerance: Option<f64>,
    /// States written in time, in [`crate::TimeHistory::histories`].
    pub histories: Option<HistoryStates>,
    /// Groups whose energy is counted apart, in [`crate::TimeHistory::energy_groups`]. With an
    /// empty list there is only [`crate::TimeHistory::hinge_energy`].
    pub energy_groups: Option<Vec<EnergyGroup>>,
    /// Rotation, rad, of a node, a member, or a side of a shell with which the response ends,
    /// such as 0.1: the analysis supposes small rotations. The instant that passes it is not in
    /// the results. A plastic hinge can turn more than the parts that it joins.
    pub rotation_limit: Option<f64>,
    /// Where the modes with their own damping are taken. Given, [`crate::TimeHistory::periods`]
    /// and [`crate::TimeHistory::damping_ratios`] have them; `None` is [`DampingState::Rest`]
    /// without those results.
    pub damping_state: Option<DampingState>,
}

/// States of a [`NonlinearHistory`] that are written in time.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryStates {
    /// One of each this number of instants is written, and the last one.
    pub every: usize,
    /// Ends of members with a plastic hinge.
    pub hinges: Vec<(u32, HingeEnd)>,
    /// Isolators.
    pub isolators: Vec<u32>,
    /// The greatest drifts of every story.
    pub stories: bool,
}

impl Default for HistoryStates {
    fn default() -> Self {
        Self {
            every: 1,
            hinges: vec![],
            isolators: vec![],
            stories: false,
        }
    }
}

/// Parts whose energy is counted together. Each one goes in one group at most.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnergyGroup {
    /// Identifier of its energy in the results.
    pub id: String,
    /// Members, springs, and isolators.
    pub members: Vec<u32>,
    /// Walls and slabs.
    pub shells: Vec<u32>,
    /// Dampers of the integration and of the nonlinear analysis.
    pub dampers: Vec<String>,
}

impl Default for NonlinearHistory {
    fn default() -> Self {
        Self {
            tolerance: 1e-8,
            max_iterations: 30,
            second_order: false,
            dampers: vec![],
            ritz_vectors: None,
            ritz_tolerance: None,
            histories: None,
            energy_groups: None,
            rotation_limit: None,
            damping_state: None,
        }
    }
}

/// Loads of a case that change in time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimeForce {
    /// Case.
    pub case: String,
    /// Points `[t in s, value]` of the function that multiplies it, joined by straight lines:
    /// zero before the first and after the last. Two at one instant are a jump.
    pub points: Vec<[f64; 2]>,
    /// Factor of the function.
    pub factor: f64,
    /// Time when the function starts, s.
    pub delay: f64,
}

/// Motion at t = 0, zero where it is not given.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InitialMotion {
    /// Displacements, length or rad.
    pub displacements: Vec<(u32, Dof, f64)>,
    /// Velocities, length/s or rad/s.
    pub velocities: Vec<(u32, Dof, f64)>,
    /// Cases, with their factors, whose static deformation is let go at t = 0.
    pub released: Vec<(String, f64)>,
}

/// What makes the structure vibrate.
#[derive(Clone, Debug, PartialEq)]
pub enum Excitation {
    /// All the loads of a case.
    Case(String),
    /// Acceleration of the ground along a global direction.
    Ground([f64; 3]),
}

/// What multiplies an [`Excitation`] at each frequency. For the ground it is an acceleration.
#[derive(Clone, Debug, PartialEq)]
pub enum HarmonicFactor {
    /// The same at all of them.
    Constant(f64),
    /// One per frequency.
    PerFrequency(Vec<f64>),
    /// Mass by eccentricity of a rotor, whose force `m e ω²` acts on a case with a unit
    /// force, both in the units of the structure.
    Unbalance(f64),
}

/// Load that follows a cosine. A force that turns is two of them, a quarter of a cycle apart.
#[derive(Clone, Debug, PartialEq)]
pub struct HarmonicLoad {
    /// What acts.
    pub source: Excitation,
    /// Its amplitude.
    pub factor: HarmonicFactor,
    /// Angle ahead of `cos ωt`, rad.
    pub phase: f64,
}

/// Options of [`Structure::harmonic`]; `..Default::default()` leaves the rest empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HarmonicOptions {
    /// Modes that respond dynamically; the rest respond statically. Unused with `direct`.
    pub modes: usize,
    /// Damping ratio of every mode, unless `mode_damping` or `rayleigh` gives it.
    pub damping: f64,
    /// Damping ratio of each mode.
    pub mode_damping: Vec<f64>,
    /// Damping of Rayleigh.
    pub rayleigh: Option<Rayleigh>,
    /// Hysteretic damping of the whole structure; at a resonance, twice a damping ratio.
    pub loss_factor: f64,
    /// Frequencies, Hz.
    pub frequencies: Vec<f64>,
    /// Loads that act together.
    pub loads: Vec<HarmonicLoad>,
    /// Solves the whole matrices, with every mode and this damping besides the others.
    pub direct: Option<LocalDamping>,
    /// Cases, such as gravity, and factors around which the structure vibrates.
    pub static_loads: Vec<(String, f64)>,
    /// Nodes whose response is given at each frequency.
    pub nodes: Vec<u32>,
    /// Members and springs whose end forces are given at each frequency.
    pub members: Vec<u32>,
}

/// Stationary random factor of an [`Excitation`], of zero mean.
#[derive(Clone, Debug, PartialEq)]
pub struct RandomSource {
    /// Identifier, for the correlations.
    pub id: String,
    /// What acts.
    pub source: Excitation,
    /// Points `[f in Hz, S]` of its one-sided spectral density, straight between them and zero
    /// outside: 1/Hz for a case, and acceleration²/Hz for the ground.
    pub density: Vec<[f64; 2]>,
}

/// Co-spectrum of two [`RandomSource`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RandomCorrelation {
    /// Identifiers of both.
    pub sources: [String; 2],
    /// Points `[f in Hz, S]`, in the product of the units of both. `S` can be negative.
    pub density: Vec<[f64; 2]>,
}

/// Wind on a part of the structure, such as a story.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gust {
    /// Case with the loads of its mean wind.
    pub case: String,
    /// Center of the part.
    pub position: [f64; 3],
    /// Mean speed, length/s.
    pub mean_speed: f64,
    /// Points `[f in Hz, S]` of the one-sided spectrum of the speed along the wind,
    /// (length/s)²/Hz.
    pub turbulence: Vec<[f64; 2]>,
}

/// Gusts of wind, small against its mean speed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gusts {
    /// Parts of the structure.
    pub points: Vec<Gust>,
    /// Coefficients of the exponential coherence of Davenport along X, Y, and Z.
    pub decay: [f64; 3],
}

/// Options of [`Structure::random_vibration`]; `..Default::default()` leaves the rest empty.
/// It needs either `sources` or `gusts`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RandomVibrationOptions {
    /// Modes that respond dynamically; the rest respond statically.
    pub modes: usize,
    /// Damping ratio of every mode, unless `mode_damping` or `rayleigh` gives it.
    pub damping: f64,
    /// Damping ratio of each mode.
    pub mode_damping: Vec<f64>,
    /// Damping of Rayleigh.
    pub rayleigh: Option<Rayleigh>,
    /// Time of the expected extremes, s.
    pub duration: f64,
    /// Random factors of cases or of the ground.
    pub sources: Vec<RandomSource>,
    /// Relations between them; without any they are independent.
    pub correlations: Vec<RandomCorrelation>,
    /// Gusts of wind. The mean wind, each case once, is in the results.
    pub gusts: Option<Gusts>,
    /// Points `[f in Hz, factor]` that multiply the accelerations, such as the sensitivity of
    /// people.
    pub acceleration_weight: Vec<[f64; 2]>,
    /// Cases, such as gravity, and factors around which the structure vibrates.
    pub static_loads: Vec<(String, f64)>,
    /// Nodes whose accelerations are given.
    pub nodes: Vec<u32>,
}

/// Forces that travel together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Train {
    /// Identifier.
    pub id: String,
    /// `[offset, force]`: distance behind the first one, and force along the direction.
    pub axles: Vec<[f64; 2]>,
}

/// A [`Train`] that goes along the whole line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Crossing {
    /// Identifier.
    pub id: String,
    /// Identifier of the train.
    pub train: String,
    /// Speed, length/s; `None` is a static crossing.
    pub speed: Option<f64>,
}

/// Value of a [`Control`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ControlValue {
    /// Force of a member or spring at a section.
    Section {
        /// Member.
        member: u32,
        /// Position, x/L.
        position: f64,
        /// Force.
        force: Force,
    },
    /// Displacement of a node.
    Node {
        /// Node.
        node: u32,
        /// Component.
        dof: Dof,
    },
}

/// Value whose extremes give cases with everything that acts with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    /// Identifier.
    pub id: String,
    /// Value.
    pub value: ControlValue,
}

/// Inertia of the structure while a train crosses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CrossingVibration {
    /// Modes that respond dynamically; the rest respond statically.
    pub modes: usize,
    /// Damping ratio of every mode, unless `mode_damping` or `rayleigh` gives it.
    pub damping: f64,
    /// Damping ratio of each mode.
    pub mode_damping: Vec<f64>,
    /// Damping of Rayleigh.
    pub rayleigh: Option<Rayleigh>,
    /// Time between steps, s.
    pub time_step: f64,
    /// Time after the last force leaves, s.
    pub tail: f64,
}

/// Options of [`Structure::moving_loads`]; `..Default::default()` leaves the rest empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MovingLoadsOptions {
    /// Members, each one joined to the next.
    pub line: Vec<u32>,
    /// Global direction of the forces.
    pub direction: [f64; 3],
    /// Greatest distance between the positions of a force; a twentieth of the span gives an
    /// error of about 0.4 % in the deflection between them.
    pub spacing: f64,
    /// Trains.
    pub trains: Vec<Train>,
    /// Crossings.
    pub crossings: Vec<Crossing>,
    /// Values with their own cases and influence line.
    pub controls: Vec<Control>,
    /// Needed by the crossings with a speed.
    pub vibration: Option<CrossingVibration>,
    /// Cases, such as gravity, and factors that add to every step.
    pub static_loads: Vec<(String, f64)>,
    /// Nodes whose motion is given in each step.
    pub nodes: Vec<u32>,
}

/// Harmonic of the force of a step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepHarmonic {
    /// Cycles per step.
    pub multiple: f64,
    /// Amplitude over the weight.
    pub coefficient: f64,
    /// Angle ahead of the cosine, rad.
    pub phase: f64,
}

/// Walk from rest. The harmonics start at once: a phase of −π/2, which makes each one a sine,
/// avoids a blow at t = 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Walk {
    /// Time that it lasts, s.
    pub duration: f64,
    /// Time of the running RMS, s.
    pub window: f64,
}

/// One step as a blow, for floors of high frequency.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepImpulse {
    /// Points `[f in Hz, impulse]`: effective impulse, force by s, for the natural frequency
    /// of each mode; zero outside them.
    pub impulses: Vec<[f64; 2]>,
    /// Time between steps, s.
    pub duration: f64,
}

/// Options of [`Structure::footfall`]; `..Default::default()` leaves the rest empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FootfallOptions {
    /// Modes that respond: up to well above the last harmonic.
    pub modes: usize,
    /// Damping ratio of every mode, unless `mode_damping` or `rayleigh` gives it.
    pub damping: f64,
    /// Damping ratio of each mode.
    pub mode_damping: Vec<f64>,
    /// Damping of Rayleigh.
    pub rayleigh: Option<Rayleigh>,
    /// Case with the weight of the person or group where they walk, and its factor.
    pub weight: (String, f64),
    /// Harmonics of the force, from the guide that applies.
    pub harmonics: Vec<StepHarmonic>,
    /// Steps per second.
    pub paces: Vec<f64>,
    /// Vibration from rest besides the steady one.
    pub walk: Option<Walk>,
    /// One step as a blow.
    pub impulse: Option<StepImpulse>,
    /// Nodes where the vibration is read.
    pub nodes: Vec<u32>,
}

/// Writes the damping; that of the modes only if there are modes.
pub(super) fn damping(
    options: &mut Value,
    modes: Option<usize>,
    ratio: f64,
    each: &[f64],
    rayleigh: Option<Rayleigh>,
) {
    if let Some(modes) = modes {
        options["mode_count"] = json!(modes);
    }
    // A ratio besides the others is an error that the analysis explains.
    if ratio != 0.0 || (modes.is_some() && each.is_empty() && rayleigh.is_none()) {
        options["damping"] = json!(ratio);
    }
    if !each.is_empty() {
        options["mode_damping"] = json!(each);
    }
    match rayleigh {
        None => {}
        Some(Rayleigh::Factors([mass, stiffness])) => {
            options["rayleigh"] = json!({"mass": mass, "stiffness": stiffness});
        }
        Some(Rayleigh::Through {
            frequencies,
            ratios,
        }) => options["rayleigh"] = json!({"frequencies": frequencies, "ratios": ratios}),
    }
}

impl Structure {
    fn damper(&self, d: &Damper, exponent: f64) -> Value {
        let [force, length] =
            [Dimension::FORCE, Dimension::LENGTH].map(|d| self.units.unit(d).to_si(1.0));
        let unit = if d.rotation {
            force * length
        } else {
            force / math::powf(length, exponent)
        };
        let mut damper = json!({"id": d.id, "node": d.node, "direction": d.direction,
            "coefficient": unit * d.coefficient});
        if let Some(other) = d.other_node {
            damper["other_node"] = json!(other);
        }
        if d.rotation {
            damper["rotation"] = json!(true);
        }
        if exponent != 1.0 {
            damper["exponent"] = json!(exponent);
        }
        damper
    }

    fn local_damping(&self, options: &mut Value, local: &LocalDamping) {
        let dampers = local.dampers.iter();
        options["dampers"] = dampers.map(|d| self.damper(d, 1.0)).collect();
        let parts = local.parts.iter().map(|p| {
            let mut part = json!({"members": p.members, "shells": p.shells});
            for (key, value) in [("stiffness", p.stiffness), ("loss_factor", p.loss_factor)] {
                if value != 0.0 {
                    part[key] = json!(value);
                }
            }
            if p.elastic_part {
                part["elastic_part"] = json!(true);
            }
            part
        });
        options["part_damping"] = parts.collect();
    }

    /// Adds to the options of `timeHistory` what goes beyond ground motions.
    pub(super) fn time_options(&self, value: &mut Value, options: &TimeHistoryOptions) {
        if options.steps > 0 {
            value["steps"] = json!(options.steps);
        }
        if !options.forces.is_empty() {
            let mut functions: Vec<&[[f64; 2]]> = vec![];
            let forces: Vec<_> = options
                .forces
                .iter()
                .map(|f| {
                    let known = functions.iter().position(|p| *p == f.points);
                    let position = known.unwrap_or_else(|| {
                        functions.push(&f.points);
                        functions.len() - 1
                    });
                    json!({"case": f.case, "function": format!("f{}", position + 1),
                        "factor": f.factor, "delay": f.delay})
                })
                .collect();
            value["forces"] = json!(forces);
            let functions = functions.iter().enumerate();
            value["functions"] = functions
                .map(|(i, points)| json!({"id": format!("f{}", i + 1), "points": points}))
                .collect();
        }
        if let Some(initial) = &options.initial {
            let read = |values: &[(u32, Dof, f64)]| -> Value {
                let values = values.iter().map(|(node, dof, value)| {
                    let length = TRANSLATIONS.contains(dof);
                    let unit = self.units.unit(if length {
                        Dimension::LENGTH
                    } else {
                        Dimension::ANGLE
                    });
                    json!({"node": node, "dof": format!("{dof:?}"), "value": unit.to_si(*value)})
                });
                values.collect()
            };
            value["initial"] = json!({"displacements": read(&initial.displacements),
                "velocities": read(&initial.velocities),
                "released": terms_json(&initial.released)});
        }
        if let Some(direct) = &options.direct {
            let mut fields = match direct.rule {
                StepRule::AverageAcceleration => json!({"rule": "average_acceleration"}),
                StepRule::Newmark { beta, gamma } => {
                    json!({"rule": "newmark", "beta": beta, "gamma": gamma})
                }
                StepRule::HhtAlpha(alpha) => json!({"rule": "hht_alpha", "alpha": alpha}),
            };
            fields["substeps"] = json!(direct.substeps.max(1));
            self.local_damping(&mut fields, &direct.damping);
            value["direct"] = fields;
        }
        if let Some(nonlinear) = &options.nonlinear {
            let dampers = nonlinear.dampers.iter();
            let dampers: Vec<_> = dampers
                .map(|d| self.damper(&d.damper, d.exponent))
                .collect();
            value["nonlinear"] = json!({"tolerance": nonlinear.tolerance,
                "max_iterations": nonlinear.max_iterations,
                "second_order": nonlinear.second_order, "dampers": dampers});
            if let Some(count) = nonlinear.ritz_vectors {
                value["nonlinear"]["ritz_vectors"] = json!(count);
            }
            if let Some(tolerance) = nonlinear.ritz_tolerance {
                value["nonlinear"]["ritz_tolerance"] = json!(tolerance);
            }
            if let Some(asked) = &nonlinear.histories {
                let hinges = asked.hinges.iter();
                let hinges = hinges.map(|(member, end)| json!({"member": member, "end": end}));
                value["nonlinear"]["histories"] = json!({"every": asked.every,
                    "hinges": hinges.collect::<Vec<_>>(), "isolators": asked.isolators,
                    "stories": asked.stories});
            }
            if let Some(groups) = &nonlinear.energy_groups {
                let groups = groups.iter().map(|g| {
                    json!({"id": g.id, "members": g.members, "shells": g.shells,
                        "dampers": g.dampers})
                });
                value["nonlinear"]["energy_groups"] = groups.collect();
            }
            if let Some(limit) = nonlinear.rotation_limit {
                value["nonlinear"]["rotation_limit"] = json!(limit);
            }
            if let Some(state) = nonlinear.damping_state {
                value["nonlinear"]["damping_state"] = json!(state);
            }
        }
    }

    /// Steady vibration under loads that follow a cosine, at each of the frequencies.
    ///
    /// The cases `maximum` and `minimum` have the static loads plus and minus the greatest
    /// amplitude of each value, which do not act together. `peak1` and `opposite1`… are the
    /// two ends of the cycle with the greatest force on the ground along each global axis,
    /// with values that do. [`Results::harmonic`] has amplitudes and phases at each frequency.
    /// Near a resonance, give frequencies closer than the damping ratio times its frequency.
    /// Needs [`Self::allow_experimental`].
    pub fn harmonic(&self, options: &HarmonicOptions) -> Result<Results, AnalysisFault> {
        let acceleration = self.units.unit(Dimension::ACCELERATION);
        let loads = options.loads.iter().map(|load| {
            let mut value = json!({"phase": load.phase});
            let ground = match &load.source {
                Excitation::Case(case) => {
                    value["case"] = json!(case);
                    false
                }
                Excitation::Ground(direction) => {
                    value["direction"] = json!(direction);
                    true
                }
            };
            let si = |factor: f64| {
                if ground {
                    acceleration.to_si(factor)
                } else {
                    factor
                }
            };
            match &load.factor {
                HarmonicFactor::Constant(factor) => value["factor"] = json!(si(*factor)),
                HarmonicFactor::PerFrequency(factors) => {
                    value["factors"] = factors.iter().map(|f| si(*f)).collect();
                }
                // The case already has the unit of force of the structure.
                HarmonicFactor::Unbalance(unbalance) => value["unbalance"] = json!(unbalance),
            }
            value
        });
        let mut fields = json!({"mass_kind": "lumped", "loss_factor": options.loss_factor,
            "frequencies": options.frequencies, "loads": loads.collect::<Vec<_>>(),
            "static_loads": terms_json(&options.static_loads),
            "history_nodes": options.nodes, "history_members": options.members});
        let modes = options.direct.is_none().then_some(options.modes);
        damping(
            &mut fields,
            modes,
            options.damping,
            &options.mode_damping,
            options.rayleigh,
        );
        if let Some(local) = &options.direct {
            let mut direct = json!({});
            self.local_damping(&mut direct, local);
            fields["direct"] = direct;
        }
        self.dynamic(json!({"method": "harmonic", "options": fields}))
    }

    /// Stationary random vibration under forces known by their spectral density, or gusts of
    /// wind.
    ///
    /// The case `rms` has the RMS of every value, without sign, and `maximum` and `minimum`,
    /// the extremes expected in the duration around the static loads and the mean wind, with
    /// the peak factor of Davenport. The values of a case do not act together.
    /// [`Results::random_vibration`] has the accelerations and the force on the ground. Every
    /// mode needs damping. Needs [`Self::allow_experimental`].
    pub fn random_vibration(
        &self,
        options: &RandomVibrationOptions,
    ) -> Result<Results, AnalysisFault> {
        let acceleration = self.units.unit(Dimension::ACCELERATION);
        let length = self.units.unit(Dimension::LENGTH);
        let unit = |id: &str| match options.sources.iter().find(|s| s.id == id) {
            Some(s) if matches!(s.source, Excitation::Ground(_)) => acceleration.to_si(1.0),
            _ => 1.0,
        };
        let scaled = |points: &[[f64; 2]], factor: f64| -> Value {
            let points = points.iter().map(|[f, s]| json!([f, s * factor]));
            points.collect()
        };
        let sources = options.sources.iter().map(|s| {
            let unit = unit(&s.id);
            let mut value = json!({"id": s.id, "density": scaled(&s.density, unit * unit)});
            match &s.source {
                Excitation::Case(case) => value["case"] = json!(case),
                Excitation::Ground(direction) => value["direction"] = json!(direction),
            }
            value
        });
        let correlations = options.correlations.iter().map(|c| {
            let factor = unit(&c.sources[0]) * unit(&c.sources[1]);
            json!({"sources": c.sources, "density": scaled(&c.density, factor)})
        });
        let mut fields = json!({"mass_kind": "lumped", "duration": options.duration,
            "sources": sources.collect::<Vec<_>>(),
            "correlations": correlations.collect::<Vec<_>>(),
            "static_loads": terms_json(&options.static_loads),
            "history_nodes": options.nodes});
        damping(
            &mut fields,
            Some(options.modes),
            options.damping,
            &options.mode_damping,
            options.rayleigh,
        );
        if !options.acceleration_weight.is_empty() {
            fields["acceleration_weight"] = json!(options.acceleration_weight);
        }
        if let Some(gusts) = &options.gusts {
            let square = length.to_si(1.0) * length.to_si(1.0);
            let points = gusts.points.iter().map(|p| {
                json!({"case": p.case, "position": p.position.map(|v| length.to_si(v)),
                    "mean_speed": length.to_si(p.mean_speed),
                    "turbulence": scaled(&p.turbulence, square)})
            });
            fields["gusts"] = json!({"points": points.collect::<Vec<_>>(), "decay": gusts.decay});
        }
        self.dynamic(json!({"method": "randomVibration", "options": fields}))
    }

    /// Trains of forces along a line of members, static and with the inertia of the structure.
    ///
    /// For each crossing, the cases `ID:maximum` and `ID:minimum` have the extremes of every
    /// value, which do not act together, and `ID:CONTROL:maximum` and `ID:CONTROL:minimum`,
    /// the values that act with the extremes of a control. [`Results::moving_loads`] has the
    /// influence lines and the histories. The vehicle has no mass or suspension. Needs
    /// [`Self::allow_experimental`].
    pub fn moving_loads(&self, options: &MovingLoadsOptions) -> Result<Results, AnalysisFault> {
        let length = self.units.unit(Dimension::LENGTH);
        let force = self.units.unit(Dimension::FORCE);
        let trains = options.trains.iter().map(|t| {
            let axles = t.axles.iter();
            let axles = axles.map(|[offset, load]| [length.to_si(*offset), force.to_si(*load)]);
            json!({"id": t.id, "axles": axles.collect::<Vec<_>>()})
        });
        let crossings = options.crossings.iter().map(|c| {
            let mut value = json!({"id": c.id, "train": c.train});
            if let Some(speed) = c.speed {
                value["speed"] = json!(length.to_si(speed));
            }
            value
        });
        let controls = options.controls.iter().map(|c| match c.value {
            ControlValue::Section {
                member,
                position,
                force,
            } => json!({"id": c.id, "member": member, "position": position,
                "force": format!("{force:?}")}),
            ControlValue::Node { node, dof } => {
                json!({"id": c.id, "node": node, "dof": format!("{dof:?}")})
            }
        });
        let mut fields = json!({"line": options.line, "direction": options.direction,
            "spacing": length.to_si(options.spacing), "trains": trains.collect::<Vec<_>>(),
            "crossings": crossings.collect::<Vec<_>>(),
            "controls": controls.collect::<Vec<_>>(),
            "static_loads": terms_json(&options.static_loads),
            "history_nodes": options.nodes});
        if let Some(v) = &options.vibration {
            let mut dynamic =
                json!({"mass_kind": "lumped", "time_step": v.time_step, "tail": v.tail});
            damping(
                &mut dynamic,
                Some(v.modes),
                v.damping,
                &v.mode_damping,
                v.rayleigh,
            );
            fields["dynamic"] = dynamic;
        }
        self.dynamic(json!({"method": "movingLoads", "options": fields}))
    }

    /// Vibration of floors, footbridges, and stairs by a person or a group.
    ///
    /// [`Results::footfall`] has the accelerations of the requested nodes at each pace, and
    /// the worst of all; there are no cases, and concrete design is not done. Every mode needs
    /// damping. Needs [`Self::allow_experimental`].
    pub fn footfall(&self, options: &FootfallOptions) -> Result<Results, AnalysisFault> {
        let force = self.units.unit(Dimension::FORCE);
        let harmonics = options.harmonics.iter().map(
            |h| json!({"multiple": h.multiple, "coefficient": h.coefficient, "phase": h.phase}),
        );
        let (case, factor) = &options.weight;
        let mut fields = json!({"mass_kind": "lumped",
            "weight": {"case": case, "factor": factor},
            "harmonics": harmonics.collect::<Vec<_>>(), "paces": options.paces,
            "history_nodes": options.nodes});
        damping(
            &mut fields,
            Some(options.modes),
            options.damping,
            &options.mode_damping,
            options.rayleigh,
        );
        if let Some(walk) = options.walk {
            fields["walk"] = json!({"duration": walk.duration, "window": walk.window});
        }
        if let Some(step) = &options.impulse {
            let impulses = step.impulses.iter().map(|[f, i]| [*f, force.to_si(*i)]);
            fields["impulse"] = json!({"impulses": impulses.collect::<Vec<_>>(),
                "duration": step.duration});
        }
        self.dynamic(json!({"method": "footfall", "options": fields}))
    }
}
