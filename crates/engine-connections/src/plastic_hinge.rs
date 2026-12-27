//! Beam that yields away from the column: forces at the hinge, at the face, and at the axis, and
//! columns stronger than beams.
//!
//! The hinges form at both ends of the beam, at a distance from the faces that a reduced section
//! or the end of the plates sets. Between them, equilibrium gives the shear.
use crate::{finite, invalid, not_negative, positive};
use engine_core::{EResult, Real};

/// Beam between two columns with a hinge near each one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HingedBeam {
    /// Moments of the hinge that is studied and of that at the other end, N·m.
    pub moments: [Real; 2],
    /// From the face of each column to its hinge, m.
    pub distance: Real,
    /// Between the faces of the columns, m.
    pub clear_span: Real,
    /// From the face to the axis of the column, m.
    pub column: Real,
}

/// Forces on a column from a beam with hinges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HingeForces {
    /// Shear at the hinge, N.
    pub shear: Real,
    /// Shear at the face, N.
    pub face_shear: Real,
    /// Moment at the face, N·m.
    pub face_moment: Real,
    /// Moment at the axis of the column, N·m.
    pub axis_moment: Real,
}

impl HingedBeam {
    /// Forces when the gravity goes with the shear of the hinges, and when it goes against it, as
    /// at the other end of the beam. `load` is that along the beam, N/m, down, and `shear` what
    /// other loads between the hinges add to the shear at the hinge, N.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or hinges that meet.
    pub fn forces(&self, load: Real, shear: Real) -> EResult<[HingeForces; 2]> {
        let s = not_negative(self.distance, "distance to the hinge (m)")?;
        let c = not_negative(self.column, "distance to the axis of the column (m)")?;
        let between = positive(self.clear_span, "clear span (m)")? - 2.0 * s;
        positive(between, "distance between hinges (m)")?;
        positive(self.moments[0], "moment of the hinge (N·m)")?;
        not_negative(self.moments[1], "moment of the other hinge (N·m)")?;
        finite(load, "load on the beam (N/m)")?;
        finite(shear, "shear of the gravity (N)")?;
        let sway = (self.moments[0] + self.moments[1]) / between;
        let gravity = load * between / 2.0 + shear;
        Ok([1.0, -1.0].map(|side| {
            let load = side * load;
            let shear = sway + side * gravity;
            let face_shear = shear + load * s;
            let face_moment = self.moments[0] + shear * s + load * s * s / 2.0;
            HingeForces {
                shear,
                face_shear,
                face_moment,
                axis_moment: face_moment + face_shear * c,
            }
        }))
    }
}

/// Column above or below a joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnEnd {
    /// Plastic modulus, m³.
    pub modulus: Real,
    /// Area, m².
    pub area: Real,
    /// Yield stress, Pa.
    pub stress: Real,
    /// From the axis of the beam to the face of the beam and to the point without moment, m, to
    /// take the moment to the axis; `None` leaves it as it is.
    pub reach: Option<[Real; 2]>,
}

impl ColumnEnd {
    /// Moment that it takes to the axis of the beam under a compression, N, N·m: `Z (f − P/A)`,
    /// a straight line that is safe for an I-section about its strong axis.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn moment(&self, compression: Real) -> EResult<Real> {
        positive(self.modulus, "plastic modulus of the column (m³)")?;
        positive(self.area, "area of the column (m²)")?;
        positive(self.stress, "yield stress of the column (Pa)")?;
        // Tension takes from the section as much as compression does.
        let left =
            self.stress - finite(compression, "axial force of the column (N)")?.abs() / self.area;
        let own = self.modulus * left.max(0.0);
        let Some([face, end]) = self.reach else {
            return Ok(own);
        };
        not_negative(face, "half depth of the beam (m)")?;
        if finite(end, "point without moment (m)")? <= face {
            return Err(invalid(
                "The point without moment of a column is beyond the face of the beam.",
            ));
        }
        Ok(own * end / (end - face))
    }
}
