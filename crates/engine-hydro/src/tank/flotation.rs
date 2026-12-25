//! Weight of a tank against the ground water below it.
use crate::{finite, positive};
use engine_core::{EResult, Real};
use engine_geo::footing::{Plan, Uplift};

/// Result of [`flotation`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flotation {
    /// Buoyancy as demand and the weight as resistance, N.
    pub check: Uplift,
    /// Height of the ground water above the underside of the floor that would lift the tank, m.
    pub lifting_head: Real,
}

/// Compares what holds a tank down with the water under its floor. The caller factors both.
///
/// `weight`, N, is whatever is there when the tank is empty: structure, soil on its heel, tie
/// downs. `head`, m, is the height of the ground water above the underside of the floor.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a negative weight or head,
/// or a unit weight that is not positive.
pub fn flotation(
    plan: &Plan,
    weight: Real,
    head: Real,
    water_unit_weight: Real,
) -> EResult<Flotation> {
    positive(water_unit_weight, "unit weight of the water (N/m³)")?;
    crate::not_negative(head, "height of the ground water above the underside (m)")?;
    let check = plan.uplift(weight, water_unit_weight * head, 0.0)?;
    Ok(Flotation {
        check,
        lifting_head: finite(
            weight / (water_unit_weight * plan.area()),
            "water height that lifts the tank (m)",
        )?,
    })
}
