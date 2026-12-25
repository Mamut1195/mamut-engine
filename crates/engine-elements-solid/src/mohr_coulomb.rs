//! Mohr–Coulomb plasticity without hardening.
use crate::law::{LawResponse, SolidLaw};
use crate::plastic::{Base, Strength, STATE_LEN};
use crate::principal::PrincipalResponse;
use crate::voigt::{Tangent, Voigt};
use engine_core::math;
use engine_core::{EResult, Real};
use std::sync::Arc;

/// Elastic up to the strength of Mohr–Coulomb and perfectly plastic beyond, for soil in
/// effective stresses, or saturated clay without drainage with zero friction (Tresca).
///
/// With the principal stresses σ1 ≥ σ2 ≥ σ3, tension positive, the limit is
/// `(1 + sin φ) σ1 − (1 − sin φ) σ3 = 2 c cos φ`. The surface is a pyramid: a stress beyond
/// it goes back exactly to a face, an edge, or the apex, in closed form.
///
/// It takes tension up to `c / tan φ`, which cracked ground does not have. Without dilatancy
/// no plastic flow of the theory brings a stress back from beyond the apex; it is put on
/// the apex.
///
/// History: plastic strain in the six components, and its accumulated size.
#[derive(Clone, Debug)]
pub struct MohrCoulomb {
    base: Base,
    e: Real,
    nu: Real,
    strength: Strength,
}

impl MohrCoulomb {
    /// E > 0 in Pa, −1 < ν < 0.5.
    pub fn new(e: Real, nu: Real, strength: Strength) -> EResult<Self> {
        strength.check()?;
        Ok(Self {
            base: Base::new(e, nu)?,
            e,
            nu,
            strength,
        })
    }

    /// Returns a principal stress that is outside; None if it is inside.
    fn plastic(&self, trial: &[Real; 3]) -> Option<PrincipalResponse> {
        let Strength {
            cohesion,
            friction,
            dilatancy,
        } = self.strength;
        let (sin, cos) = math::sin_cos(friction);
        let swell = math::sin(dilatancy);
        let limit = 2.0 * cohesion * cos;
        // Face where axis `i` has the largest stress and `j` the smallest.
        let face = |i: usize, j: usize| -> Face {
            let mut normal = [0.0; 3];
            let mut flow = [0.0; 3];
            (normal[i], normal[j]) = (1.0 + sin, sin - 1.0);
            (flow[i], flow[j]) = (1.0 + swell, swell - 1.0);
            Face { normal, flow }
        };
        let main = face(0, 2);
        let size = trial.iter().fold(limit, |m, v| m.max(v.abs()));
        if dot(&main.normal, trial) - limit <= 1e-14 * size {
            return None;
        }
        let d = self.base.principal();
        let on_face = back_to(&d, trial, limit, &[main]);
        let [a, b, c] = on_face.stress;
        if a >= b && b >= c {
            return Some(on_face);
        }
        // Past an edge, the face on its other side acts too.
        let edges = [(a < b, face(1, 2)), (b < c, face(0, 1))];
        for (past, other) in edges {
            if past {
                let on_edge = back_to(&d, trial, limit, &[main, other]);
                let [a, b, c] = on_edge.stress;
                // On an edge two stresses are equal up to rounding; the third must stay on
                // its side, or the edge has ended at the apex.
                let ordered = if other.normal[0] == 0.0 {
                    b >= c
                } else {
                    a >= b
                };
                if ordered || sin == 0.0 {
                    return Some(on_edge);
                }
            }
        }
        Some(PrincipalResponse {
            stress: [cohesion * cos / sin; 3],
            tangent: [[0.0; 3]; 3],
        })
    }
}

/// Face of the pyramid: normal, and direction of the plastic strain.
#[derive(Clone, Copy)]
struct Face {
    normal: [Real; 3],
    flow: [Real; 3],
}

fn dot(a: &[Real; 3], b: &[Real; 3]) -> Real {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Return to one face or to the edge between two, all with `normal · σ = limit`, and its
/// derivative with respect to the strain: `D − Σ D bi (aiᵀ D bj)⁻¹ ajᵀ D`.
fn back_to(
    d: &[[Real; 3]; 3],
    trial: &[Real; 3],
    limit: Real,
    faces: &[Face],
) -> PrincipalResponse {
    let apply = |v: &[Real; 3]| -> [Real; 3] { std::array::from_fn(|i| dot(&d[i], v)) };
    let pushes: Vec<[Real; 3]> = faces.iter().map(|f| apply(&f.flow)).collect();
    let normals: Vec<[Real; 3]> = faces.iter().map(|f| apply(&f.normal)).collect();
    let inverse: Vec<Vec<Real>> = match faces {
        [f] => vec![vec![1.0 / dot(&f.normal, &pushes[0])]],
        [f, g] => {
            let (a, b) = (dot(&f.normal, &pushes[0]), dot(&f.normal, &pushes[1]));
            let (c, e) = (dot(&g.normal, &pushes[0]), dot(&g.normal, &pushes[1]));
            let det = a * e - b * c;
            vec![vec![e / det, -b / det], vec![-c / det, a / det]]
        }
        _ => Vec::new(),
    };
    let mut stress = *trial;
    let mut tangent = *d;
    for (row, push) in inverse.iter().zip(&pushes) {
        for ((weight, face), normal) in row.iter().zip(faces).zip(&normals) {
            let excess = weight * (dot(&face.normal, trial) - limit);
            for i in 0..3 {
                stress[i] -= push[i] * excess;
                for j in 0..3 {
                    tangent[i][j] -= push[i] * weight * normal[j];
                }
            }
        }
    }
    PrincipalResponse { stress, tangent }
}

impl SolidLaw for MohrCoulomb {
    fn kind(&self) -> &'static str {
        "solid.mohr_coulomb"
    }
    fn elastic(&self) -> &Tangent {
        self.base.stiffness()
    }
    fn state_len(&self) -> usize {
        STATE_LEN
    }
    fn respond(
        &self,
        strain: &Voigt,
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<LawResponse> {
        self.base
            .respond(strain, committed, trial, |s| self.plastic(s))
    }
    /// With associated flow: see [`Strength::associated`].
    fn with_strength_divided_by(&self, factor: Real) -> EResult<Option<Arc<dyn SolidLaw>>> {
        let strength = self.strength.divided_by(factor)?.associated()?;
        Ok(Some(Arc::new(Self::new(self.e, self.nu, strength)?)))
    }
}
