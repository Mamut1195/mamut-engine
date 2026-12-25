//! Prestressing tendons: their path, the force that stressing leaves, and relaxation.
//!
//! [`Path`] is the geometry along a straight axis, [`stress`] the force after friction and
//! the slip of the anchorages, and [`Relaxation`] the loss of the steel at constant strain.
//! The coefficients come from the caller. The analysis by stages puts the forces on the
//! structure and follows them in time.
//!
//! ```
//! use engine_loads::tendon::*;
//! // Two spans of 10 m, low in the middle and high over the support.
//! let path = Path { start: [0.0, 0.0], pieces: vec![
//!     Piece { to: 10.0, offset: [0.0, 0.2], shape: Shape::Parabola { middle: [0.0, -0.3] } },
//!     Piece { to: 20.0, offset: [0.0, 0.0], shape: Shape::Parabola { middle: [0.0, -0.3] } },
//! ] };
//! let chords = path.chords(8, &[])?;
//! let steel = Friction { curvature: 0.2, wobble: 0.001, stiffness: 1e-3 * 195e9 };
//! let done = stress(&chords, &steel, &[Jacking { end: End::Start, force: 1.4e6, slip: 0.006 }])?;
//! assert!(done.forces[0][0] < 1.4e6 && done.elongation > 0.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```

mod path;
mod relaxation;
mod stressing;

pub use path::{Chord, Path, Piece, Shape};
pub use relaxation::Relaxation;
pub use stressing::{stress, End, Friction, Jacking, Stressed};

use engine_core::{EResult, EngineError, Real};

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Tendon: {}", message.into()))
}

fn finite(values: &[Real]) -> EResult<()> {
    if values.iter().any(|v| !v.is_finite()) {
        return Err(EngineError::new(
            "ENG-E-0008",
            "Tendon: every number must be finite.",
        ));
    }
    Ok(())
}
