//! Ultimate bearing capacity of a shallow footing: Terzaghi, Meyerhof, Hansen and Vesic.
//!
//! Each method is a separate type that implements [`Method`]: the same [`Case`] goes in and
//! the same [`Capacity`] comes out, so they can be swapped, compared, or extended with
//! another type. They are never mixed: each uses its own `Nγ` and its own correction
//! factors, as tabulated in USACE EM 1110-1-1905 (1992), chapter 4, Tables 4-1 to 4-6.
//! Formulas, sources and the corrections made to that manual are in
//! `provenance/ENG-GEO-008.md`.
//!
//! All three terms of the general equation (EM 1110-1-1905, Eq 4-1) are returned:
//!
//! `q_u = c·N_c·ζ_c + ½·γ'·B'·N_γ·ζ_γ + σ'_D·N_q·ζ_q`
//!
//! where each `ζ` is the product of the shape, depth, inclination, base-tilt and
//! ground-slope factors. In the undrained case `φ = 0`, Hansen and Vesic add the
//! cohesion corrections instead (Hansen 1970, eq 7): `c·N_c·(1 + Σ(ζ − 1))`; see
//! [`Combination`].
//!
//! Around the four methods (`provenance/ENG-GEO-012.md`):
//!
//! - [`HansenGeneral`] is Hansen with a horizontal load along `L'` or along both sides;
//! - [`TwoLayers`] gives the capacity of a strong layer over a weak one, or the reverse;
//! - [`SeismicCoefficients`], and [`Stiffness`] for local shear, give a [`Reduction`] that
//!   [`Capacity::reduced`] applies to the result of a method; [`Soil::local_shear`] reduces the
//!   strength instead.
//!
//! # Units and conventions
//!
//! Unprefixed SI, unlike the kPa of the stress profile in this crate: lengths in m,
//! forces in N, stresses in Pa, unit weights in N/m³, angles in rad. Compression and
//! bearing pressure are positive.
//!
//! - `B'` and `L'` are the effective sides after the caller has reduced them for the
//!   eccentricity; `B' ≤ L'`. The full width `B` enters only the depth ratio `D/B`.
//! - The overburden `σ'_D` and the unit weight `γ'` below the base are effective values given
//!   by the caller; [`weight_unit_weight`] gives `γ'` for a water table below the base.
//! - The vertical load `Q > 0` acts normal to the base. Horizontal components act along
//!   `B'` and along `L'`; either sign. Base tilt `δ ≥ 0` rises toward `+B`; ground slope
//!   `β ≥ 0` falls away from the footing. Both act in the direction of `B`.
//! - No safety factor is applied. A method rejects, with `ENG-E-0010`, any input it does not
//!   cover, and the message names the methods here that do. Non-finite input or result
//!   gives `ENG-E-0008`.
//!
//! ```
//! use engine_geo::bearing::*;
//! let case = Case {
//!     footing: Footing {
//!         width: 2.0, length: 2.0, full_width: 2.0, depth: 0.0,
//!         base_tilt: 0.0, ground_slope: 0.0,
//!     },
//!     soil: Soil {
//!         cohesion: 50e3, friction_angle: 0.0, unit_weight: 18e3,
//!         overburden: 0.0, base_adhesion: 50e3,
//!     },
//!     load: Load { vertical: 400e3, along_width: 0.0, along_length: 0.0 },
//! };
//! let methods: [&dyn Method; 4] = [&Terzaghi, &Meyerhof, &Hansen, &Vesic];
//! let q: Vec<f64> = methods.iter().map(|m| m.capacity(&case).map(|r| r.ultimate)).collect::<Result<_, _>>()?;
//! let prandtl = std::f64::consts::PI + 2.0;
//! assert!((q[2] - prandtl * 50e3 * 1.2).abs() < 1e-6); // Hansen: s'c = 0.2 B'/L'
//! assert!(q[0] > q[2]); // Terzaghi: Nc = 1.5π + 1 and ζc = 1.3 for a square
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use engine_core::math;
use engine_core::{EResult, EngineError, Real};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

mod hansen;
mod hansen_general;
mod layered;
mod local_shear;
mod meyerhof;
mod reduction;
mod seismic;
mod terzaghi;
mod vesic;

pub use hansen::Hansen;
pub use hansen_general::{GoverningCapacity, HansenGeneral, Side};
pub use layered::{LayeredCapacity, LowerSoil, Punching, TwoLayers};
pub use local_shear::{Rigidity, Stiffness};
pub use meyerhof::Meyerhof;
pub use reduction::{ReducedCapacity, Reduction};
pub use seismic::SeismicCoefficients;
pub use terzaghi::Terzaghi;
pub use vesic::Vesic;

