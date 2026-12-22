//! No physical span: only the contract's zero load is accepted.
use crate::{invalid, vector};
use engine_contracts::MemberLoad;
use engine_core::EResult;

pub(crate) fn validate(load: &MemberLoad) -> EResult<()> {
    let (force, moment) = load.uniform()?;
    vector(&force, 3, "Span load")?;
    vector(&moment, 3, "Span moment")?;
    if force != [0.0; 3] || moment != [0.0; 3] {
        return Err(invalid(
            "Spring: span loads are not allowed; use nodal loads.",
        ));
    }
    Ok(())
}
