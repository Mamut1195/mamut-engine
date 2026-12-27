//! Buckling of the plates of a connection, with the curve and factors of the caller.
//!
//! The elastic load comes from theory, or from a coefficient that the caller takes from its
//! code, and [`engine_design::steel::member_strength`] turns it into a strength.
use crate::model::Point;
use crate::whitmore::Whitmore;
use crate::{finite, invalid, positive, unit};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_design::steel::{
    member_strength, Curve, Edge, Elasticity, MemberStrength, PlateField, PlateStress as Stresses,
    Safety,
};
use std::f64::consts::PI;

/// What turns an elastic load into a strength.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    /// Reduction by the slenderness.
    pub curve: Curve,
    /// Factors.
    pub safety: Safety,
}

/// Bar of some area and inertia that a force pushes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strut {
    /// Area, m².
    pub area: Real,
    /// Least inertia, m⁴.
    pub inertia: Real,
    /// Buckling length, with its factor, m.
    pub length: Real,
}

impl Strut {
    /// Strip of a plate, by its width and thickness, m.
    pub fn strip([width, thickness]: [Real; 2], length: Real) -> Self {
        let area = width * thickness;
        Self {
            area,
            inertia: area * thickness * thickness / 12.0,
            length,
        }
    }

    /// Force that it resists in compression, N. `steel` has its modulus and yield stress, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strength(&self, steel: [Real; 2], rule: &Rule) -> EResult<MemberStrength> {
        positive(self.area, "area of the strut (m²)")?;
        positive(self.inertia, "inertia of the strut (m⁴)")?;
        let length = positive(self.length, "buckling length (m)")?;
        let modulus = positive(steel[0], "modulus (Pa)")?;
        let critical = PI * PI * modulus * self.inertia / (length * length);
        member_strength(self.area * steel[1], critical, &rule.curve, rule.safety)
    }
}

/// Lengths of plate in front of a Whitmore section, m, from its two ends and, in the middle,
/// from its center, along the direction of the joint up to the first of some supported edges.
/// `None` where no edge is in front.
///
/// Thornton takes the mean of the three, or only that of the middle, as the length of a strip
/// that buckles.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a direction of zero or an edge without length.
pub fn free_lengths(
    section: &Whitmore,
    direction: Point,
    edges: &[[Point; 2]],
) -> EResult<[Option<Real>; 3]> {
    let [dx, dy] = unit(direction, "direction of the joint")?;
    for edge in edges {
        for value in edge.iter().flatten() {
            finite(*value, "supported edge (m)")?;
        }
        if edge[0] == edge[1] {
            return Err(invalid("A supported edge needs two different ends."));
        }
    }
    let [a, b] = section.ends;
    let middle = [0, 1].map(|i| (a[i] + b[i]) / 2.0);
    let ahead = |from: Point| {
        let view = |p: Point| {
            let [x, y] = [p[0] - from[0], p[1] - from[1]];
            [x * dx + y * dy, y * dx - x * dy]
        };
        let mut nearest: Option<Real> = None;
        for [p, q] in edges {
            let ([up, vp], [uq, vq]) = (view(*p), view(*q));
            // An end of the section can be just at the end of an edge.
            let near = 1e-9 * (vp.abs() + vq.abs());
            if vp.min(vq) > near || vp.max(vq) < -near {
                continue;
            }
            let along = if vp == vq {
                up.min(uq)
            } else {
                up + (vp / (vp - vq)).clamp(0.0, 1.0) * (uq - up)
            };
            if along > 0.0 && nearest.is_none_or(|n| along < n) {
                nearest = Some(along);
            }
        }
        nearest
    };
    Ok([ahead(a), ahead(middle), ahead(b)])
}

