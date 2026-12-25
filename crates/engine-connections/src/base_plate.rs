//! Bending of a base plate or end plate under its pressure and its anchors.
//!
//! [`crate::contact`] gives the forces on the plate taken as rigid. Here a straight line cuts
//! the plate, as the face of a column does, and the part beyond it is a cantilever.
//!
//! ```
//! use engine_connections::base_plate::{around, bending};
//! use engine_connections::contact::{Anchor, Bearing, Contact};
//! use engine_connections::{Action, Plate};
//! let plate = Plate::rectangle([0.5, 0.4], 0.03)?;
//! let anchor = |x, y| Anchor { at: [x, y], stiffness: 2e8, limit: None };
//! let anchors = vec![anchor(-0.2, -0.15), anchor(-0.2, 0.15), anchor(0.2, -0.15), anchor(0.2, 0.15)];
//! let contact = Contact::new(&plate, Bearing { modulus: 5e10, limit: None }, anchors)?;
//! // 300 kN of compression, with moments about both axes.
//! let state = contact.state(&Action::out_of_plane(-300e3, [15e3, 60e3], [0.0, 0.0]))?;
//! let pulled: f64 = state.anchors.iter().sum();
//! assert!((state.compression - pulled - 300e3).abs() < 1e-3);
//! let [right, ..] = around([0.15, 0.15]);
//! assert!(bending(&contact, &state, right)?.per_width().abs() > 0.0);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::contact::{Contact, ContactState};
use crate::model::Point;
use crate::polygon;
use crate::{finite, invalid, positive, unit};
use engine_core::math;
use engine_core::{EResult, Real};

/// Straight line across the plate; the cantilever is on the side of `outward`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// A point of the line, m.
    pub at: Point,
    /// Direction from the line to the free edge; its length does not matter.
    pub outward: Point,
}

/// Bending of the plate at a line. A positive moment bends the cantilever away from the
/// support.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bending {
    /// Length of the line inside the plate, m.
    pub width: Real,
    /// Moment of the pressure beyond the line, N·m.
    pub pressure: Real,
    /// Moment of the anchors beyond the line, N·m, negative.
    pub anchors: Real,
    /// Shear across the line, N, positive away from the support.
    pub shear: Real,
}

impl Bending {
    /// Moment over the whole width, N·m/m.
    pub fn per_width(&self) -> Real {
        (self.pressure + self.anchors) / self.width
    }

    /// Largest moment per width, N·m/m, with that of the anchors spread over their own width, m;
    /// without it, over the whole line. The pressure and the anchors bend the plate to opposite
    /// sides, so the larger of both covers their sum.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a width that is not positive.
    pub fn most_per_width(&self, anchors: Option<Real>) -> EResult<Real> {
        let own = anchors.unwrap_or(self.width);
        let own = positive(own, "width that the anchors bend (m)")?.min(self.width);
        Ok((self.pressure / self.width).max(-self.anchors / own))
    }

    /// Thickness whose plastic moment equals the bending over a width, m.
    ///
    /// Anchors far apart do not bend the whole line: give the width that each code spreads
    /// them over.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a width or stress that is not positive.
    pub fn thickness(&self, width: Real, stress: Real) -> EResult<Real> {
        positive(width, "width of the plate in bending (m)")?;
        positive(stress, "plate stress (Pa)")?;
        let moment = (self.pressure + self.anchors).abs() / width;
        Ok(math::sqrt(4.0 * moment / stress))
    }
}

/// Lines at a distance `half` from the origin along x and y: right, left, top, and bottom.
pub fn around(half: Point) -> [Line; 4] {
    let line = |at, outward| Line { at, outward };
    [
        line([half[0], 0.0], [1.0, 0.0]),
        line([-half[0], 0.0], [-1.0, 0.0]),
        line([0.0, half[1]], [0.0, 1.0]),
        line([0.0, -half[1]], [0.0, -1.0]),
    ]
}

/// Bending of the plate at a line.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a direction of zero or a line outside the plate.
pub fn bending(contact: &Contact, state: &ContactState, line: Line) -> EResult<Bending> {
    let [nx, ny] = unit(line.outward, "direction of the line")?;
    let offset = finite(line.at[0] * nx + line.at[1] * ny, "point of the line (m)")?;
    let beyond = [-offset, nx, ny];
    let part = polygon::clip(contact.outline(), beyond);
    let width = polygon::chord(contact.outline(), beyond);
    if width <= 0.0 {
        return Err(invalid(
            "The line does not cross the plate; move it inside.",
        ));
    }
    let [p, px, py] = contact.push_on(state, &part);
    let (mut pulled, mut pulled_moment) = (0.0, 0.0);
    for (anchor, tension) in contact.anchors().iter().zip(&state.anchors) {
        let arm = polygon::linear(beyond, anchor.at);
        if arm > 0.0 {
            pulled += tension;
            pulled_moment += tension * arm;
        }
    }
    Ok(Bending {
        width,
        pressure: (px * nx + py * ny - offset * p).max(0.0),
        anchors: -pulled_moment,
        shear: p - pulled,
    })
}
