//! Vibration: what the analyses in time share with the steady ones.
use super::*;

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
    /// Force per velocity.
    pub coefficient: f64,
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
    fn local_damping(&self, options: &mut Value, local: &LocalDamping) {
        let unit = self.units.unit(Dimension::FORCE_PER_LENGTH);
        let dampers = local.dampers.iter().map(|d| {
            let mut damper = json!({"id": d.id, "node": d.node, "direction": d.direction,
                "coefficient": unit.to_si(d.coefficient)});
            if let Some(other) = d.other_node {
                damper["other_node"] = json!(other);
            }
            damper
        });
        options["dampers"] = dampers.collect();
        let parts = local.parts.iter().map(|p| {
            let mut part = json!({"members": p.members, "shells": p.shells});
            for (key, value) in [("stiffness", p.stiffness), ("loss_factor", p.loss_factor)] {
                if value != 0.0 {
                    part[key] = json!(value);
                }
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
}
