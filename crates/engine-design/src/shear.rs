//! Shear and torsion of reinforced concrete: truss with struts at a chosen angle.
//!
//! Cracked concrete resists shear as a truss: stirrups in tension and concrete struts in
//! compression. Torsion runs around a closed thin tube whose walls are trusses too. This is
//! equilibrium, the same everywhere. The angle of the struts, the stress they resist, and the
//! contribution of the concrete change with each code, so the caller gives them, with any
//! reduction already applied. Forces are positive magnitudes.
//!
//! ```
//! use engine_design::section::Shape;
//! use engine_design::shear::*;
//! // Illustrative values: they are not those of any code.
//! let struts = Struts { stress: 10e6, cot: 1.0 };
//! let web = Web { width: 0.3, lever_arm: 0.5, concrete: 90e3, struts };
//! let stirrups = Stirrups { area: 157e-6, legs: 2, spacing: 0.15, strength: 420e6 };
//! assert!((web.strength(&stirrups)?.total - 309_800.0).abs() < 1e-6);
//! let tube = Tube::inside(&Shape::rectangle(0.3, 0.6)?, 0.1)?;
//! assert!((tube.area - 0.2 * 0.5).abs() < 1e-12);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::section::Shape;
use crate::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// Concrete struts between cracks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Struts {
    /// Largest compression they resist, Pa.
    pub stress: Real,
    /// Cotangent of their angle with the member axis; 1 is 45°.
    pub cot: Real,
}

/// Closed stirrups perpendicular to the member axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stirrups {
    /// Area of all the legs that cross a shear crack, m².
    pub area: Real,
    /// Number of those legs. Torsion loads only the outer ones, one per wall.
    pub legs: usize,
    /// Distance between stirrups along the member, m.
    pub spacing: Real,
    /// Stress they resist, Pa.
    pub strength: Real,
}

/// Web that resists shear in one direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Web {
    /// Least width of the web, m.
    pub width: Real,
    /// Distance between the compression and tension chords, m.
    pub lever_arm: Real,
    /// Shear taken by the concrete without stirrups, N; zero when the code does not add it.
    pub concrete: Real,
    /// Struts of the truss.
    pub struts: Struts,
}

/// Shear strength of a web, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShearStrength {
    /// Contribution of the concrete.
    pub concrete: Real,
    /// Contribution of the stirrups.
    pub steel: Real,
    /// Shear that crushes the struts.
    pub crushing: Real,
    /// Strength: concrete plus steel, at most `crushing`.
    pub total: Real,
}

/// Thin closed tube that resists torsion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tube {
    /// Area inside the middle line of the wall, m².
    pub area: Real,
    /// Length of that line, m.
    pub perimeter: Real,
    /// Wall thickness, m.
    pub thickness: Real,
}

/// Torsional strength of a tube, N·m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TorsionStrength {
    /// Torque that yields the stirrups.
    pub stirrups: Real,
    /// Torque that yields the longitudinal bars.
    pub longitudinal: Real,
    /// Torque that crushes the struts.
    pub crushing: Real,
    /// The least of the three.
    pub total: Real,
}

/// How much of a member shear and torsion use together; each ratio resists up to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Combined {
    /// Share of the outer leg of the stirrups.
    pub stirrups: Real,
    /// Share of the struts of the most loaded wall.
    pub struts: Real,
    /// Tension that shear and torsion add to the longitudinal bars, N. Half of the part from
    /// shear goes to each chord; the part from torsion spreads along the perimeter.
    pub longitudinal: Real,
}

impl Struts {
    fn check(&self) -> EResult<()> {
        positive(self.stress, "strut stress (Pa)")?;
        positive(self.cot, "strut cotangent").map(|_| ())
    }

    /// Sine times cosine of the strut angle.
    fn product(&self) -> Real {
        self.cot / (1.0 + self.cot * self.cot)
    }
}

impl Stirrups {
    fn check(&self) -> EResult<()> {
        positive(self.area, "stirrup area (m²)")?;
        positive(self.spacing, "stirrup spacing (m)")?;
        positive(self.strength, "stirrup strength (Pa)")?;
        if self.legs == 0 {
            return Err(invalid("Stirrups need at least one leg."));
        }
        Ok(())
    }

    /// Force of all the legs per length of member, N/m.
    fn flow(&self) -> Real {
        self.area * self.strength / self.spacing
    }
}

