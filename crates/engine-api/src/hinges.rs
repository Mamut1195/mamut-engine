//! Plastic hinges at the ends of spatial members (`model.hinges`).
use crate::input::{Execution, Object};
use engine_core::{EResult, EngineError, EntityRef};
use engine_laws::hinge::{HingeCapacity, HingeParams, InteractionHinge};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    pub id: String,
    capacity: Vec<Object<Capacity>>,
    exponent: f64,
    curve_y: Vec<[f64; 2]>,
    curve_z: Vec<[f64; 2]>,
    repeated: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Capacity {
    axial: f64,
    about_y: [f64; 2],
    about_z: [f64; 2],
}

/// Hinges by id.
pub(crate) struct Hinges(BTreeMap<String, Arc<InteractionHinge>>);

impl Hinges {
    pub fn build(e: &Execution) -> EResult<Self> {
        let mut found = BTreeMap::new();
        for input in &e.hinges {
            let capacity = input.capacity.iter().map(|Object(c)| HingeCapacity {
                axial: c.axial,
                about_y: c.about_y,
                about_z: c.about_z,
            });
            let built = InteractionHinge::new(HingeParams {
                capacity: capacity.collect(),
                exponent: input.exponent,
                curve_y: input.curve_y.clone(),
                curve_z: input.curve_z.clone(),
                repeated: input.repeated,
            })
            .map_err(|mut error| {
                error.message = format!("Hinge {}: {}", input.id, error.message);
                error
            })?;
            if found.insert(input.id.clone(), Arc::new(built)).is_some() {
                let text = format!("Hinge {} is repeated in `hinges`.", input.id);
                return Err(EngineError::new("ENG-E-0002", text));
            }
        }
        Ok(Self(found))
    }

    /// Those of the two ends of a member.
    pub fn of(&self, ids: &[Option<String>; 2]) -> EResult<[Option<Arc<InteractionHinge>>; 2]> {
        let mut out = [None, None];
        for (found, id) in out.iter_mut().zip(ids) {
            if let Some(id) = id {
                *found = Some(self.0.get(id).cloned().ok_or_else(|| {
                    EngineError::new("ENG-E-0003", format!("Hinge {id} is not in `hinges`."))
                })?);
            }
        }
        Ok(out)
    }
}

/// Checks the hinges and the members that name them, for a method that is `nonlinear` or not.
pub(crate) fn validate(e: &Execution, nonlinear: bool) -> EResult<()> {
    let hinges = Hinges::build(e)?;
    for (member, beam) in e.model.members.iter().zip(&e.elements) {
        if beam.hinges == [None, None] {
            continue;
        }
        let check = || {
            hinges.of(&beam.hinges)?;
            let unsupported = |message| Err(EngineError::new("ENG-E-0013", message));
            if !matches!(
                beam.kind.as_str(),
                "" | "frame3d.euler_elastic" | crate::fibers::SPACE
            ) {
                return unsupported("Hinges are only for frame3d.euler_elastic and frame3d.fiber.");
            }
            if !nonlinear {
                return unsupported(
                    "Hinges require nonlinearStatic, pushover, or timeHistory with nonlinear.",
                );
            }
            Ok(())
        };
        check().map_err(|mut error| {
            error.entities.push(EntityRef::Member(member.id));
            error
        })?;
    }
    Ok(())
}