/// Largest friction angle accepted: the tables of the source end at 50°.
pub const MAX_FRICTION_ANGLE: Real = 50.0 * PI / 180.0;

/// Plan, depth and inclinations of the footing base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footing {
    /// Effective width `B'`, m: the shorter side after the eccentricity reduction.
    pub width: Real,
    /// Effective length `L'`, m; at least `width`.
    pub length: Real,
    /// Full width `B`, m, at least `width`; used only in the depth ratio `D/B`.
    pub full_width: Real,
    /// Depth `D` of the base below the ground surface, m.
    pub depth: Real,
    /// Base tilt `δ`, rad: zero for a level base, positive rising toward `+B`.
    pub base_tilt: Real,
    /// Ground slope `β`, rad: zero for level ground, positive falling away from the footing.
    pub ground_slope: Real,
}

/// Strength and stresses of the ground at the base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Soil {
    /// Cohesion `c`, Pa; the undrained strength when `friction_angle` is zero.
    pub cohesion: Real,
    /// Friction angle `φ`, rad, in `[0, MAX_FRICTION_ANGLE]`.
    pub friction_angle: Real,
    /// Effective unit weight `γ'` below the base, within the failure zone, N/m³.
    pub unit_weight: Real,
    /// Effective vertical stress `σ'_D` at the base level, Pa.
    pub overburden: Real,
    /// Adhesion `c_a` between base and ground, Pa, in `[0, cohesion]`; Hansen and Vesic use it.
    pub base_adhesion: Real,
}

/// Resultant load on the base, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Load {
    /// Component `Q` normal to the base, positive downward.
    pub vertical: Real,
    /// Horizontal component along `B'`, either sign.
    pub along_width: Real,
    /// Horizontal component along `L'`, either sign.
    pub along_length: Real,
}

/// Everything a method needs; the same for all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Case {
    /// Geometry of the footing.
    pub footing: Footing,
    /// Ground below and beside the footing.
    pub soil: Soil,
    /// Load on the base.
    pub load: Load,
}

/// One value for each term of the equation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerTerm {
    /// Cohesion term.
    pub cohesion: Real,
    /// Overburden (surcharge) term.
    pub overburden: Real,
    /// Weight term.
    pub weight: Real,
}

impl PerTerm {
    const ONE: Self = Self::same(1.0);

    const fn same(value: Real) -> Self {
        Self {
            cohesion: value,
            overburden: value,
            weight: value,
        }
    }
}

/// Every factor used, so the result can be checked by hand; a factor not used is 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Factors {
    /// Bearing capacity factors `N_c`, `N_q`, `N_γ`.
    pub bearing: PerTerm,
    /// Shape factors `ζ_s`.
    pub shape: PerTerm,
    /// Depth factors `ζ_d`.
    pub depth: PerTerm,
    /// Load inclination factors `ζ_i`.
    pub inclination: PerTerm,
    /// Base tilt factors `ζ_δ`.
    pub base: PerTerm,
    /// Ground slope factors `ζ_β`.
    pub ground: PerTerm,
}

impl Factors {
    fn level(bearing: PerTerm) -> Self {
        Self {
            bearing,
            shape: PerTerm::ONE,
            depth: PerTerm::ONE,
            inclination: PerTerm::ONE,
            base: PerTerm::ONE,
            ground: PerTerm::ONE,
        }
    }
}

/// How the cohesion corrections combine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combination {
    /// Every term is `N` times the product of its five factors.
    Product,
    /// Undrained Hansen and Vesic: the cohesion term is `c·N_c·(1 + Σ(ζ − 1))`
    /// over its five factors; the other two terms are still products.
    Sum,
}

/// Ultimate bearing pressure and its parts, Pa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capacity {
    /// Ultimate pressure `q_u` on the effective area `B'·L'`: the sum of the three terms.
    pub ultimate: Real,
    /// Cohesion term.
    pub cohesion_term: Real,
    /// Overburden term `σ'_D·N_q·ζ_q`.
    pub overburden_term: Real,
    /// Weight term `½·γ'·B'·N_γ·ζ_γ`.
    pub weight_term: Real,
    /// Factors behind the three terms.
    pub factors: Factors,
    /// How the cohesion corrections were combined.
    pub combination: Combination,
}

/// A bearing capacity method: same input, same output.
pub trait Method {
    /// Name of the method, as used in error messages.
    fn name(&self) -> &'static str;

