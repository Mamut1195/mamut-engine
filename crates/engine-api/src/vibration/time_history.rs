//! What `timeHistory` adds to ground motions from rest by modes: forces in time, an initial
//! motion, other damping, and the direct integration.
use super::instants::{EnergyGroup, Histories};
use super::{
    check_case, check_dampers, check_ids, check_members, check_nodes, check_parts, check_places,
    invalid, modal_damping, mode_count, Damped, Damper, PartDamping,
};
use crate::analysis_input::{CaseFactor, TimeHistory};
use crate::extensions::optional;
use crate::input::{Component, Execution, Object};
use engine_analysis::dynamics::direct_history::StepRule;
use engine_analysis::dynamics::excitation::TimeFunction;
use engine_analysis::dynamics::history::InitialMotion;
use engine_contracts::CaseRef;
use engine_core::{Dof, EResult, EngineError, NodeId};
use serde::{Deserialize, Serialize};

/// Straight segments between points `[t, value]`, and zero outside them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Function {
    pub id: String,
    pub points: Vec<[f64; 2]>,
}

/// All the loads of a case, multiplied by a function of time.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TimeForce {
    pub case: String,
    pub function: String,
    pub factor: f64,
    #[serde(default)]
    pub delay: f64,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Initial {
    #[serde(default)]
    displacements: Vec<Object<NodeValue>>,
    #[serde(default)]
    velocities: Vec<Object<NodeValue>>,
    #[serde(default)]
    released: Vec<Object<CaseFactor>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeValue {
    node: u32,
    dof: Component,
    value: f64,
}

impl Initial {
    pub fn build(&self) -> InitialMotion {
        let read = |values: &[Object<NodeValue>]| -> Vec<(NodeId, Dof, f64)> {
            let values = values.iter();
            values
                .map(|Object(v)| (NodeId(v.node), v.dof.dof(), v.value))
                .collect()
        };
        let released = self.released.iter();
        InitialMotion {
            displacements: read(&self.displacements),
            velocities: read(&self.velocities),
            released: released
                .map(|Object(t)| (CaseRef(t.case.clone()), t.factor))
                .collect(),
        }
    }
}

/// Integration of the whole matrices.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Direct {
    pub rule: String,
    #[serde(default, deserialize_with = "optional")]
    alpha: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    beta: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    gamma: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub substeps: Option<usize>,
    #[serde(default)]
    pub dampers: Vec<Object<Damper>>,
    #[serde(default)]
    pub part_damping: Vec<Object<PartDamping>>,
}

impl Direct {
    pub fn rule(&self) -> EResult<StepRule> {
        match (self.rule.as_str(), self.alpha, self.beta, self.gamma) {
            ("average_acceleration", None, None, None) => Ok(StepRule::AVERAGE_ACCELERATION),
            ("newmark", None, Some(beta), Some(gamma)) => Ok(StepRule::Newmark { beta, gamma }),
            ("hht_alpha", Some(alpha), None, None) => Ok(StepRule::HhtAlpha { alpha }),
            _ => Err(invalid(
                "timeHistory: `rule` is average_acceleration, alone; newmark, with `beta` and `gamma`; or hht_alpha, with `alpha`.",
            )),
        }
    }
}

/// The elements can yield, crack, or slide.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Nonlinear {
    pub tolerance: f64,
    pub max_iterations: u32,
    #[serde(default)]
    pub second_order: bool,
    #[serde(default)]
    pub dampers: Vec<Object<Damper>>,
    #[serde(default, deserialize_with = "optional")]
    pub ritz_vectors: Option<usize>,
    #[serde(default, deserialize_with = "optional")]
    pub ritz_tolerance: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub histories: Option<Object<Histories>>,
    #[serde(default, deserialize_with = "optional")]
    pub energy_groups: Option<Vec<Object<EnergyGroup>>>,
    #[serde(default, deserialize_with = "optional")]
    pub rotation_limit: Option<f64>,
    /// Where the modes with `mode_damping` are taken; given, they are results too.
    #[serde(default, deserialize_with = "optional")]
    pub damping_state: Option<DampingState>,
}

