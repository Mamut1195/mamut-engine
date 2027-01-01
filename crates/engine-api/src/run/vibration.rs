//! What the analyses of vibration share: static states of the loads, damping of the whole
//! matrices, and writing values that change in time or with the frequency.
use super::advanced::{check_cancel, unloaded_view};
use super::*;
use crate::input::Object;
use crate::vibration::{Damper, PartDamping, RayleighInput};
use engine_analysis::dynamics::complex::Complex;
use engine_analysis::dynamics::damping::{DampingBlock, Dashpot, StructuralDamping};
use engine_analysis::dynamics::nonlinear_history::PowerDashpot;
use engine_analysis::static_state::StaticState;
use engine_analysis::superposition::ModelParts;
use engine_core::{EResult, MemberId, NodeId};
use engine_linalg::DMat;
use std::collections::BTreeMap;

mod extremes;
pub(crate) mod footfall;
pub(crate) mod harmonic;
mod instants;
pub(crate) mod moving_loads;
mod nonlinear_history;
pub(crate) mod random_vibration;
pub(crate) mod time_history;

pub(crate) fn budget(_: &input::Execution) -> usize {
    6
}

/// The model as every step of an analysis needs it.
#[derive(Clone, Copy)]
struct Site<'a> {
    execution: &'a input::Execution,
    members: &'a [Member],
    shells: &'a [crate::shells::Built],
    cuts: &'a Cuts,
    contributions: &'a [ElementContribution],
    cancel: &'a CancelToken,
}

impl Site<'_> {
    /// The result, unless the user cancelled.
    fn done<T>(&self, result: EResult<T>) -> Result<T, Failure> {
        self.cancel.check()?;
        Ok(result?)
    }

    /// State of each case with factor 1, and the constant one, all at the same sections.
    fn states(
        &self,
        system: &mut LinearSystem<Backend>,
        cases: &[CaseRef],
        constant: Vec<(&str, f64)>,
    ) -> Result<(Vec<StaticState>, Option<StaticState>), Failure> {
        let units = cases.iter().map(|c| vec![(c.0.as_str(), 1.0)]);
        let mut groups: Vec<Vec<(&str, f64)>> = units.collect();
        let is_constant = !constant.is_empty();
        if is_constant {
            groups.push(constant);
        }
        let mut states = super::static_state::solve(
            &groups,
            system,
            (self.members, &BTreeMap::new()),
            (self.shells, self.cuts),
            self.execution,
            self.cancel,
        )?;
        let constant = if is_constant { states.pop() } else { None };
        Ok((states, constant))
    }

    /// One state read also at these sections of some members.
    fn state_at(
        &self,
        system: &mut LinearSystem<Backend>,
        terms: Vec<(&str, f64)>,
        stations: &BTreeMap<MemberId, Vec<f64>>,
    ) -> Result<Option<StaticState>, Failure> {
        if terms.is_empty() {
            return Ok(None);
        }
        let states = super::static_state::solve(
            &[terms],
            system,
            (self.members, stations),
            (self.shells, self.cuts),
            self.execution,
            self.cancel,
        );
        Ok(states?.pop())
    }

    /// Runs `read` with the model without loads: those of each case are in its state.
    fn recover<T>(&self, read: impl FnOnce(ModelParts<'_>) -> EResult<T>) -> Result<T, Failure> {
        let members: Vec<_> = self.members.iter().map(unloaded_view).collect();
        let shells = self.shells;
        let surfaces = crate::shells::views_with(shells, shells.iter().map(|_| &[][..]));
        self.done(read(ModelParts {
            members: &members,
            surfaces: &surfaces,
            cuts: self.cuts,
        }))
    }

    /// Damping of the whole matrices: the viscous one, and the hysteretic one of some parts.
    fn damping(
        &self,
        rayleigh: Option<&Object<RayleighInput>>,
        dampers: &[Object<Damper>],
        parts: &[Object<PartDamping>],
    ) -> EResult<(StructuralDamping, Vec<DampingBlock>)> {
        let dashpots = dampers.iter().map(|d| d.0.dashpot());
        let mut damping = StructuralDamping {
            rayleigh: rayleigh.map_or(Ok(Default::default()), |r| r.0.build())?,
            dashpots: dashpots.collect(),
            blocks: vec![],
        };
        let mut hysteretic = vec![];
        for Object(part) in parts {
            let members = self.members.iter().map(|m| (&part.members, m.id.0));
            let shells = self.execution.shells.iter().map(|s| (&part.shells, s.id));
            // The contributions are those of the members and then those of the shells.
            let elements = members.chain(shells).zip(self.contributions);
            for (_, element) in elements.filter(|((chosen, id), _)| chosen.contains(id)) {
                let stiffness = &element.stiffness;
                let scaled = |factor: f64| {
                    let values = stiffness.values().iter().map(|k| factor * k).collect();
                    Ok(DampingBlock {
                        location: element.location.clone(),
                        matrix: DMat::new(stiffness.rows(), stiffness.cols(), values)?,
                    })
                };
                if let Some(factor) = part.stiffness {
                    damping.blocks.push(scaled(factor)?);
                }
                if let Some(factor) = part.loss_factor {
                    hysteretic.push(scaled(factor)?);
                }
            }
        }
        Ok((damping, hysteretic))
    }
}

/// [`PartDamping::elastic_time`] in the analysis of these input data.
pub(super) fn elastic_damping(e: &input::Execution, member: u32) -> Option<f64> {
    let Some(Analysis::TimeHistory { options }) = e.analyses.first() else {
        return None;
    };
    let direct = options.0.direct.as_ref()?;
    PartDamping::elastic_time(&direct.0.part_damping, member)
}

impl Damper {
    fn dashpot(&self) -> Dashpot {
        Dashpot {
            node: NodeId(self.node),
            other: self.other_node.map(NodeId),
            direction: self.direction,
            coefficient: self.coefficient,
            rotation: self.rotation,
        }
    }

    /// What names its results.
    fn identity(&self) -> Value {
        let mut value = json!({"id": self.id});
        if self.rotation {
            value["rotation"] = json!(true);
        }
        value
    }

    fn power(&self) -> PowerDashpot {
        PowerDashpot {
            dashpot: self.dashpot(),
            exponent: self.exponent.unwrap_or(1.0),
        }
    }
}

/// Global axes along which the forces on the ground matter, from the greatest one of each.
fn loaded_axes(forces: [f64; 3]) -> impl Iterator<Item = [f64; 3]> {
    let most = forces.iter().fold(0.0, |a: f64, b| a.max(*b));
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let loaded = axes.into_iter().zip(forces);
    loaded
        .filter(move |(_, force)| *force > 1e-6 * most)
        .map(|(axis, _)| axis)
}

/// `{"amplitude": rows, "phase": rows}`, one row per frequency.
fn waves<R: AsRef<[Complex]>>(values: &[R]) -> Value {
    let part = |read: fn(Complex) -> f64| {
        let rows = values.iter().map(|row| {
            let row = row.as_ref().iter();
            row.map(|v| read(*v)).collect::<Vec<_>>().into()
        });
        rows.collect()
    };
    with_arrays(
        json!({}),
        [
            ("amplitude", part(Complex::amplitude)),
            ("phase", part(Complex::phase)),
        ],
    )
}