    /// Ultimate bearing capacity of `case`.
    ///
    /// Errors: `ENG-E-0008` for non-finite input or result; `ENG-E-0010` for invalid data or
    /// for an input the method does not cover, naming the methods that do.
    fn capacity(&self, case: &Case) -> EResult<Capacity>;
}

/// Unit weight for the weight term when the water table lies `water_depth_below_base` (m)
/// below the base, after EM 1110-1-1905 §1-4d and Eq 1-6.
///
/// The failure zone reaches `H = width·tan(45° + φ/2)` below the base, as in the manual's
/// worked examples. At or below `H` the water has no effect and `soil_unit_weight` is used;
/// above it, `γ − γ_w + (d_w/H)·γ_w`; at or above the base (`d_w ≤ 0`), the submerged
/// `γ − γ_w`. The rule is continuous. As in the manual, the soil weighs the same above and
/// below the water. The width is the caller's choice; the manual uses the full width.
/// Units: N/m³ and m; `friction_angle` in rad.
///
/// Errors: `ENG-E-0008` for non-finite input; `ENG-E-0010` for `width ≤ 0`, `water_unit_weight
/// ≤ 0`, `soil_unit_weight < water_unit_weight`, or a friction angle outside
/// `[0, MAX_FRICTION_ANGLE]`.
pub fn weight_unit_weight(
    soil_unit_weight: Real,
    water_unit_weight: Real,
    width: Real,
    friction_angle: Real,
    water_depth_below_base: Real,
) -> EResult<Real> {
    for v in [
        soil_unit_weight,
        water_unit_weight,
        width,
        friction_angle,
        water_depth_below_base,
    ] {
        finite(v)?;
    }
    if width <= 0.0 {
        return Err(invalid("the width must be positive (m)"));
    }
    if water_unit_weight <= 0.0 {
        return Err(invalid("the unit weight of water must be positive (N/m³)"));
    }
    if soil_unit_weight < water_unit_weight {
        return Err(invalid(
            "the soil unit weight must be at least that of water (N/m³)",
        ));
    }
    check_friction(friction_angle)?;
    let failure_depth = width * math::tan(FRAC_PI_4 + friction_angle / 2.0);
    let submerged = soil_unit_weight - water_unit_weight;
    Ok(if water_depth_below_base >= failure_depth {
        soil_unit_weight
    } else if water_depth_below_base <= 0.0 {
        submerged
    } else {
        submerged + water_depth_below_base / failure_depth * water_unit_weight
    })
}

fn finite(v: Real) -> EResult<Real> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            "Bearing capacity: non-finite input or result.",
        ))
    }
}

fn invalid(what: &str) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Bearing capacity: {what}."))
}

/// Error for an input outside a method, naming the methods that cover it.
fn not_covered(method: &str, what: &str, others: &str) -> EngineError {
    EngineError::new(
        "ENG-E-0010",
        format!("Bearing capacity: {method} does not cover {what}; use {others}."),
    )
}

fn check_friction(phi: Real) -> EResult<()> {
    if !(0.0..=MAX_FRICTION_ANGLE).contains(&phi) {
        return Err(invalid(
            "the friction angle must lie in [0, 50°] (rad), the range of the source tables",
        ));
    }
    Ok(())
}

/// Checks that apply to every method.
fn check(case: &Case) -> EResult<()> {
    let Case {
        footing: f,
        soil: s,
        load: l,
    } = case;
    for v in [
        f.width,
        f.length,
        f.full_width,
        f.depth,
        f.base_tilt,
        f.ground_slope,
        s.cohesion,
        s.friction_angle,
        s.unit_weight,
        s.overburden,
        s.base_adhesion,
        l.vertical,
        l.along_width,
        l.along_length,
    ] {
        finite(v)?;
    }
    if f.width <= 0.0 {
        return Err(invalid("the effective width B' must be positive (m)"));
    }
    if f.length < f.width {
        return Err(invalid(
            "the effective length L' must be at least B'; swap them so that B' is the shorter side",
        ));
    }
    if f.full_width < f.width {
        return Err(invalid(
            "the full width B must be at least the effective width B'",
        ));
    }
    if f.depth < 0.0 {
        return Err(invalid("the depth D must be nonnegative (m)"));
    }
    if f.base_tilt < 0.0 || f.ground_slope < 0.0 || f.base_tilt + f.ground_slope > FRAC_PI_2 {
        return Err(invalid(
            "base tilt and ground slope must be nonnegative and add up to at most 90° (rad)",
        ));
    }
    if s.cohesion < 0.0 {
        return Err(invalid("the cohesion must be nonnegative (Pa)"));
    }
    check_friction(s.friction_angle)?;
    if s.unit_weight < 0.0 {
        return Err(invalid("the unit weight must be nonnegative (N/m³)"));
    }
    if s.overburden < 0.0 {
        return Err(invalid("the overburden pressure must be nonnegative (Pa)"));
    }
    if s.base_adhesion < 0.0 || s.base_adhesion > s.cohesion {
        return Err(invalid(
            "the base adhesion must lie between zero and the cohesion (Pa)",
        ));
    }
    if l.vertical <= 0.0 {
        return Err(invalid("the vertical load must be positive (N)"));
    }
    Ok(())
}

