//! Shear connections: single plate and double angles.
//!
//! The connection turns where it is weakest in bending, and there the moment is zero. Shear at
//! that hinge makes a moment in every other section, in proportion to its distance. Where the
//! hinge is depends on how stiff the support is, and codes give rules: the caller chooses it.
//!
//! x goes from the support into the beam and y goes up. Forces are those of the beam on the
//! connection, so a beam with gravity load has a negative y force.
use crate::model::{Action, Point};
use crate::shares::EndForces;
use crate::{finite, positive};
use engine_core::{EResult, Real};

/// Force of the beam on its connection, through a hinge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hinged {
    /// Force along x and y, N. Positive x pulls the beam away from the support.
    pub force: Point,
    /// Point without moment, m.
    pub hinge: Point,
}

impl Hinged {
    /// Action on a group of connectors whose center is at a point. Give it to
    /// [`crate::group`].
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn on_group(&self, center: Point) -> EResult<Action> {
        for value in center {
            finite(value, "center of the group (m)")?;
        }
        let action = Action::in_plane(self.force, self.hinge);
        action.check()?;
        Ok(action.about(center))
    }

    /// Axial force, shear, and moment in the plate at a section `x`, about a height `y`.
    ///
    /// The shear is positive down on the beam side, and the moment is positive when it pulls
    /// the top of the plate.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn in_plate(&self, section: Point) -> EResult<EndForces> {
        let action = self.on_group(section)?;
        Ok(EndForces {
            axial: action.force[0],
            shear: -action.force[1],
            moment: -action.moment[2],
        })
    }
}

/// Stresses in a rectangular section of a plate, Pa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlateStress {
    /// At the top and bottom edges; tension positive.
    pub edges: [Real; 2],
    /// Mean shear. An elastic rectangle has 1.5 times as much at its middle.
    pub shear: Real,
}

/// Elastic stresses of a plate section of some height and thickness, m.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn plate_stress(forces: &EndForces, height: Real, thickness: Real) -> EResult<PlateStress> {
    forces.check()?;
    let area = positive(height, "plate height (m)")? * positive(thickness, "plate thickness (m)")?;
    let bending = 6.0 * forces.moment / (area * height);
    let axial = forces.axial / area;
    Ok(PlateStress {
        edges: [axial + bending, axial - bending],
        shear: forces.shear / area,
    })
}

/// Forces of a plate that crosses a tube on its two faces, N: on the near one and on the far one.
///
/// The walls are too thin to hold the plate against turning, so each takes only a force in its
/// own plane, and the force across them goes to the near one. The shear at a `distance` beyond the
/// near face goes up at one and down at the other.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn through_plate(force: Point, distance: Real, between: Real) -> EResult<[Point; 2]> {
    finite(force[0], "axial force (N)")?;
    finite(force[1], "shear (N)")?;
    finite(distance, "distance of the force to the face (m)")?;
    let far = -force[1] * distance / positive(between, "distance between both faces (m)")?;
    Ok([[force[0], force[1] - far], [0.0, far]])
}

/// Actions on the connectors of one of two equal angles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AngleActions {
    /// Of the beam on the group that joins both angles to the web, about its center.
    pub web_leg: Action,
    /// On the leg against the support, about the center of its group, in the plane of the
    /// support: x goes from the beam to that leg and y goes up. Positive z separates the leg
    /// from the support.
    pub support_leg: Action,
}

/// Forces in a pair of angles between a web and its support, with the hinge at the support.
///
/// `web_center` is the center of the group in the web, from the face of the support, and
/// `support_center` that of the group of one leg, from the web. Heights go from the same
/// origin, and the beam pulls at height `at`. Each angle takes half the force.
///
/// The shear makes a couple `V/2 × support_center[0]` in the plane of each support leg, with
/// opposite signs in both angles. An axial force also bends those legs, as in half a T-stub:
/// see [`crate::tee`].
///
/// # Errors
/// `ENG-E-0008` for values that are not finite.
pub fn double_angle(
    force: Point,
    at: Real,
    web_center: Point,
    support_center: Point,
) -> EResult<AngleActions> {
    let web = Hinged {
        force,
        hinge: [0.0, at],
    };
    for value in support_center {
        finite(value, "center of the support leg (m)")?;
    }
    let leg = Action {
        force: [0.0, force[1] / 2.0, force[0] / 2.0],
        moment: [0.0; 3],
        at: [0.0, at],
    };
    // The other angle balances this moment; the bending it leaves in the leg is prying.
    let mut support_leg = leg.about(support_center);
    support_leg.moment[1] = 0.0;
    Ok(AngleActions {
        web_leg: web.on_group(web_center)?,
        support_leg,
    })
}
