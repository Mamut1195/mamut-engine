//! Local and punching shear in compressible ground: Vesic's rigidity index and Terzaghi's
//! reduced strength.
use super::{
    check, check_friction, cohesion_from_overburden, finite, invalid, prandtl_nq_minus_one, Case,
    PerTerm, Reduction, Soil,
};
use engine_core::math;
use engine_core::{EResult, Real};

/// Stiffness of the ground below the base, for Vesic's compressibility factors.
///
/// ```
/// use engine_geo::bearing::*;
/// let case = Case {
///     footing: Footing {
///         width: 2.0, length: 2.0, full_width: 2.0, depth: 0.0,
///         base_tilt: 0.0, ground_slope: 0.0,
///     },
///     soil: Soil {
///         cohesion: 20e3, friction_angle: 0.0, unit_weight: 17e3,
///         overburden: 0.0, base_adhesion: 0.0,
///     },
///     load: Load { vertical: 100e3, along_width: 0.0, along_length: 0.0 },
/// };
/// let soft = Stiffness { shear_modulus: 100e3, volumetric_strain: 0.0 }.rigidity(&case)?;
/// assert!((soft.index - 5.0).abs() < 1e-12 && soft.index < soft.critical);
/// let q = Vesic.capacity(&case)?;
/// assert!(q.reduced(&[soft.reduction])?.ultimate < q.ultimate);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stiffness {
    /// Shear modulus `G`, Pa, at a depth of about `B/2` below the base.
    pub shear_modulus: Real,
    /// Volumetric strain `ε_v` in the plastic zone, nonnegative; zero for undrained loading
    /// or dense soil.
    pub volumetric_strain: Real,
}

/// Rigidity indices and the reduction they give.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rigidity {
    /// Rigidity index `I_r = G/(c + σ'·tanφ)`, with `σ'` at `B'/2` below the base.
    pub index: Real,
    /// Reduced index `I_rr = I_r/(1 + ε_v·I_r)`.
    pub reduced: Real,
    /// Critical index `½·e^{(3.30 − 0.45B'/L')·cot(45° − φ/2)}`. From it up, the ground
    /// fails in general shear and every factor is 1.
    pub critical: Real,
    /// Compressibility factors.
    pub reduction: Reduction,
}

impl Stiffness {
    /// Vesic's (1973) rigidity indices and compressibility factors for `case`.
    ///
    /// Below the critical index, with `φ > 0`:
    /// `ζ_q = ζ_γ = e^{(−4.4 + 0.6B'/L')·tanφ + 3.07·sinφ·log₁₀(2I_rr)/(1 + sinφ)}` and
    /// `ζ_c = ζ_q − (1 − ζ_q)/(N_q − 1)`. With `φ = 0`, `ζ_q = ζ_γ = 1` and
    /// `ζ_c = 0.32 + 0.12B'/L' + 0.60·log₁₀(I_rr)`, at most 1. Do not also reduce the
    /// strength with [`Soil::local_shear`]: both stand for the same effect.
    ///
    /// Errors: `ENG-E-0008` for non-finite data; `ENG-E-0010` for an invalid `case`,
    /// `G ≤ 0`, `ε_v < 0`, a soil without strength, or an index so low that `ζ_c < 0`.
    pub fn rigidity(&self, case: &Case) -> EResult<Rigidity> {
        check(case)?;
        finite(self.shear_modulus)?;
        finite(self.volumetric_strain)?;
        if self.shear_modulus <= 0.0 {
            return Err(invalid("the shear modulus must be positive (Pa)"));
        }
        if self.volumetric_strain < 0.0 {
            return Err(invalid("the volumetric strain must be nonnegative"));
        }
        let (f, s) = (&case.footing, &case.soil);
        let phi = s.friction_angle;
        let tan_phi = math::tan(phi);
        let stress = s.overburden + s.unit_weight * f.width / 2.0;
        let strength = s.cohesion + stress * tan_phi;
        if strength <= 0.0 {
            return Err(invalid(
                "the rigidity index needs a soil with strength at B'/2 below the base",
            ));
        }
        let ratio = f.width / f.length;
        let index = finite(self.shear_modulus / strength)?;
        let reduced = index / (1.0 + self.volumetric_strain * index);
        let (sin_phi, cos_phi) = math::sin_cos(phi);
        // cot(45° − φ/2) = (1 + sinφ)/cosφ.
        let critical = 0.5 * math::exp((3.30 - 0.45 * ratio) * (1.0 + sin_phi) / cos_phi);
        let terms = if reduced >= critical {
            PerTerm::ONE
        } else if phi == 0.0 {
            // For a square, the two published fits cross at 1.002 instead of 1.
            let cohesion = 0.32 + 0.12 * ratio + 0.60 * math::log10(reduced);
            PerTerm {
                cohesion: cohesion.min(1.0),
                ..PerTerm::ONE
            }
        } else {
            let z = math::exp(
                (-4.4 + 0.6 * ratio) * tan_phi
                    + 3.07 * sin_phi * math::log10(2.0 * reduced) / (1.0 + sin_phi),
            );
            PerTerm {
                cohesion: cohesion_from_overburden(z, prandtl_nq_minus_one(phi) + 1.0),
                overburden: z,
                weight: z,
            }
        };
        if terms.cohesion < 0.0 {
            return Err(invalid(
                "the ground is too compressible for Vesic's factors: the cohesion factor is \
                 negative; check the shear modulus",
            ));
        }
        Ok(Rigidity {
            index,
            reduced,
            critical,
            reduction: Reduction {
                terms,
                includes_load_inclination: false,
            },
        })
    }
}

impl Soil {
    /// Terzaghi's (1943) strength for local shear: two thirds of the cohesion, of the base
    /// adhesion and of `tanφ`. The unit weight and the overburden stay. Use the result in
    /// place of this soil in any method.
    ///
    /// Errors: `ENG-E-0008` for non-finite data; `ENG-E-0010` for a negative cohesion or
    /// adhesion, or a friction angle outside `[0, MAX_FRICTION_ANGLE]`.
    pub fn local_shear(&self) -> EResult<Soil> {
        for v in [self.cohesion, self.friction_angle, self.base_adhesion] {
            finite(v)?;
        }
        if self.cohesion < 0.0 || self.base_adhesion < 0.0 {
            return Err(invalid(
                "the cohesion and the base adhesion must be nonnegative (Pa)",
            ));
        }
        check_friction(self.friction_angle)?;
        Ok(Soil {
            cohesion: self.cohesion * 2.0 / 3.0,
            base_adhesion: self.base_adhesion * 2.0 / 3.0,
            friction_angle: math::atan(math::tan(self.friction_angle) * 2.0 / 3.0),
            ..*self
        })
    }
}