impl Web {
    /// Strength with some stirrups.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strength(&self, stirrups: &Stirrups) -> EResult<ShearStrength> {
        self.check()?;
        stirrups.check()?;
        let steel = stirrups.flow() * self.lever_arm * self.struts.cot;
        let crushing = self.crushing();
        Ok(ShearStrength {
            concrete: self.concrete,
            steel,
            crushing,
            total: (self.concrete + steel).min(crushing),
        })
    }

    /// Stirrup area over spacing that a shear needs, m²/m; `None` when it crushes the struts.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn required_stirrups(&self, shear: Real, strength: Real) -> EResult<Option<Real>> {
        self.check()?;
        magnitude(shear, "shear (N)")?;
        positive(strength, "stirrup strength (Pa)")?;
        let steel = (shear - self.concrete).max(0.0);
        let needed = steel / (self.lever_arm * self.struts.cot * strength);
        Ok((shear <= self.crushing()).then_some(needed))
    }

    fn crushing(&self) -> Real {
        self.struts.stress * self.width * self.lever_arm * self.struts.product()
    }

    fn check(&self) -> EResult<()> {
        positive(self.width, "web width (m)")?;
        positive(self.lever_arm, "lever arm (m)")?;
        magnitude(self.concrete, "shear of the concrete (N)")?;
        self.struts.check()
    }
}

impl Tube {
    /// Tube of a wall `thickness` just inside the outline of a shape. Holes do not count:
    /// the caller checks that the wall fits outside them.
    ///
    /// # Errors
    /// `ENG-E-0010` for a thickness that is not positive or does not fit in the shape.
    pub fn inside(shape: &Shape, thickness: Real) -> EResult<Self> {
        positive(thickness, "wall thickness (m)")?;
        // The inner face of the wall has to fit too.
        let inner = shape.inset(thickness);
        let middle = shape.inset(thickness / 2.0);
        let (Some(_), Some((area, perimeter))) = (inner, middle) else {
            return Err(invalid("The torsion wall does not fit in the section."));
        };
        Ok(Self {
            area,
            perimeter,
            thickness,
        })
    }

    /// Strength with some stirrups and `longitudinal` area of bars around the perimeter, m²,
    /// of strength `longitudinal_strength`, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strength(
        &self,
        struts: Struts,
        stirrups: &Stirrups,
        longitudinal: Real,
        longitudinal_strength: Real,
    ) -> EResult<TorsionStrength> {
        self.check()?;
        struts.check()?;
        stirrups.check()?;
        positive(longitudinal, "longitudinal area (m²)")?;
        positive(longitudinal_strength, "longitudinal strength (Pa)")?;
        let twice = 2.0 * self.area;
        let leg = stirrups.flow() / stirrups.legs as Real;
        let from_stirrups = twice * leg * struts.cot;
        let from_bars =
            twice * longitudinal * longitudinal_strength / (self.perimeter * struts.cot);
        let crushing = self.crushing(struts);
        Ok(TorsionStrength {
            stirrups: from_stirrups,
            longitudinal: from_bars,
            crushing,
            total: from_stirrups.min(from_bars).min(crushing),
        })
    }

    /// Torque that cracks the wall at a tensile stress, N·m.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn cracking(&self, tensile_stress: Real) -> EResult<Real> {
        self.check()?;
        positive(tensile_stress, "tensile stress (Pa)")?;
        Ok(2.0 * self.area * self.thickness * tensile_stress)
    }

    fn crushing(&self, struts: Struts) -> Real {
        2.0 * self.area * self.thickness * struts.stress * struts.product()
    }

    fn check(&self) -> EResult<()> {
        positive(self.area, "tube area (m²)")?;
        positive(self.perimeter, "tube perimeter (m)")?;
        positive(self.thickness, "wall thickness (m)").map(|_| ())
    }
}

/// Shear with some stirrups and, if the member has it, torsion with the tube that resists it.
/// The struts of the web serve both.
///
/// The flow of torsion adds to that of shear on one side of the web. The struts add in
/// proportion to their own strengths, as in a hollow section; a solid one has some reserve.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn combined(
    web: &Web,
    stirrups: &Stirrups,
    shear: Real,
    torsion: Option<(&Tube, Real)>,
) -> EResult<Combined> {
    web.check()?;
    stirrups.check()?;
    magnitude(shear, "shear (N)")?;
    let cot = web.struts.cot;
    let truss = (shear - web.concrete).max(0.0);
    let legs = stirrups.legs as Real;
    let from_shear = truss / (web.lever_arm * cot * legs);
    // Force per length around the tube, the perimeter where it runs, and its share of struts.
    let (flow, perimeter, struts) = match torsion {
        Some((tube, torque)) => {
            tube.check()?;
            magnitude(torque, "torsion (N·m)")?;
            let flow = torque / (2.0 * tube.area);
            (flow, tube.perimeter, torque / tube.crushing(web.struts))
        }
        None => (0.0, 0.0, 0.0),
    };
    Ok(Combined {
        stirrups: (from_shear + flow / cot) / (stirrups.flow() / legs),
        struts: shear / web.crushing() + struts,
        longitudinal: (truss + flow * perimeter) * cot,
    })
}

fn magnitude(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? < 0.0 {
        return Err(invalid(format!("{name} cannot be negative.")));
    }
    Ok(value)
}