/// Structure whose modes are damped in a nonlinear history.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DampingState {
    /// Without loads.
    Rest,
    /// In equilibrium with `static_loads`.
    AfterStaticLoads,
}

impl Nonlinear {
    fn validate(&self, e: &Execution, o: &TimeHistory) -> EResult<()> {
        let most = crate::MAX_JSON_ARRAY_ITEMS;
        if !(self.tolerance.is_finite() && self.tolerance > 0.0)
            || !(1..=most).contains(&(self.max_iterations as usize))
        {
            return Err(invalid(format!(
                "timeHistory: `nonlinear` needs a positive `tolerance` and `max_iterations` from 1 to {most}."
            )));
        }
        if o.initial.is_some() {
            return Err(invalid(
                "timeHistory: with `nonlinear` the structure starts from rest, with `static_loads` acting; leave out `initial`.",
            ));
        }
        crate::run::pushover::check_second_order(e, "timeHistory")?;
        if self.ritz_vectors.is_some() || self.ritz_tolerance.is_some() {
            if self.ritz_vectors.is_some() && self.ritz_tolerance.is_some() {
                return Err(invalid(
                    "timeHistory: give `ritz_vectors`, or `ritz_tolerance` for the engine to choose them, not both.",
                ));
            }
            if self.ritz_tolerance.is_some_and(|t| !(t > 0.0 && t < 1.0)) {
                return Err(invalid(
                    "timeHistory: `ritz_tolerance` is a relative error between 0 and 1, such as 0.02.",
                ));
            }
            if self.ritz_vectors.is_some_and(|c| !(1..=most).contains(&c)) {
                return Err(invalid(format!(
                    "timeHistory: `ritz_vectors` goes from 1 to {most}."
                )));
            }
            let shells = e.shell_sections.iter().any(|s| s.reinforced.is_some());
            if self.second_order
                || !e.fibers.is_empty()
                || !e.hinges.is_empty()
                || shells
                || e.shell_beds.iter().any(|b| b.compression_only)
            {
                return Err(EngineError::new(
                    "ENG-E-0013",
                    "timeHistory: with `ritz_vectors` or `ritz_tolerance` only isolators, nonlinear springs, and dampers can be nonlinear. Leave them out to use `second_order`, fibers, hinges, `reinforced` shells, or beds that lift.",
                ));
            }
        }
        if self.damping_state.is_some() && o.mode_count.is_none() {
            return Err(invalid(
                "timeHistory: `damping_state` says where the modes of `mode_count` are taken; give `mode_count` with `damping` or `mode_damping`.",
            ));
        }
        let linear = o.direct.iter().flat_map(|d| &d.0.dampers);
        check_ids("dampers", linear.chain(&self.dampers).map(|d| &d.0.id))?;
        check_places(e, self.dampers.iter().map(|d| &d.0))?;
        let mut exponents = self.dampers.iter().filter_map(|d| d.0.exponent);
        if exponents.any(|x| !(x.is_finite() && x > 0.0)) {
            return Err(invalid(
                "timeHistory: the `exponent` of a damper must be positive.",
            ));
        }
        super::instants::validate(e, o)
    }
}

impl TimeHistory {
    /// Whether it asks for more than ground motions from rest by modes with one damping
    /// ratio, which has its own solution.
    pub fn extended(&self) -> bool {
        self.motions.is_empty()
            || self.steps.is_some()
            || !self.forces.is_empty()
            || self.initial.is_some()
            || self.mode_damping.is_some()
            || self.rayleigh.is_some()
            || self.direct.is_some()
            || self.nonlinear.is_some()
    }

    pub fn step_count(&self) -> usize {
        let motions = self.motions.iter().map(|m| m.0.accelerations.len());
        self.steps.or(motions.max()).unwrap_or(0)
    }

