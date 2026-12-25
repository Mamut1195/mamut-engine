//! Resultant, overturning, sliding and stresses at the faces of a section.
use super::actions::{Action, Cause, Loading, Total};
use super::section::Section;
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};
use engine_geo::footing::{sliding, Friction, Point, Sliding, SlidingInput};

/// Forces of a [`Total`] in the axes of a section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resultant {
    /// Compression across the section, N/m.
    pub normal: Real,
    /// Force along the section, N/m, positive toward downstream.
    pub shear: Real,
    /// Distance along the section from the downstream end to the resultant, m; `None` without
    /// compression.
    pub from_downstream: Option<Real>,
}

/// Moments about the downstream end, N·m/m, neither negative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tipping {
    /// Sum of those that hold the dam.
    pub resisting: Real,
    /// Sum of those that tip it downstream.
    pub overturning: Real,
}

/// Stresses at a face, right beside it, Pa, positive in compression.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceStress {
    /// Normal to the section.
    pub normal: Real,
    /// Along the section, positive when what is above is pushed downstream.
    pub shear: Real,
    /// Normal to the previous two.
    pub parallel: Real,
    /// Largest principal stress.
    pub major: Real,
    /// Smallest principal stress, in the plane of the profile; negative in tension.
    pub minor: Real,
}

/// Adds the factored moments of the actions, those of the vertical and the horizontal force of
/// each one apart. A dam slides or crushes its toe before it turns over, so the place of the
/// resultant says more than their ratio.
///
/// # Errors
/// `ENG-E-0008` for a factor or a sum that is not finite.
pub fn tipping(actions: &[Action], factor: impl Fn(Cause) -> Real) -> EResult<Tipping> {
    let mut tipping = Tipping {
        resisting: 0.0,
        overturning: 0.0,
    };
    for a in actions {
        let f = finite(factor(a.cause), "factor of an action")?;
        for moment in [f * a.restoring, -f * a.overturning] {
            if moment >= 0.0 {
                tipping.resisting += moment;
            } else {
                tipping.overturning -= moment;
            }
        }
    }
    finite(tipping.resisting, "resisting moment (N·m/m)")?;
    finite(tipping.overturning, "overturning moment (N·m/m)")?;
    Ok(tipping)
}

impl Section {
    /// The total in the axes of the section.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn resultant(&self, total: &Total) -> EResult<Resultant> {
        let [tx, ty] = self.along();
        let normal = finite(
            total.vertical * tx + total.horizontal * ty,
            "normal force (N/m)",
        )?;
        let shear = finite(
            total.horizontal * tx - total.vertical * ty,
            "force along the section (N/m)",
        )?;
        finite(total.moment, "moment on the section (N·m/m)")?;
        Ok(Resultant {
            normal,
            shear,
            from_downstream: (normal > 0.0).then(|| total.moment / normal),
        })
    }

    /// Normal stress at the upstream and the downstream end by the beam formula, Pa, with
    /// tension if it comes out: `N/L·(1 ∓ 6e/L)`. If the section cannot take that tension, use
    /// [`Section::crack`].
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn normal_stresses(&self, total: &Total) -> EResult<[Real; 2]> {
        let normal = self.resultant(total)?.normal;
        let l = self.length();
        // Moment about the downstream end: N·L/2 − M(middle).
        let upstream = (6.0 * total.moment / l - 2.0 * normal) / l;
        let downstream = 2.0 * normal / l - upstream;
        Ok([
            finite(upstream, "upstream stress (Pa)")?,
            finite(downstream, "downstream stress (Pa)")?,
        ])
    }

    /// Stresses beside the upstream and the downstream face, from the normal stresses there and
    /// what pushes on each face. They are exact for those normal stresses: the balance of a
    /// wedge at the face.
    ///
    /// `normal` comes from [`Self::normal_stresses`] with the same loading and factors. If the
    /// uplift is in them, they and the result are effective stresses, without the water in the
    /// pores.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for loads outside their range
    /// or a face that runs along the section.
    pub fn face_stresses(
        &self,
        loading: &Loading,
        normal: [Real; 2],
        factor: impl Fn(Cause) -> Real,
    ) -> EResult<[FaceStress; 2]> {
        self.actions(loading)?;
        let pushes = self.end_pressures(loading, &factor)?;
        let pores = self.end_uplift(loading);
        let water = finite(factor(Cause::Uplift), "factor of an action")?;
        let upstream = self.face(
            &self.upstream_face,
            1.0,
            normal[0],
            pushes[0],
            water * pores[0],
        )?;
        let downstream = self.face(
            &self.downstream_face,
            -1.0,
            normal[1],
            pushes[1],
            water * pores[1],
        )?;
        Ok([upstream, downstream])
    }

    fn face(
        &self,
        face: &[Point],
        side: Real,
        normal: Real,
        push: [Real; 2],
        pore: Real,
    ) -> EResult<FaceStress> {
        let (a, b) = (face[0], face[1]);
        let length = math::hypot(b[0] - a[0], b[1] - a[1]);
        // Outward normal of the face, and the stress on it with compression positive.
        let m = [
            -side * (b[1] - a[1]) / length,
            side * (b[0] - a[0]) / length,
        ];
        let stress = [(push[0] - pore) * m[0], (push[1] - pore) * m[1]];
        let [tx, ty] = self.along();
        let (mt, mn) = (m[0] * tx + m[1] * ty, -m[0] * ty + m[1] * tx);
        let (st, sn) = (
            stress[0] * tx + stress[1] * ty,
            -stress[0] * ty + stress[1] * tx,
        );
        if mt.abs() < 1e-6 {
            return Err(invalid(
                "Dam: the face runs along the section, so its stresses are not defined; move the \
                 cut.",
            ));
        }
        let tau = (sn - finite(normal, "normal stress (Pa)")? * mn) / mt;
        let parallel = (st - tau * mn) / mt;
        let middle = (normal + parallel) / 2.0;
        let radius = math::hypot((normal - parallel) / 2.0, tau);
        Ok(FaceStress {
            normal,
            shear: finite(-tau, "shear stress (Pa)")?,
            parallel: finite(parallel, "stress along the section (Pa)")?,
            major: finite(middle + radius, "principal stress (Pa)")?,
            minor: finite(middle - radius, "principal stress (Pa)")?,
        })
    }

    /// Sliding along the section: the force along it against friction and cohesion, with
    /// cohesion only on `compressed`, m, of its length (the whole one, or that of
    /// [`Crack::compressed`](super::Crack)). `passive`, N/m, is what the rock downstream resists
    /// along the section, if it counts.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a section without
    /// compression, a compressed length beyond the section, or negative strengths.
    pub fn sliding(
        &self,
        total: &Total,
        friction: Friction,
        cohesion: Real,
        compressed: Real,
        passive: Option<Real>,
    ) -> EResult<Sliding> {
        let r = self.resultant(total)?;
        if r.normal < 0.0 {
            return Err(invalid(
                "Dam: the section is in tension, so it has no friction; check the weight and the \
                 uplift.",
            ));
        }
        if finite(compressed, "compressed length (m)")? > self.length() * (1.0 + 1e-9) {
            return Err(invalid(
                "Dam: the compressed length is longer than the section.",
            ));
        }
        sliding(&SlidingInput {
            horizontal: [r.shear, 0.0],
            normal: r.normal,
            friction,
            adhesion: cohesion,
            adhesion_area: compressed,
            passive,
        })
    }
}
