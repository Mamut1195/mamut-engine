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
use engine_core::math;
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

    /// The same web with the strut angle that gives it most strength with some stirrups,
    /// between two cotangents: the one at which the stirrups yield as the struts crush, or
    /// the nearest one allowed. Flatter struts cross more stirrups and are weaker. The
    /// cotangent it had does not count.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or limits in the wrong order.
    pub fn strongest(&self, stirrups: &Stirrups, [least, most]: [Real; 2]) -> EResult<Self> {
        positive(least, "least strut cotangent")?;
        positive(most, "largest strut cotangent")?;
        if least > most {
            return Err(invalid("The strut cotangents go from least to largest."));
        }
        let at = |cot: Real| Self {
            struts: Struts { cot, ..self.struts },
            ..*self
        };
        at(least).check()?;
        stirrups.check()?;
        let steel = |cot: Real| self.concrete + stirrups.flow() * self.lever_arm * cot;
        let yields_first = |cot: Real| steel(cot) <= at(cot).crushing();
        // Below 1, flatter struts only help. Above, the struts lose what the stirrups gain.
        let mut low = least.max(most.min(1.0));
        let mut high = most;
        if !yields_first(low) {
            return Ok(at(low));
        }
        if yields_first(high) {
            return Ok(at(high));
        }
        loop {
            let middle = low + (high - low) / 2.0;
            if middle <= low || middle >= high {
                return Ok(at(low));
            }
            if yields_first(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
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

/// One direction of a member: its web, its stirrups, and the shear that they resist, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    /// Web of this direction.
    pub web: Web,
    /// Stirrups with legs along this direction.
    pub stirrups: Stirrups,
    /// Shear in this direction.
    pub shear: Real,
}

impl Side {
    fn check(&self) -> EResult<()> {
        self.web.check()?;
        self.stirrups.check()?;
        magnitude(self.shear, "shear (N)").map(|_| ())
    }

    /// Shares of the shear alone, with the part that the concrete takes already removed.
    fn shear_shares(&self, truss: Real) -> Combined {
        let Web {
            lever_arm, struts, ..
        } = self.web;
        Combined {
            stirrups: truss / (self.stirrups.flow() * lever_arm * struts.cot),
            struts: self.shear / self.web.crushing(),
            longitudinal: truss * struts.cot,
        }
    }

    /// Shares of the torsion alone, in one leg and in the wall of this direction.
    fn torsion_shares(&self, tube: &Tube, torque: Real) -> Combined {
        let cot = self.web.struts.cot;
        let leg = self.stirrups.flow() / self.stirrups.legs as Real;
        let flow = torque / (2.0 * tube.area);
        Combined {
            stirrups: flow / (cot * leg),
            struts: torque / tube.crushing(self.web.struts),
            longitudinal: flow * tube.perimeter * cot,
        }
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
    let side = Side {
        web: *web,
        stirrups: *stirrups,
        shear,
    };
    side.check()?;
    let alone = side.shear_shares((shear - web.concrete).max(0.0));
    let Some((tube, torque)) = torsion else {
        return Ok(alone);
    };
    check_torsion(tube, torque)?;
    Ok(alone.plus(side.torsion_shares(tube, torque)))
}

/// Shear in two perpendicular directions at once, and torsion if the member has it.
///
/// `exponent` joins the shares `a` and `b` of the directions as `(aⁿ + bⁿ)^(1/n)`: 1 adds
/// them, and 2 is an ellipse, which for a round section with equal sides is exact. Codes
/// choose the value. The concrete reaches its own strength on the same surface, so it is not
/// counted twice. With one shear at zero this is [`combined`] for the other one, with the
/// torsion of the worse side.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range or an exponent below 1.
pub fn combined_both(
    sides: [&Side; 2],
    torsion: Option<(&Tube, Real)>,
    exponent: Real,
) -> EResult<Combined> {
    if finite(exponent, "shear exponent")? < 1.0 {
        return Err(invalid("The shear exponent must be at least 1."));
    }
    for side in sides {
        side.check()?;
    }
    let join = |[a, b]: [Real; 2]| join(a, b, exponent);
    // Times that the shears exceed what the concrete takes by itself in their direction.
    let excess = join(sides.map(|s| {
        if s.shear > 0.0 {
            s.shear / s.web.concrete
        } else {
            0.0
        }
    }));
    let alone = sides.map(|s| {
        let concrete = if excess > 1.0 {
            s.shear / excess
        } else {
            s.shear
        };
        s.shear_shares((s.shear - concrete).max(0.0))
    });
    let shear = Combined {
        stirrups: join(alone.map(|s| s.stirrups)),
        struts: join(alone.map(|s| s.struts)),
        longitudinal: alone[0].longitudinal + alone[1].longitudinal,
    };
    let Some((tube, torque)) = torsion else {
        return Ok(shear);
    };
    check_torsion(tube, torque)?;
    let [a, b] = sides.map(|s| s.torsion_shares(tube, torque));
    Ok(shear.plus(Combined {
        stirrups: a.stirrups.max(b.stirrups),
        struts: a.struts.max(b.struts),
        longitudinal: a.longitudinal.max(b.longitudinal),
    }))
}

impl Combined {
    fn plus(self, other: Self) -> Self {
        Self {
            stirrups: self.stirrups + other.stirrups,
            struts: self.struts + other.struts,
            longitudinal: self.longitudinal + other.longitudinal,
        }
    }
}

/// `(aⁿ + bⁿ)^(1/n)`, without overflow and exact when either is zero.
fn join(a: Real, b: Real, exponent: Real) -> Real {
    let (large, small) = (a.max(b), a.min(b));
    if small == 0.0 || large.is_infinite() {
        return large;
    }
    large * math::powf(1.0 + math::powf(small / large, exponent), 1.0 / exponent)
}

fn check_torsion(tube: &Tube, torque: Real) -> EResult<()> {
    tube.check()?;
    magnitude(torque, "torsion (N·m)").map(|_| ())
}

fn magnitude(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? < 0.0 {
        return Err(invalid(format!("{name} cannot be negative.")));
    }
    Ok(value)
}
