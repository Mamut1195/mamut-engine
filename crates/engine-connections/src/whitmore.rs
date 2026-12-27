//! Width of a plate that works at the end of a joint, by Whitmore.
//!
//! The force spreads from each bolt or weld at an angle, usually 30°, up to the last row. The
//! method gives the peak stress of a gusset plate well, but not where the plate buckles.
use crate::model::{Plate, Point};
use crate::{finite, invalid, positive, unit};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::FRAC_PI_2;

/// Section across the force at the end of the joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Whitmore {
    /// Width inside the plate, m.
    pub width: Real,
    /// Width if the plate had no edges, m.
    pub spread: Real,
    /// Ends of the section inside the plate.
    pub ends: [Point; 2],
}

impl Whitmore {
    /// Force on the section at a uniform stress, N.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a stress that is not positive.
    pub fn strength(&self, plate: &Plate, stress: Real) -> EResult<Real> {
        Ok(self.width * plate.thickness() * positive(stress, "stress on the section (Pa)")?)
    }
}

/// How many bolts are in the last row of a joint, within a distance of it, m.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a direction of zero.
pub fn last_row(points: &[Point], direction: Point, within: Real) -> EResult<usize> {
    let [x, y] = unit(direction, "direction of the joint")?;
    let along = points.iter().map(|p| p[0] * x + p[1] * y);
    let last = along.clone().fold(Real::NEG_INFINITY, Real::max);
    Ok(along.filter(|a| last - a <= within).count())
}

/// Whitmore section of a joint.
///
/// `points` are bolt centers, or the ends of welds. `direction` goes into the plate, from the
/// first row to the last, whether the force pulls or pushes. `angle` is that of the spread at
/// each side, rad. The section stops at the edges of the plate.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for no points, a direction of zero, an angle outside 0 to π/2,
/// or a section whose middle is outside the plate.
pub fn whitmore(
    plate: &Plate,
    points: &[Point],
    direction: Point,
    angle: Real,
) -> EResult<Whitmore> {
    let along = unit(direction, "direction of the joint")?;
    if !(0.0..FRAC_PI_2).contains(&finite(angle, "angle of the spread (rad)")?) {
        return Err(invalid(
            "The spread angle goes from 0 to less than π/2 rad.",
        ));
    }
    if points.is_empty() {
        return Err(invalid("Give at least one bolt or weld end."));
    }
    let left = [-along[1], along[0]];
    let mut places = Vec::with_capacity(points.len());
    for p in points {
        finite(p[0], "point x (m)")?;
        finite(p[1], "point y (m)")?;
        places.push([
            p[0] * along[0] + p[1] * along[1],
            p[0] * left[0] + p[1] * left[1],
        ]);
    }
    let last = places.iter().fold(Real::NEG_INFINITY, |m, p| m.max(p[0]));
    let slope = math::tan(angle);
    let most = |side: Real| {
        let reach = places.iter().map(|p| side * p[1] + (last - p[0]) * slope);
        reach.fold(Real::NEG_INFINITY, Real::max)
    };
    let (high, low) = (most(1.0), most(-1.0));
    let middle = (high - low) / 2.0;
    let place = |across: Real| [0, 1].map(|i| last * along[i] + across * left[i]);
    if !plate.contains(place(middle)) {
        return Err(invalid(
            "The last row is outside the plate; check the direction of the joint.",
        ));
    }
    let half = (high + low) / 2.0;
    let up = half.min(plate.edge_distance(place(middle), left));
    let down = half.min(plate.edge_distance(place(middle), [-left[0], -left[1]]));
    Ok(Whitmore {
        width: up + down,
        spread: 2.0 * half,
        ends: [place(middle - down), place(middle + up)],
    })
}