    pub fn function(&self, id: &str) -> EResult<TimeFunction> {
        let found = self.functions.iter().find(|f| f.0.id == id);
        let Some(Object(function)) = found else {
            return Err(super::missing(format!(
                "timeHistory: function {id} does not exist; add it to `functions`."
            )));
        };
        TimeFunction::new(function.points.clone()).map_err(|mut error| {
            error.message = format!("Function {id}: {}", error.message);
            error
        })
    }
}

pub(super) fn validate(e: &Execution, o: &TimeHistory) -> EResult<()> {
    if !o.extended() {
        mode_count(o.mode_count)?;
        modal_damping(o.damping, None, None)?;
        return Ok(());
    }
    if o.motions.is_empty() && o.forces.is_empty() && o.initial.is_none() {
        return Err(invalid(
            "timeHistory needs `motions`, `forces`, or an `initial` motion.",
        ));
    }
    let steps = o.step_count();
    if !(2..=crate::MAX_JSON_ARRAY_ITEMS).contains(&steps) {
        return Err(invalid(format!(
            "timeHistory: `steps` goes from 2 to {}; without it, it is the number of points of the longest motion.",
            crate::MAX_JSON_ARRAY_ITEMS
        )));
    }
    check_ids("functions", o.functions.iter().map(|f| &f.0.id))?;
    for (i, Object(force)) in o.forces.iter().enumerate() {
        check_case(e, &format!("forces[{i}]"), &force.case)?;
        o.function(&force.function)?;
    }
    if let Some(Object(initial)) = &o.initial {
        let moved = initial.displacements.iter().chain(&initial.velocities);
        for Object(value) in moved {
            check_nodes(e, "initial", [&value.node])?;
        }
        for (i, Object(term)) in initial.released.iter().enumerate() {
            check_case(e, "initial.released", &term.case)?;
            if initial.released[..i].iter().any(|t| t.0.case == term.case) {
                return Err(invalid(format!(
                    "initial.released: case {} is repeated.",
                    term.case
                )));
            }
        }
    }
    check_nodes(e, "history_nodes", &o.history_nodes)?;
    check_members(e, "history_members", &o.history_members)?;
    if let Some(Object(nonlinear)) = &o.nonlinear {
        if o.direct.is_none() {
            return Err(invalid("timeHistory: `nonlinear` needs `direct`."));
        }
        nonlinear.validate(e, o)?;
    }
    match &o.direct {
        None => {
            mode_count(o.mode_count)?;
            modal_damping(o.damping, o.mode_damping.as_ref(), o.rayleigh.as_ref())?;
        }
        Some(Object(direct)) => {
            if o.nonlinear.is_some() && o.mode_count.is_some() {
                mode_count(o.mode_count)?;
                modal_damping(o.damping, o.mode_damping.as_ref(), None)?;
            } else if o.mode_count.is_some() || o.damping.is_some() || o.mode_damping.is_some() {
                return Err(invalid(
                    "timeHistory: `direct` has no modes; its damping is `rayleigh`, `dampers`, and `part_damping`, without `mode_count`, `damping`, or `mode_damping`.",
                ));
            }
            if let Some(Object(rayleigh)) = &o.rayleigh {
                rayleigh.build()?;
            }
            direct.rule()?;
            let substeps = direct.substeps.unwrap_or(1);
            if substeps == 0 || substeps.saturating_mul(steps) > MAX_STEPS {
                return Err(invalid(format!(
                    "timeHistory: `substeps` is 1 or more, and `steps` times `substeps` at most {MAX_STEPS}."
                )));
            }
            check_dampers(e, &direct.dampers)?;
            let method = if o.nonlinear.is_some() {
                Damped::Nonlinear
            } else {
                Damped::Linear
            };
            check_parts(e, &direct.part_damping, method)?;
        }
    }
    Ok(())
}

/// Integration steps of a direct analysis.
const MAX_STEPS: usize = 1 << 20;