/// Hansen and Vesic: the slope must be flatter than the friction angle when `φ > 0`.
fn check_slope(case: &Case) -> EResult<()> {
    let (beta, phi) = (case.footing.ground_slope, case.soil.friction_angle);
    if phi > 0.0 && beta >= phi {
        return Err(invalid(
            "the ground slope must be smaller than the friction angle when φ > 0",
        ));
    }
    Ok(())
}

/// Hansen and Vesic: the base must not slide, `T ≤ Q·tanφ + B'L'·c_a`.
fn check_sliding(case: &Case, method: &str) -> EResult<()> {
    let resistance = case.load.vertical * math::tan(case.soil.friction_angle)
        + area(case) * case.soil.base_adhesion;
    if horizontal(case) > resistance {
        return Err(invalid(&format!(
            "with {method} the horizontal load must not exceed Q·tanφ + B'L'·c_a, \
             or the base slides instead of bearing"
        )));
    }
    Ok(())
}

fn area(case: &Case) -> Real {
    case.footing.width * case.footing.length
}

/// Magnitude of the horizontal load, N.
fn horizontal(case: &Case) -> Real {
    math::hypot(case.load.along_width, case.load.along_length)
}

/// `N_q − 1` for Prandtl's `N_q = e^{π tanφ} tan²(45° + φ/2)`, without cancellation near
/// `φ = 0`: `tan²(45° + φ/2) = (1 + sinφ)/(1 − sinφ)`.
pub(crate) fn prandtl_nq_minus_one(phi: Real) -> Real {
    let (s, _) = math::sin_cos(phi);
    let e = math::exp_m1(PI * math::tan(phi));
    (e * (1.0 + s) + 2.0 * s) / (1.0 - s)
}

/// Prandtl's `(N_c, N_q)`; `φ = 0` gives exactly `(π + 2, 1)`.
fn prandtl(phi: Real) -> (Real, Real) {
    if phi == 0.0 {
        return (PI + 2.0, 1.0);
    }
    let nq1 = prandtl_nq_minus_one(phi);
    (nq1 / math::tan(phi), nq1 + 1.0)
}

/// Depth ratio `k`: `D/B` up to 1, then `atan(D/B)` (Hansen 1970, eqs 28-31).
fn depth_ratio(case: &Case) -> Real {
    let r = case.footing.depth / case.footing.full_width;
    if r <= 1.0 {
        r
    } else {
        math::atan(r)
    }
}

/// Factor of the cohesion term from that of the overburden term, by the corresponding
/// states (Caquot): `ζ_c = ζ_q − (1 − ζ_q)/(N_q − 1)`, with `N_q − 1 = N_c·tanφ`.
fn cohesion_from_overburden(zq: Real, nq: Real) -> Real {
    zq - (1.0 - zq) / (nq - 1.0)
}

/// Assembles the three terms and checks the result.
fn assemble(case: &Case, factors: Factors, combination: Combination) -> EResult<Capacity> {
    let f = &factors;
    let all = [f.shape, f.depth, f.inclination, f.base, f.ground];
    let product = |pick: fn(&PerTerm) -> Real| all.iter().map(pick).product::<Real>();
    let zc = match combination {
        Combination::Product => product(|t| t.cohesion),
        Combination::Sum => 1.0 + all.iter().map(|t| t.cohesion - 1.0).sum::<Real>(),
    };
    let s = &case.soil;
    let cohesion_term = s.cohesion * f.bearing.cohesion * zc;
    let overburden_term = s.overburden * f.bearing.overburden * product(|t| t.overburden);
    let weight_term =
        0.5 * s.unit_weight * case.footing.width * f.bearing.weight * product(|t| t.weight);
    let ultimate = cohesion_term + overburden_term + weight_term;
    for v in [ultimate, cohesion_term, overburden_term, weight_term] {
        finite(v)?;
    }
    if ultimate < 0.0 {
        return Err(invalid(
            "the factors give a negative ultimate pressure; the case is outside the method",
        ));
    }
    Ok(Capacity {
        ultimate,
        cohesion_term,
        overburden_term,
        weight_term,
        factors,
        combination,
    })
}
