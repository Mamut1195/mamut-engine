//! Concentrated force across the web of a member, as that of a beam flange on a column.
//!
//! The force enters through a flange and spreads into the web. The web can yield under it,
//! cripple beside it, or, with an equal force at the other flange, buckle between both. A flange
//! that is pulled can also bend: see [`crate::yield_line::ColumnFlange`].
//!
//! Yielding is equilibrium, and buckling has the exact elastic load of a plate, at any distance
//! from the end of the member. Crippling has no closed theory: codes fit tests with
//! [`Crippling`], whose coefficients come from the caller. [`buckling_fit`] and [`flange_fit`]
//! are the forms of two other fits.
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Web, or webs, under a force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Web {
    /// Thickness of each web, m.
    pub thickness: Real,
    /// Webs that share the force: 1 in an I-section and 2 in a tube.
    pub count: usize,
    /// Length of the member that takes the force, m.
    pub bearing: Real,
    /// From the middle of that length to the end of the member, m; `None` far from it.
    pub end: Option<Real>,
}

/// How a force spreads through the flange before it yields the web.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spread {
    /// Depth over which it spreads: from the outer face of the flange to the web toe of its
    /// fillet, m.
    pub depth: Real,
    /// Length that each side gains over that depth.
    pub slope: Real,
    /// Distance to the end, m, up to which the side of the end gains nothing.
    pub end_zone: Real,
}

/// Fit of tests of crippling:
/// `c t² (1 + (a N/d + b)(t/t_f)^e) √(E f t_f/t)` for each web.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crippling {
    /// Coefficient c, with any factor.
    pub coefficient: Real,
    /// Slope a of the loaded length over the depth.
    pub slope: Real,
    /// Offset b.
    pub offset: Real,
    /// Exponent e of the ratio of thicknesses.
    pub exponent: Real,
}

impl Web {
    /// Length of web that yields, m: the bearing length and what each side gains, never past the
    /// end of the member.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn yielding_length(&self, spread: Spread) -> EResult<Real> {
        self.check()?;
        let gain = not_negative(spread.depth, "depth of the spread (m)")?
            * not_negative(spread.slope, "slope of the spread")?;
        not_negative(spread.end_zone, "end zone (m)")?;
        let half = self.bearing / 2.0;
        let side = match self.end {
            None => half + gain,
            Some(end) if end <= spread.end_zone => half.min(end),
            Some(end) => (half + gain).min(end),
        };
        positive(half + gain + side, "length of web that yields (m)")
    }

    /// Force that yields the webs over a length, N, at a stress, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn yielding(&self, spread: Spread, stress: Real) -> EResult<Real> {
        Ok(self.area() * self.yielding_length(spread)? * positive(stress, "web stress (Pa)")?)
    }

    /// Force that cripples the webs, N, for a section with a `flange` thickness and a `depth`,
    /// m, and the modulus and yield stress of the web, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range, or a fit that gives no strength.
    pub fn crippling(
        &self,
        fit: &Crippling,
        [flange, depth]: [Real; 2],
        [modulus, stress]: [Real; 2],
    ) -> EResult<Real> {
        self.check()?;
        positive(flange, "flange thickness (m)")?;
        positive(depth, "depth of the section (m)")?;
        positive(modulus, "modulus (Pa)")?;
        positive(stress, "web stress (Pa)")?;
        positive(fit.coefficient, "crippling coefficient")?;
        for value in [fit.slope, fit.offset, fit.exponent] {
            finite(value, "crippling fit")?;
        }
        let t = self.thickness;
        let length = fit.slope * self.bearing / depth + fit.offset;
        let shape = 1.0 + length * math::powf(t / flange, fit.exponent);
        let one = fit.coefficient * t * t * shape * math::sqrt(modulus * stress * flange / t);
        positive(one * self.count as Real, "crippling strength (N)")
    }

    /// Two opposite forces that buckle the webs, N, elastic, with their edges at the flanges
    /// held in place and free to turn, `height` apart, m.
    ///
    /// Far from the end it is `4πD/h` for each web, and at the very end `(1 − ν)(3 + ν)πD/2h`:
    /// 29 % of it with ν = 0.3. In between, the free end moves by the exact solution of the
    /// strip with one half-wave between flanges.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn critical(&self, height: Real, modulus: Real, poisson: Real) -> EResult<Real> {
        self.check()?;
        positive(height, "web height (m)")?;
        positive(modulus, "modulus (Pa)")?;
        if !(0.0..0.5).contains(&finite(poisson, "Poisson's ratio")?) {
            return Err(invalid("Poisson's ratio goes from 0 to less than 0.5."));
        }
        let t = self.thickness;
        let plate = modulus * t * t * t / (12.0 * (1.0 - poisson * poisson));
        // Deflection under the force over that far from the end.
        let more = self.end.map_or(0.0, |end| {
            let s = PI * end / height;
            let left = math::exp(-s);
            let b = left * (1.0 - poisson) * (1.0 + 2.0 * s) / (3.0 + poisson);
            let a = (left * (1.0 + poisson - (1.0 - poisson) * s) + 2.0 * b) / (1.0 - poisson);
            (a + b * s) * left
        });
        Ok(4.0 * PI * plate / height / (1.0 + more) * self.count as Real)
    }

    fn area(&self) -> Real {
        self.thickness * self.count as Real
    }

    fn check(&self) -> EResult<()> {
        positive(self.thickness, "web thickness (m)")?;
        not_negative(self.bearing, "bearing length (m)")?;
        if let Some(end) = self.end {
            not_negative(end, "distance to the end of the member (m)")?;
        }
        if self.count == 0 {
            return Err(invalid("The member needs at least one web."));
        }
        Ok(())
    }
}

