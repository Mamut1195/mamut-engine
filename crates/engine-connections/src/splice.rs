//! Splice of a flanged member: plates on both flanges and on the web.
//!
//! The section shares its forces among flanges and web, and each plate carries its part across
//! the joint. The shear crosses at the joint, so the group of bolts at each side also takes
//! that shear times its distance to it.
use crate::model::Action;
use crate::shares::{EndForces, Flanged, Sharing};
use crate::{not_negative, positive};
use engine_core::{EResult, Real};

/// Forces in the plates of a splice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Splice {
    /// Force in the plates of the top flange, N; tension positive.
    pub top: Real,
    /// Force in those of the bottom flange, N.
    pub bottom: Real,
    /// On the web plates at the joint, about the center of the web.
    pub web: EndForces,
    /// Action of the web on the group of bolts at one side of the joint, about the center of
    /// the group. x goes away from the joint and y goes up.
    pub web_group: Action,
}

/// Forces in the flange and web plates of a splice, from those of the member at the joint.
///
/// `web_arm` goes from the joint to the center of the bolts in the web at one side, m; both
/// centers are at the height of the web center. The group of the other side takes the same
/// force and the mirrored moment.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn splice(
    section: &Flanged,
    end: &EndForces,
    sharing: Sharing,
    web_arm: Real,
) -> EResult<Splice> {
    not_negative(web_arm, "distance from the joint to the web bolts (m)")?;
    let shared = section.share(end, sharing)?;
    let web = shared.web;
    // The web at the +x side pulls the plates toward +x with a tension, down with a positive
    // shear, and at the top with a positive moment.
    let at_joint = Action {
        force: [web.axial, -web.shear, 0.0],
        moment: [0.0, 0.0, -web.moment],
        at: [0.0, 0.0],
    };
    Ok(Splice {
        top: shared.top,
        bottom: shared.bottom,
        web,
        web_group: at_joint.about([web_arm, 0.0]),
    })
}

impl Splice {
    /// The same forces when both ends touch: a compression passes from one member to the other,
    /// and the plates only take a `share` of it. Tension, shear, and the moment of the web stay
    /// in the plates.
    ///
    /// # Errors
    /// `ENG-E-0010` for a share outside 0 to 1.
    pub fn in_contact(mut self, share: Real) -> EResult<Self> {
        if !(0.0..=1.0).contains(&share) {
            return Err(crate::invalid(
                "The share of a compression that the plates take goes from 0 to 1.",
            ));
        }
        for force in [
            &mut self.top,
            &mut self.bottom,
            &mut self.web.axial,
            &mut self.web_group.force[0],
        ] {
            if *force < 0.0 {
                *force *= share;
            }
        }
        Ok(self)
    }
}

/// Divides a flange force among plates that work side by side, in proportion to their areas,
/// N. With one plate at each side of the flange, each bolt has two shear planes, and each plane
/// takes the force of its plate.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for no plates or areas that are not positive.
pub fn plates(force: Real, areas: &[Real]) -> EResult<Vec<Real>> {
    crate::finite(force, "flange force (N)")?;
    let mut total = 0.0;
    for area in areas {
        total += positive(*area, "plate area (m²)")?;
    }
    if areas.is_empty() {
        return Err(crate::invalid("Give at least one plate."));
    }
    Ok(areas.iter().map(|a| force * a / total).collect())
}
