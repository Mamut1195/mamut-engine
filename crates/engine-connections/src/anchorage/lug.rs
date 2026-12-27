//! Shear lug: a plate under the base plate that presses on the concrete with one face.
use super::{Check, Concrete, EdgeBreakout, Limit, Quantity};
use crate::model::{Action, Point};
use crate::shares::combined;
use crate::yield_line::plastic_moment;
use crate::{finite, invalid, not_negative, positive, unit};
use engine_core::{EResult, Real};

/// Flat lug. It takes shear only across its face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lug {
    /// Center of its plan, m.
    pub at: Point,
    /// Across its face; its length and its sense do not matter.
    pub direction: Point,
    /// Of its face, m.
    pub width: Real,
    /// Of the plate, m.
    pub thickness: Real,
    /// From the base plate to where the concrete starts to press, as the grout, m.
    pub top: Real,
    /// From the base plate to its end, m.
    pub depth: Real,
    /// Largest depth of concrete that presses, m. `None` takes the whole face.
    pub bearing_depth: Option<Real>,
    /// Part that it takes, in its direction, of the shear that friction leaves.
    pub share: Real,
}

/// Strengths of a lug, with every factor. Only those given are compared.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LugStrength {
    /// Pressure of the concrete on the face, Pa.
    pub bearing: Option<Real>,
    /// Normal stress of the plate, Pa, all of it plastic.
    pub normal: Option<Real>,
    /// Shear stress of the plate, Pa.
    pub shear: Option<Real>,
    /// Exponent of the shares of bending and shear; see [`combined`].
    pub exponent: Real,
}

impl Lug {
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for sizes that are not positive, a lug that does not reach
    /// the concrete, or a share out of 0 to 1.
    pub fn check(&self) -> EResult<()> {
        finite(self.at[0], "lug x (m)")?;
        finite(self.at[1], "lug y (m)")?;
        unit(self.direction, "direction of the lug")?;
        positive(self.width, "width of the lug (m)")?;
        positive(self.thickness, "thickness of the lug (m)")?;
        not_negative(self.top, "top of the concrete at the lug (m)")?;
        if finite(self.depth, "depth of the lug (m)")? <= self.top {
            return Err(invalid(
                "The lug does not reach the concrete: its depth must pass its top.",
            ));
        }
        if let Some(depth) = self.bearing_depth {
            positive(depth, "bearing depth of the lug (m)")?;
        }
        if positive(self.share, "share of the lug")? > 1.0 {
            return Err(invalid("The share of the lug goes from 0 to 1."));
        }
        Ok(())
    }

    /// Unit vector across the face. It is zero only for a lug that [`Self::check`] rejects.
    pub fn normal(&self) -> Point {
        unit(self.direction, "direction of the lug").unwrap_or([0.0; 2])
    }

    /// Depth of concrete that presses, m.
    pub fn pressed(&self) -> Real {
        let all = self.depth - self.top;
        self.bearing_depth.map_or(all, |most| all.min(most))
    }

    /// From the base plate to the resultant of the pressure, m.
    pub fn arm(&self) -> Real {
        self.top + self.pressed() / 2.0
    }

    /// What the lug and its reaction put on the base plate and on their weld, about the center
    /// of the lug: the force that it takes and its moment.
    pub fn action(&self, force: Point) -> Action {
        let arm = self.arm();
        Action {
            force: [force[0], force[1], 0.0],
            moment: [-arm * force[1], arm * force[0], 0.0],
            at: [0.0; 2],
        }
    }

    /// Checks of the lug at a place under the force that it takes, N, and of the concrete in
    /// front of it. The index of a breakout is the side of the concrete.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, or a lug out of the concrete or
    /// deeper than it.
    pub fn checks(
        &self,
        index: usize,
        force: Point,
        strength: &LugStrength,
        breakout: Option<(&EdgeBreakout, &Concrete)>,
    ) -> EResult<Vec<Check>> {
        self.check()?;
        let [nx, ny] = self.normal();
        let shear = finite(force[0] * nx + force[1] * ny, "force of the lug (N)")?.abs();
        let mut found = Vec::new();
        let mut add = |limit, quantity, of| found.push(Check::new(limit, index, quantity, of));
        if let Some(stress) = strength.bearing {
            let bearing = positive(stress, "bearing strength of the lug (Pa)")?;
            let of = [shear, bearing * self.width * self.pressed()];
            add(Limit::LugBearing, Quantity::Force, of);
        }
        let mut shares = Vec::new();
        if let Some(stress) = strength.normal {
            let of = [
                shear * self.arm(),
                plastic_moment(self.thickness, stress)? * self.width,
            ];
            shares.push(of[0] / of[1]);
            add(Limit::LugBending, Quantity::Moment, of);
        }
        if let Some(stress) = strength.shear {
            let stress = positive(stress, "shear strength of the lug (Pa)")?;
            let of = [shear, stress * self.width * self.thickness];
            shares.push(of[0] / of[1]);
            add(Limit::LugShear, Quantity::Force, of);
        }
        if shares.len() == 2 {
            let used = combined(&shares, strength.exponent)?;
            add(Limit::LugCombined, Quantity::Ratio, [used, 1.0]);
        }
        if let Some((edge, concrete)) = breakout {
            concrete.check()?;
            edge.check()?;
            let corners = self.corners();
            if corners.iter().any(|p| !concrete.block.contains(*p)) {
                return Err(invalid("The lug is outside the concrete."));
            }
            if self.depth - self.top > concrete.block.thickness() {
                return Err(invalid("The lug is deeper than the concrete."));
            }
            found.extend(edge.of_lug(concrete, &corners, self.pressed(), force));
        }
        Ok(found)
    }

    fn corners(&self) -> [Point; 4] {
        let [nx, ny] = self.normal();
        let (t, w) = (self.thickness / 2.0, self.width / 2.0);
        [[t, w], [t, -w], [-t, w], [-t, -w]]
            .map(|[a, b]| [self.at[0] + a * nx - b * ny, self.at[1] + a * ny + b * nx])
    }
}
