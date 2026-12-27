//! Panel zone: the web of a column between the flanges of the beams.
//!
//! The moments of the beams enter as flange forces and shear the panel. It yields in shear;
//! after that, the frame of column flanges and stiffeners around it still bends at its four
//! corners. [`Doubled`] adds plates beside the web, which take their part of the shear and bring it
//! through their edges.
use crate::{finite, not_negative, positive};
use engine_core::{EResult, Real};

/// Web panel of a column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    /// Width that takes shear, along the beams, m.
    pub width: Real,
    /// Height between the centers of the beam flanges, m.
    pub height: Real,
    /// Thickness of the web, m, with any doubler plates that are not in a [`Doubled`].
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

/// Doubler plate beside the web of a [`Panel`], welded to it along its four edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Doubler {
    /// Along the beams, between the lines of weld, m.
    pub width: Real,
    /// Thickness, m.
    pub thickness: Real,
    /// Shear modulus, Pa.
    pub shear_modulus: Real,
    /// Shear stress at yield, Pa.
    pub yield_stress: Real,
}

impl Doubler {
    /// Shear that yields it, N.
    pub fn strength(&self) -> Real {
        self.yield_stress * self.width * self.thickness
    }

    /// Force per length along its four edges under its shear, N/m. A plate in pure shear has the
    /// same one along the column flanges and across them.
    pub fn flow(&self, shear: Real) -> Real {
        shear / self.width
    }

    fn check(&self) -> EResult<()> {
        for (value, name) in [
            (self.width, "doubler width (m)"),
            (self.thickness, "doubler thickness (m)"),
            (self.shear_modulus, "shear modulus of the doubler (Pa)"),
            (
                self.yield_stress,
                "shear stress at yield of the doubler (Pa)",
            ),
        ] {
            positive(value, name)?;
        }
        Ok(())
    }
}

/// A [`Panel`], whose thickness is that of the web alone, with its doubler plates.
#[derive(Clone, Debug, PartialEq)]
pub struct Doubled {
    /// Web and frame.
    pub panel: Panel,
    /// Plates beside it, at one side or at both.
    pub doublers: Vec<Doubler>,
}

impl Doubled {
    /// Elastic stiffness of web, plates, and frame, as shear over strain, N.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn stiffness(&self) -> EResult<Real> {
        let web = self.panel.stiffness()?;
        self.doublers.iter().try_fold(web, |sum, d| {
            d.check()?;
            Ok(sum + d.shear_modulus * d.width * d.thickness)
        })
    }

    /// Shear with everything yielded, N.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strength(&self) -> EResult<Real> {
        let web = self.panel.strength()?;
        self.doublers.iter().try_fold(web, |sum, d| {
            d.check()?;
            Ok(sum + d.strength())
        })
    }

    /// Shear of each doubler plate, N, under one of the panel, which has any sign.
    ///
    /// Web, plates, and frame have the same strain. Each one is elastic up to its yield, and past
    /// it the others take what is left. A shear above [`Self::strength`] leaves all of them there.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn shares(&self, shear: Real) -> EResult<Vec<Real>> {
        let whole = self.strength()?;
        let shear = finite(shear, "shear of the panel (N)")?;
        let own = |d: &Doubler| (d.shear_modulus * d.width * d.thickness, d.strength());
        if shear.abs() >= whole {
            let sign = shear.signum();
            return Ok(self.doublers.iter().map(|d| sign * d.strength()).collect());
        }
        let web = &self.panel;
        let mut parts = vec![(
            web.shear_modulus * web.width * web.thickness,
            web.yield_stress * web.width * web.thickness,
        )];
        if let Some(c) = web.corners {
            parts.push((4.0 * c.stiffness / web.height, 4.0 * c.moment / web.height));
        }
        parts.extend(self.doublers.iter().map(own));
        // From the first one that yields to the last one.
        parts.sort_by(|a, b| (a.1 / a.0).total_cmp(&(b.1 / b.0)));
        let mut rest = shear.abs();
        let mut stiffness: Real = parts.iter().map(|p| p.0).sum();
        let mut strain = 0.0;
        for (own, strength) in parts {
            strain = rest / stiffness;
            if strain <= strength / own {
                break;
            }
            rest -= strength;
            stiffness -= own;
        }
        let taken = |d: &Doubler| {
            let (stiffness, strength) = own(d);
            shear.signum() * (stiffness * strain).min(strength)
        };
        Ok(self.doublers.iter().map(taken).collect())
    }
}