/// Fit of the force that buckles a web between two opposite forces, N: `c t³ √(E f)/h`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values that are not positive.
pub fn buckling_fit(
    coefficient: Real,
    [thickness, height]: [Real; 2],
    [modulus, stress]: [Real; 2],
) -> EResult<Real> {
    let t = positive(thickness, "web thickness (m)")?;
    let root =
        math::sqrt(positive(modulus, "modulus (Pa)")? * positive(stress, "web stress (Pa)")?);
    let c = positive(coefficient, "buckling coefficient")?;
    Ok(c * t * t * t * root / positive(height, "web height (m)")?)
}

/// Fit of the force that bends a flange pulled across its width, N: `c t² f`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values that are not positive.
pub fn flange_fit(coefficient: Real, thickness: Real, stress: Real) -> EResult<Real> {
    let t = positive(thickness, "flange thickness (m)")?;
    Ok(positive(coefficient, "flange coefficient")?
        * t
        * t
        * positive(stress, "flange stress (Pa)")?)
}

/// Force on a patch when a moment about its middle comes with it, N: that of the half that takes
/// more, over the whole length. Each half takes its part at its own middle.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn with_moment(force: Real, moment: Real, bearing: Real) -> EResult<Real> {
    finite(force, "force (N)")?;
    if finite(moment, "moment on the patch (N·m)")? == 0.0 {
        return Ok(force);
    }
    Ok(force + 4.0 * moment.abs() / positive(bearing, "bearing length (m)")?)
}

/// Equal plates that take part of a force from a flange into the web, one at each side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stiffeners {
    /// How many.
    pub count: usize,
    /// Width of each one, from the web, m.
    pub width: Real,
    /// Thickness, m.
    pub thickness: Real,
    /// Length along the web, m.
    pub length: Real,
    /// Corner cut to clear the fillet, along the flange and along the web, m.
    pub clip: Real,
}

impl Stiffeners {
    /// Areas of all the plates against the flange and along the web, m².
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a corner that leaves no plate.
    pub fn areas(&self) -> EResult<[Real; 2]> {
        let [flange, web] = self.contacts()?;
        let t = self.thickness * self.count as Real;
        Ok([flange * t, web * t])
    }

    /// Lengths of one plate against the flange and along the web, m, without its corners.
    ///
    /// # Errors
    /// As [`Self::areas`].
    pub fn contacts(&self) -> EResult<[Real; 2]> {
        positive(self.width, "stiffener width (m)")?;
        positive(self.thickness, "stiffener thickness (m)")?;
        positive(self.length, "stiffener length (m)")?;
        not_negative(self.clip, "corner of the stiffener (m)")?;
        if self.count == 0 {
            return Err(invalid("Give at least one stiffener."));
        }
        Ok([
            positive(self.width - self.clip, "stiffener width at the flange (m)")?,
            positive(
                self.length - 2.0 * self.clip,
                "stiffener length at the web (m)",
            )?,
        ])
    }

    /// Area, m², and inertia, m⁴, of the column that they make with a strip of web, for buckling
    /// out of the web.
    ///
    /// # Errors
    /// As [`Self::areas`], and for a strip that is not positive or thinner than the plates.
    pub fn column(&self, web: Real, strip: Real) -> EResult<[Real; 2]> {
        self.contacts()?;
        positive(web, "web thickness (m)")?;
        if positive(strip, "strip of web (m)")? < self.thickness {
            return Err(invalid(
                "The strip of web is at least as long as the stiffener is thick.",
            ));
        }
        let (t, b) = (self.thickness, self.width);
        let arm = (b + web) / 2.0;
        let own = b * t * (b * b / 12.0 + arm * arm);
        let area = self.count as Real * b * t + strip * web;
        // One plate alone leaves the centroid out of the web.
        let shift = if self.count == 1 {
            b * t * arm / area
        } else {
            0.0
        };
        let inertia = self.count as Real * own + strip * web * web * web / 12.0;
        Ok([area, inertia - area * shift * shift])
    }
}
