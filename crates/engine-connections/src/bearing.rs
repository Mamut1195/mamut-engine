//! Bearing and tearout of a plate at each bolt.
//!
//! A bolt crushes the plate over its diameter, or pushes out the strip in front of it, up to
//! the edge or to the next hole. The strip follows the force of that bolt, which in a group
//! with moment has its own direction.
use crate::model::{Bolt, Plate, Point};
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Stresses that the caller takes from its code, with any factor, Pa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BearingStress {
    /// Over the bolt diameter times the thickness.
    pub crushing: Real,
    /// Over the clear distance times the thickness. It covers both sides of the strip, so for
    /// a shear stress τ it is 2 τ.
    pub tearing: Real,
}

/// Strength of the plate at one bolt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoltBearing {
    /// Force of the bolt on the plate, N.
    pub force: Real,
    /// From the side of the hole to the edge or the next hole, along the force, m.
    pub clear: Real,
    /// Crushing strength, N.
    pub crushing: Real,
    /// Tearing strength, N.
    pub tearing: Real,
}

impl BoltBearing {
    /// The least of crushing and tearing, N.
    pub fn strength(&self) -> Real {
        self.crushing.min(self.tearing)
    }
}

/// Clear distance in front of a bolt along a direction, m.
///
/// It is the least of three lines: through the center of the hole and along both its sides. So
/// it is safe before a slanted edge and before a hole that is only partly in front.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for bolts outside the plate, a direction of zero, a bolt that
/// does not exist, or holes that overlap.
pub fn clear_distance(
    plate: &Plate,
    bolts: &[Bolt],
    index: usize,
    direction: Point,
) -> EResult<Real> {
    plate.check_holes(bolts)?;
    let bolt = bolts
        .get(index)
        .ok_or_else(|| invalid(format!("Bolt {index} does not exist.")))?;
    let [dx, dy] = crate::unit(direction, "direction of the force")?;
    let radius = bolt.hole / 2.0;
    let mut clear = Real::INFINITY;
    for side in [-1.0, 0.0, 1.0] {
        let start = [
            bolt.at[0] - side * radius * dy,
            bolt.at[1] + side * radius * dx,
        ];
        if !plate.contains(start) {
            return Err(invalid(format!(
                "Hole {index} passes the edge of the plate."
            )));
        }
        let mut reach = plate.edge_distance(start, [dx, dy]);
        for (i, other) in bolts.iter().enumerate() {
            let [x, y] = [other.at[0] - start[0], other.at[1] - start[1]];
            let (along, off) = (x * dx + y * dy, (y * dx - x * dy).abs());
            let other = other.hole / 2.0;
            if i != index && along > 0.0 && off < other {
                reach = reach.min(along - math::sqrt(other * other - off * off));
            }
        }
        // The hole ends at its radius on the middle line and at its center on the sides.
        // Codes measure from the front of the hole, so all three lines do.
        clear = clear.min(reach - radius);
    }
    if clear <= 0.0 {
        return Err(invalid(format!(
            "Nothing is left in front of hole {index}; move it from the edge or the next hole."
        )));
    }
    Ok(clear)
}

/// Strength of the plate at each bolt under the force of that bolt on the plate, N. `None` for
/// a bolt without force.
///
/// # Errors
/// As [`clear_distance`], and `ENG-E-0010` when there is not one force per bolt.
pub fn bearing(
    plate: &Plate,
    bolts: &[Bolt],
    forces: &[Point],
    stress: BearingStress,
) -> EResult<Vec<Option<BoltBearing>>> {
    plate.check_holes(bolts)?;
    positive(stress.crushing, "crushing stress (Pa)")?;
    positive(stress.tearing, "tearing stress (Pa)")?;
    if forces.len() != bolts.len() {
        return Err(invalid(format!(
            "Give one force per bolt: there are {} forces and {} bolts.",
            forces.len(),
            bolts.len()
        )));
    }
    let one = |(i, (bolt, force)): (usize, (&Bolt, &Point))| {
        finite(force[0], "bolt force (N)")?;
        finite(force[1], "bolt force (N)")?;
        let size = math::hypot(force[0], force[1]);
        if size == 0.0 {
            return Ok(None);
        }
        let clear = clear_distance(plate, bolts, i, *force)?;
        Ok(Some(BoltBearing {
            force: size,
            clear,
            crushing: stress.crushing * bolt.diameter * plate.thickness(),
            tearing: stress.tearing * clear * plate.thickness(),
        }))
    };
    bolts.iter().zip(forces).enumerate().map(one).collect()
}
