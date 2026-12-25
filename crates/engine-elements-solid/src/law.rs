//! Contract of the stress–strain laws, and the material of an element.
use crate::voigt::{inverse, times, Tangent, Voigt};
use crate::{finite, invalid, Domain};
use engine_core::math;
use engine_core::{ContractId, EResult, Real};
use std::sync::Arc;

/// Answer of a law at one point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LawResponse {
    /// Effective stress, Pa, tension positive.
    pub stress: Voigt,
    /// Derivative of the stress with respect to the total strain, consistent with the
    /// integration of the law. Nonsymmetric if the plastic flow is not associated.
    pub tangent: Tangent,
    /// Accumulated size of the plastic strain, `Σ √(2/3 Δεp:Δεp)`; zero while elastic.
    pub plastic_strain: Real,
}

/// Pure, thread-safe law of a solid, `solid_law/1`: the counterpart of
/// `engine_contracts::UniaxialLaw` for six components.
///
/// It takes the TOTAL strain and the COMMITTED history, writes the trial history, and never
/// changes the committed one: whoever calls decides when a trial is accepted. The same law
/// serves plane strain, axisymmetric, plane stress, and solid elements.
pub trait SolidLaw: Send + Sync + std::fmt::Debug {
    /// Stable name of the law.
    fn kind(&self) -> &'static str;
    /// Identity of this contract.
    fn contract(&self) -> ContractId {
        ContractId::new("solid_law", 1, 0)
    }
    /// Stiffness without plastic strain, Pa: symmetric and positive definite.
    fn elastic(&self) -> &Tangent;
    /// Exact length of the history of one point; none by default.
    fn state_len(&self) -> usize {
        0
    }
    /// History before any load, of length [`Self::state_len`].
    fn initial_state(&self) -> Vec<Real> {
        vec![0.0; self.state_len()]
    }
    /// Stress and tangent for a total strain. `trial` has the length of `committed`.
    /// ENG-E-0008 for a non-finite result.
    fn respond(
        &self,
        strain: &Voigt,
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<LawResponse>;
    /// The same law with its strength divided by `factor`, for strength reduction.
    /// None if the law has no strength.
    fn with_strength_divided_by(&self, _factor: Real) -> EResult<Option<Arc<dyn SolidLaw>>> {
        Ok(None)
    }
}

/// Law, density, and thermal expansion of the elements that share them.
#[derive(Clone, Debug)]
pub struct SolidMaterial {
    /// Stress–strain law.
    pub law: Arc<dyn SolidLaw>,
    /// Mass per volume, kg/m³; zero if weight and inertia do not matter.
    pub density: Real,
    /// Free strain per kelvin, 1/K, as `[xx, yy, zz, xy, yz, zx]`.
    pub expansion: Voigt,
}

impl SolidMaterial {
    /// Material that expands the same in every direction; `expansion` in 1/K.
    pub fn new(law: Arc<dyn SolidLaw>, density: Real, expansion: Real) -> EResult<Self> {
        let material = Self {
            law,
            density,
            expansion: [expansion, expansion, expansion, 0.0, 0.0, 0.0],
        };
        material.check()?;
        Ok(material)
    }
    pub(crate) fn check(&self) -> EResult<()> {
        finite(&[self.density], "Density")?;
        finite(&self.expansion, "Thermal expansion")?;
        if self.density < 0.0 {
            return Err(invalid("Density must be zero or greater."));
        }
        Ok(())
    }
}

/// What an element needs to evaluate a law at its points.
#[derive(Clone, Debug)]
pub(crate) struct PointLaw {
    law: Arc<dyn SolidLaw>,
    plane_stress: bool,
    /// Elastic tangent of the domain: condensed in plane stress.
    pub elastic: Tangent,
    /// Strain that an effective stress causes elastically.
    compliance: Tangent,
    pub state_len: usize,
}

impl PointLaw {
    pub fn new(law: &Arc<dyn SolidLaw>, domain: Domain) -> EResult<Self> {
        let d = law.elastic();
        finite(d.as_flattened(), "Elastic stiffness")?;
        let compliance = inverse(d).ok_or_else(|| {
            invalid("The elastic stiffness of the material is not positive definite: check its moduli and Poisson ratios.")
        })?;
        if domain.dim() == 2 {
            // Out-of-plane shear must not couple with the plane.
            let scale = d
                .as_flattened()
                .iter()
                .fold(0.0, |m: Real, v| m.max(v.abs()));
            let coupled = (0..4).any(|i| (4..6).any(|j| d[i][j].abs() > 1e-9 * scale));
            if coupled {
                return Err(invalid(
                    "In two dimensions one of the axes of an orthotropic material must be Z.",
                ));
            }
        }
        let plane_stress = matches!(domain, Domain::PlaneStress { .. });
        Ok(Self {
            law: law.clone(),
            plane_stress,
            elastic: if plane_stress { condensed(d) } else { *d },
            compliance,
            state_len: law.state_len(),
        })
    }
    pub fn initial_state(&self) -> Vec<Real> {
        self.law.initial_state()
    }
    /// The same with the strength divided by a factor; None if the law has none.
    pub fn weakened(&self, factor: Real) -> EResult<Option<Self>> {
        Ok(self.law.with_strength_divided_by(factor)?.map(|law| Self {
            law,
            ..self.clone()
        }))
    }
    /// Elastic strain of an effective stress.
    pub fn elastic_strain(&self, stress: &Voigt) -> Voigt {
        times(&self.compliance, stress)
    }
    /// Evaluates the law. In plane stress `strain[2]` is replaced by the one that leaves
    /// σzz = 0.
    pub fn respond(
        &self,
        strain: &mut Voigt,
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<LawResponse> {
        if !self.plane_stress {
            return self.law.respond(strain, committed, trial);
        }
        let d = self.law.elastic();
        // σzz never decreases as εzz grows: Newton, kept inside the bracket found so far.
        strain[2] = -(d[2][0] * strain[0] + d[2][1] * strain[1] + d[2][3] * strain[3]) / d[2][2];
        let (mut low, mut high) = (Real::NEG_INFINITY, Real::INFINITY);
        for _ in 0..200 {
            let response = self.law.respond(strain, committed, trial)?;
            let zz = response.stress[2];
            let size = response
                .stress
                .iter()
                .fold(0.0, |m: Real, s| m.max(s.abs()));
            let resolution = 1e-15 * d[2][2] * strain.iter().fold(0.0, |m: Real, e| m.max(e.abs()));
            if zz.abs() <= (1e-13 * size).max(4.0 * resolution) {
                let mut stress = response.stress;
                stress[2] = 0.0;
                return Ok(LawResponse {
                    stress,
                    tangent: condensed(&response.tangent),
                    ..response
                });
            }
            if zz > 0.0 {
                high = strain[2];
            } else {
                low = strain[2];
            }
            let slope = response.tangent[2][2].max(1e-3 * d[2][2]);
            let newton = strain[2] - zz / slope;
            strain[2] = if newton > low && newton < high {
                newton
            } else {
                0.5 * (low + high)
            };
        }
        Err(engine_core::EngineError::new(
            "ENG-E-0007",
            "Plane stress: no thickness strain gives zero stress across the thickness.",
        ))
    }
}

/// Tangent of the other components when σzz stays zero.
fn condensed(d: &Tangent) -> Tangent {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            if i == 2 || j == 2 {
                0.0
            } else {
                d[i][j] - d[i][2] * d[2][j] / d[2][2]
            }
        })
    })
}

/// Unit vectors of a right-handed frame from its x axis and a vector in its x-y plane.
pub(crate) fn frame(x: [Real; 3], in_plane: [Real; 3]) -> EResult<[[Real; 3]; 3]> {
    finite(&x, "Material axis")?;
    finite(&in_plane, "Material axis")?;
    let cross = |a: [Real; 3], b: [Real; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let unit = |v: [Real; 3]| -> Option<[Real; 3]> {
        let size = math::hypot(math::hypot(v[0], v[1]), v[2]);
        (size > 0.0).then(|| v.map(|c| c / size))
    };
    let axes = unit(x).and_then(|x| {
        let z = cross(x, unit(in_plane)?);
        // Below this the two vectors are parallel for practical purposes.
        if math::hypot(math::hypot(z[0], z[1]), z[2]) < 1e-6 {
            return None;
        }
        let z = unit(z)?;
        Some([x, cross(z, x), z])
    });
    axes.ok_or_else(|| invalid("Material axes: give two directions that are not zero or parallel."))
}
