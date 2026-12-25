//! α method: clay that is loaded without drainage, in total stresses.
//!
//! Shaft `τ = α·su`; toe `q = Nc·su`, net of the weight of the ground above
//! (USACE EM 1110-2-2906, 4-3a(2); FHWA NHI-16-009, 7.2.1.3.2). The adhesion factor α falls with
//! the strength of the clay, and depends on the pile, its installation, and the layers above.
//! The caller takes it from its source: this method is unsafe with an α read outside the
//! conditions of its chart, and says nothing of the long term.
use super::super::check::{non_negative, positive};
use super::Friction;
use engine_core::{EResult, Real};

/// Shaft between two depths, m, with the undrained strength at both, Pa, and one α.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for negative ones.
pub fn shaft(depths: [Real; 2], strength: [Real; 2], adhesion: Real) -> EResult<Friction> {
    non_negative(adhesion, "adhesion factor")?;
    for value in strength {
        non_negative(value, "undrained strength (Pa)")?;
    }
    Ok(Friction {
        depths,
        resistance: strength.map(|su| adhesion * su),
    })
}

/// Unit resistance of the toe, Pa. `Nc` is usually 9 for a deep toe; see
/// [`skempton`](super::super::block::skempton) for a shallow or wide one.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for values that are not positive.
pub fn toe(strength: Real, nc: Real) -> EResult<Real> {
    Ok(positive(strength, "undrained strength at the toe (Pa)")? * positive(nc, "Nc")?)
}
