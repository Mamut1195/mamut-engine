//! Joints of rectangular tubes beyond the bending of the face: punching, uneven branches, shear in
//! the gap, and the effect of the stress of the chord.
//!
//! A branch as wide as its chord finds stiff walls at its sides and a soft face at its two other
//! ones, so these carry less. Codes give that as an effective width with a coefficient from
//! tests, which the caller gives. The side walls go in [`crate::web`], with two webs.
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Width of a wall of a branch that works, m: `c (t/B) r b`, up to the whole b. `thickness` and
/// `width` are those of the face, and `ratio` is the strength per length of the face over that of
/// the wall, `f t/(f_b t_b)`, or 1 when a code leaves it out.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values that are not positive.
pub fn effective_width(
    wall: Real,
    [thickness, width]: [Real; 2],
    coefficient: Real,
    ratio: Real,
) -> EResult<Real> {
    positive(wall, "width of the branch (m)")?;
    let slope = positive(thickness, "thickness of the face (m)")?
        / positive(width, "width of the face (m)")?;
    let share = positive(coefficient, "coefficient of the effective width")?
        * slope
        * positive(ratio, "ratio of strengths")?;
    Ok(wall * share.min(1.0))
}

/// Line around a rectangle that carries a force into the face, with its sides across the tube
/// only in part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Perimeter {
    /// Size across the tube and along it, m.
    pub size: [Real; 2],
    /// Part of the size across that works, at its corners, m.
    pub effective: Real,
    /// How many of the two sides across work whole, 0 to 2.
    pub full_sides: usize,
}

impl Perimeter {
    /// Length that works, m.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn length(&self) -> EResult<Real> {
        self.check()?;
        let [across, along] = self.size;
        let full = self.full_sides as Real;
        positive(
            2.0 * along + full * across + (2.0 - full) * self.effective,
            "perimeter that works (m)",
        )
    }

    /// Largest force per length, N/m, of a force normal to the face, N, with moments along and
    /// across the tube, N·m. The parts add up, each at its own worst point.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a moment that no side takes.
    pub fn peak(&self, force: Real, moments: [Real; 2]) -> EResult<Real> {
        let mut peak = finite(force, "force (N)")?.abs() / self.length()?;
        let [across, along] = self.size;
        let cube = |v: Real| v * v * v;
        // Both sides across, whole or in part, and what each one leaves empty in its middle.
        let ends =
            self.full_sides as Real * across + (2 - self.full_sides) as Real * self.effective;
        let empty = (2 - self.full_sides) as Real * cube(across - self.effective);
        let inertias = [
            cube(along) / 6.0 + ends * along * along / 4.0,
            along * across * across / 2.0 + (2.0 * cube(across) - empty) / 12.0,
        ];
        for ((moment, inertia), size) in moments.iter().zip(inertias).zip([along, across]) {
            let moment = finite(*moment, "moment (N·m)")?.abs();
            if moment == 0.0 {
                continue;
            }
            peak += moment * (size / 2.0) / positive(inertia, "sides that take the moment")?;
        }
        Ok(peak)
    }

    fn check(&self) -> EResult<()> {
        not_negative(self.size[0], "size across the tube (m)")?;
        not_negative(self.size[1], "size along the tube (m)")?;
        if not_negative(self.effective, "effective width (m)")? > self.size[0] {
            return Err(invalid("The effective width is at most the whole one."));
        }
        if self.full_sides > 2 {
            return Err(invalid("A rectangle has two sides across the tube."));
        }
        Ok(())
    }
}

/// Axial strength of a rectangular tube, N, whose walls across the chord only work in part:
/// `f t (2h + b₁ + b₂ − 4t)`.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn uneven_branch(perimeter: &Perimeter, thickness: Real, stress: Real) -> EResult<Real> {
    let t = positive(thickness, "thickness of the branch (m)")?;
    let length = perimeter.length()? - 4.0 * t;
    Ok(positive(length, "walls of the branch that work (m)")?
        * t
        * positive(stress, "branch stress (Pa)")?)
}

/// What the stress of the chord leaves of the strength of its face, from tests:
/// `(a − b n − c n²)^e`, up to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChordEffect {
    /// Constant a.
    pub constant: Real,
    /// Slope b.
    pub linear: Real,
    /// Curvature c.
    pub square: Real,
    /// Exponent e.
    pub exponent: Real,
    /// Whether the slope goes over the width of the branch relative to that of the chord.
    pub over_width: bool,
    /// Whether a chord in tension keeps the whole strength.
    pub free_in_tension: bool,
}

impl ChordEffect {
    /// Factor for a stress of the chord over its strength, tension positive, and a relative
    /// `width` of the branch.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a chord that leaves nothing.
    pub fn factor(&self, used: Real, width: Real) -> EResult<Real> {
        let fields = [self.constant, self.linear, self.square, self.exponent];
        for value in fields {
            finite(value, "effect of the chord")?;
        }
        positive(self.exponent, "exponent of the effect of the chord")?;
        let used = finite(used, "stress of the chord over its strength")?;
        if used > 0.0 && self.free_in_tension {
            return Ok(1.0);
        }
        let n = used.abs();
        let slope = if self.over_width {
            self.linear / positive(width, "relative width of the branch")?
        } else {
            self.linear
        };
        let left = self.constant - slope * n - self.square * n * n;
        if left <= 0.0 {
            return Err(invalid(
                "The stress of the chord leaves no strength in its face; make the chord larger.",
            ));
        }
        Ok(math::powf(left, self.exponent).min(1.0))
    }
}

/// Fit of the force normal to the face that two branches with a gap resist, N:
/// `c β^p γ^q f t²`, with β the mean width of the branches over that of the chord and γ half the
/// width of the chord over its thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceFit {
    /// Coefficient c, with any factor.
    pub coefficient: Real,
    /// Exponent p of the relative width.
    pub width_exponent: Real,
    /// Exponent q of the slenderness.
    pub slenderness_exponent: Real,
}

impl FaceFit {
    /// The strength for the relative width, the size `[width, thickness]` of the face, m, and its
    /// yield stress, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strength(&self, width: Real, face: [Real; 2], stress: Real) -> EResult<Real> {
        let t = positive(face[1], "thickness of the face (m)")?;
        let gamma = positive(face[0], "width of the face (m)")? / (2.0 * t);
        finite(self.width_exponent, "exponent of the width")?;
        finite(self.slenderness_exponent, "exponent of the slenderness")?;
        let shape = math::powf(positive(width, "relative width")?, self.width_exponent)
            * math::powf(gamma, self.slenderness_exponent);
        Ok(positive(self.coefficient, "coefficient of the face")?
            * shape
            * positive(stress, "stress of the face (Pa)")?
            * t
            * t)
    }
}
