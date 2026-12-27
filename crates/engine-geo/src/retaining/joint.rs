//! Section without bars: concrete, a bed of mortar, or the face between two gabions.
use crate::earth_pressure::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// State of a section without bars, per metre. A positive moment presses the front face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    /// Of the axial force from the middle, m, positive toward the front face.
    pub eccentricity: Real,
    /// If the section is whole: stress at the front and at the back face, Pa, positive in
    /// compression. A negative one is a tension that the material must resist.
    pub whole: [Real; 2],
    /// If the section opens instead of pulling: largest compression, Pa, and length pressed, m.
    /// `None` when the axial force is outside of the section or pulls: it needs the tension.
    pub opened: Option<(Real, Real)>,
}

/// Linear stress in a section `thickness` thick, m, with a compression, N/m, and a moment about
/// its middle, N·m/m.
///
/// Opened, it is a triangle whose centroid is under the axial force: `2N/(3a)` over `3a`, with `a`
/// from the force to the closest face.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a thickness that is not
/// positive or a section without axial force.
pub fn joint(thickness: Real, compression: Real, moment: Real) -> EResult<Joint> {
    positive(thickness, "thickness of the section (m)")?;
    finite(moment, "moment (N·m/m)")?;
    if finite(compression, "compression (N/m)")? == 0.0 {
        return Err(invalid(
            "Retaining wall: a section without bars needs an axial force.",
        ));
    }
    let eccentricity = finite(moment / compression, "eccentricity (m)")?;
    let mean = compression / thickness;
    let bend = 6.0 * moment / (thickness * thickness);
    let edge = thickness / 2.0 - eccentricity.abs();
    let opened = (compression > 0.0 && edge > 0.0).then(|| {
        if 6.0 * eccentricity.abs() <= thickness {
            (mean + bend.abs(), thickness)
        } else {
            (2.0 * compression / (3.0 * edge), 3.0 * edge)
        }
    });
    Ok(Joint {
        eccentricity,
        whole: [mean + bend, mean - bend],
        opened,
    })
}
