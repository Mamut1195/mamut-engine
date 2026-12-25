//! Panel zone: the web of a column between the flanges of the beams.
//!
//! The moments of the beams enter as flange forces and shear the panel. It yields in shear;
//! after that, the frame of column flanges and stiffeners around it still bends at its four
//! corners.
use crate::{finite, not_negative, positive};
use engine_core::{EResult, Real};

/// Web panel of a column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    /// Width that takes shear, along the beams, m.
    pub width: Real,
    /// Height between the centers of the beam flanges, m.
    pub height: Real,
    /// Thickness with any doubler plates, m.
    pub thickness: Real,
    /// Shear modulus, Pa.
    pub shear_modulus: Real,
    /// Shear stress at yield that the caller gives, Pa. A code that reduces it for the axial
    /// force of the column does so here.
    pub yield_stress: Real,
    /// Frame around the panel, if it counts.
    pub corners: Option<Corner>,
}

/// One of the four equal corners of the frame around a panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    /// Moment per rotation, N·m/rad.
    pub stiffness: Real,
    /// Plastic moment, N·m: the lesser of column flange and beam flange or stiffener.
    pub moment: Real,
}

/// Shear and strain of a panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelState {
    /// Shear of web and frame, N.
    pub shear: Real,
    /// Shear stress in the web, Pa.
    pub stress: Real,
    /// Moment in each corner, N·m.
    pub corner: Real,
}

impl Panel {
    /// Shear in a panel, N, between beams at both sides: `(M₁ + M₂)/height − V`.
    ///
    /// `moments` are those of both beams at the column faces, N·m, positive when they turn the
    /// joint the same way. `column` is the shear of the column above and below, N, which goes
    /// against that of the flanges.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn demand(&self, moments: [Real; 2], column: Real) -> EResult<Real> {
        self.check()?;
        let sum =
            finite(moments[0], "beam moment (N·m)")? + finite(moments[1], "beam moment (N·m)")?;
        Ok(sum / self.height - finite(column, "column shear (N)")?)
    }

    /// Elastic stiffness of the web and its frame, as shear over strain, N.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn stiffness(&self) -> EResult<Real> {
        self.check()?;
        let frame = self
            .corners
            .map_or(0.0, |c| 4.0 * c.stiffness / self.height);
        Ok(self.shear_modulus * self.width * self.thickness + frame)
    }

    /// The same stiffness as the moment that turns the panel over its strain, N·m/rad, for a
    /// rotational spring in a model.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn rotational_stiffness(&self) -> EResult<Real> {
        Ok(self.stiffness()? * self.height)
    }

    /// Shear with the web yielded and the four corners at their plastic moment, N.
    ///
    /// The corners add `4 M / height`: the work of four hinges over that of the shear. They
    /// need strains several times those at which the web yields.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strength(&self) -> EResult<Real> {
        self.check()?;
        let frame = self.corners.map_or(0.0, |c| 4.0 * c.moment / self.height);
        Ok(self.yield_stress * self.width * self.thickness + frame)
    }

    /// Shear at a shear strain, rad, with web and corners elastic and then plastic.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a negative strain.
    pub fn at(&self, strain: Real) -> EResult<PanelState> {
        self.check()?;
        not_negative(strain, "shear strain (rad)")?;
        let stress = (self.shear_modulus * strain).min(self.yield_stress);
        let corner = self
            .corners
            .map_or(0.0, |c| (c.stiffness * strain).min(c.moment));
        Ok(PanelState {
            shear: stress * self.width * self.thickness + 4.0 * corner / self.height,
            stress,
            corner,
        })
    }

    fn check(&self) -> EResult<()> {
        for (value, name) in [
            (self.width, "panel width (m)"),
            (self.height, "panel height (m)"),
            (self.thickness, "panel thickness (m)"),
            (self.shear_modulus, "shear modulus (Pa)"),
            (self.yield_stress, "shear stress at yield (Pa)"),
        ] {
            positive(value, name)?;
        }
        if let Some(corner) = self.corners {
            positive(corner.stiffness, "stiffness of a corner (N·m/rad)")?;
            positive(corner.moment, "plastic moment of a corner (N·m)")?;
        }
        Ok(())
    }
}