/// Part of a plate in bending, compression, and shear between two sections, as the web of a
/// coped beam or a long shear plate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    /// Between the sections, along the stress, m.
    pub length: Real,
    /// Across it, m.
    pub height: Real,
    /// Thickness, m.
    pub thickness: Real,
    /// How the top and bottom edges are held.
    pub edges: [Edge; 2],
    /// Moduli.
    pub material: Elasticity,
    /// Yield stress, Pa.
    pub yield_stress: Real,
    /// Critical normal stress over `π²E/(12(1 − ν²))·(t/h)²`, from a code; without it, theory
    /// gives it.
    pub coefficient: Option<Real>,
    /// Critical moment of a plate without held edges over that with a uniform moment.
    pub moment_factor: Real,
}

impl Panel {
    /// Strength as the number that multiplies some stresses, Pa: normal at the top and bottom
    /// edges, tension positive, and mean shear. `None` without compression or shear.
    ///
    /// The stress that yields is that of von Mises at the worst edge, with the mean shear. The
    /// elastic load of a panel with a held edge is that of a plate with uniform stresses along
    /// its length, simply supported at both ends. Without held edges the panel turns over as a
    /// bar of rectangular section with forks at its ends, and its shear does not count.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn strength(
        &self,
        stresses: [Real; 2],
        shear: Real,
        rule: &Rule,
    ) -> EResult<Option<MemberStrength>> {
        for value in stresses.into_iter().chain([shear]) {
            finite(value, "plate stress (Pa)")?;
        }
        positive(self.yield_stress, "yield stress (Pa)")?;
        let most = stresses[0].abs().max(stresses[1].abs());
        let mises = math::sqrt(most * most + 3.0 * shear * shear);
        if mises == 0.0 {
            return Ok(None);
        }
        let Some(critical) = self.critical(stresses, shear)? else {
            return Ok(None);
        };
        let yielding = self.yield_stress / mises;
        member_strength(yielding, critical, &rule.curve, rule.safety).map(Some)
    }

    /// Number that multiplies the stresses when the panel buckles.
    fn critical(&self, stresses: [Real; 2], shear: Real) -> EResult<Option<Real>> {
        let length = positive(self.length, "length of the panel (m)")?;
        let height = positive(self.height, "height of the panel (m)")?;
        let t = positive(self.thickness, "plate thickness (m)")?;
        let e = positive(self.material.e, "modulus (Pa)")?;
        positive(self.material.g, "shear modulus (Pa)")?;
        positive(self.moment_factor, "moment factor")?;
        let pushed = [-stresses[0], -stresses[1]];
        let most = pushed[0].max(pushed[1]);
        if let Some(k) = self.coefficient {
            let nu = self.material.poisson();
            let slope = t / height;
            let one = PI * PI * e / (12.0 * (1.0 - nu * nu)) * slope * slope;
            let critical = positive(k, "buckling coefficient")? * one;
            return Ok((most > 0.0).then(|| critical / most));
        }
        if self.edges != [Edge::Free; 2] {
            let field = PlateField {
                width: height,
                thickness: t,
                edges: self.edges,
            };
            let stress = Stresses {
                edges: pushed,
                shear: shear.abs(),
            };
            // Ten widths are long already, and the search with shear ends there.
            let length = (length < 10.0 * height).then_some(length);
            let found = field.buckling(self.material, stress, length)?;
            return Ok(found.map(|b| b.factor));
        }
        let area = height * t;
        let weak = area * t * t / 12.0;
        let torsion = area * t * t / 3.0 * (1.0 - 0.63 * t / height).max(0.0);
        // Tension does not help here, on the safe side.
        let mean = ((pushed[0] + pushed[1]) / 2.0).max(0.0) * area;
        let moment = (pushed[0] - pushed[1]).abs() / 12.0 * area * height;
        let bar = PI / length * math::sqrt(e * weak * self.material.g * torsion);
        let used =
            mean * length * length / (PI * PI * e * weak) + moment / (self.moment_factor * bar);
        Ok((used > 0.0).then(|| 1.0 / used))
    }
}
