//! Hansen's general formula, with one set of factors for each side (Hansen 1970, §§ 6-11).
use super::{
    area, assemble, check, check_sliding, depth_ratio, invalid, not_covered, Capacity, Case,
    Factors, Hansen, Method, PerTerm,
};
use super::{cohesion_from_overburden, finite, prandtl};
use engine_core::math;
use engine_core::{EResult, Real};

/// Hansen with the horizontal load in any direction: two sets of factors, the lower governs.
///
/// The component `H_B` along `B'` may push the ground out past the long sides, and `H_L`
/// along `L'` past the short sides. Each has its own factors, as in Hansen 1970, eqs 34-37:
///
/// - **Set B** is [`Hansen`] with `H_B` alone.
/// - **Set L** takes the inclination factors of [`Hansen`] with `H_L`, the depth ratio
///   `D/L` with the full length, and the ratio `ρ = max(B'/L', i·L'/B')` instead of `B'/L'`
///   in the shape factors of the cohesion and overburden terms. Here `i = ζ_qi`, and for
///   `φ = 0` `i = 1 − 2i'_c = √(1 − H_L/(B'L'·c_a))`. The inclination cancels what a long
///   side gains, but never below the shape factor of [`Hansen`].
/// - The cohesion and overburden terms come together from the set where their sum is lower.
/// - The weight term uses the lower of `B'·i_γB` and `L'·i_γL`. Its shape factor is
///   `1 − 0.4B'/(L'·i_γL)`, at least 0.6, when `B'` governs, and 0.6 when `L'` does; both
///   agree where the two products are equal.
///
/// Without load along `L'` this is exactly [`Hansen`], also with a tilted base or a slope.
/// With it, the base and the ground must be level. The base must not slide under the
/// resultant of both components.
///
/// ```
/// use engine_geo::bearing::*;
/// let mut case = Case {
///     footing: Footing {
///         width: 2.0, length: 3.0, full_width: 2.0, depth: 1.0,
///         base_tilt: 0.0, ground_slope: 0.0,
///     },
///     soil: Soil {
///         cohesion: 0.0, friction_angle: 0.55, unit_weight: 18e3,
///         overburden: 18e3, base_adhesion: 0.0,
///     },
///     load: Load { vertical: 900e3, along_width: 60e3, along_length: 0.0 },
/// };
/// let method = HansenGeneral { full_length: 3.0 };
/// assert_eq!(method.capacity(&case)?, Hansen.capacity(&case)?);
/// case.load.along_length = 250e3;
/// assert_eq!(method.governing(&case)?.strength_side, Side::Length);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HansenGeneral {
    /// Full length `L` of the base, m, at least `L'`; used only in the depth ratio `D/L`.
    pub full_length: Real,
}

/// Side of the footing whose set of factors governs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Set B: the load along `B'`, with failure past the long sides.
    Width,
    /// Set L: the load along `L'`, with failure past the short sides.
    Length,
}

/// Capacity by [`HansenGeneral`] and the sets it came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GoverningCapacity {
    /// Capacity, with the factors that were used. When `weight_side` is [`Side::Length`]
    /// the weight term is `½·γ'·L'·N_γ·ζ_γ`.
    pub capacity: Capacity,
    /// Set of the cohesion and overburden terms.
    pub strength_side: Side,
    /// Set of the weight term.
    pub weight_side: Side,
}

impl HansenGeneral {
    /// Capacity of `case` and which side governs each part. Same errors as
    /// [`Method::capacity`].
    pub fn governing(&self, case: &Case) -> EResult<GoverningCapacity> {
        check(case)?;
        finite(self.full_length)?;
        let (f, l) = (&case.footing, &case.load);
        if self.full_length < f.length {
            return Err(invalid(
                "the full length L must be at least the effective length L'",
            ));
        }
        let mut across = *case;
        across.load.along_length = 0.0;
        if l.along_length == 0.0 {
            return Ok(GoverningCapacity {
                capacity: Hansen.capacity(case)?,
                strength_side: Side::Width,
                weight_side: Side::Width,
            });
        }
        if f.base_tilt != 0.0 || f.ground_slope != 0.0 {
            return Err(not_covered(
                "HansenGeneral",
                "a tilted base or sloping ground with a horizontal load along the length L'",
                "Vesic",
            ));
        }
        check_sliding(case, "HansenGeneral")?;
        let set_b = Hansen.capacity(&across)?;
        let set_l = self.length_set(case, set_b.factors.bearing);

        let (reach_b, reach_l) = (
            f.width * set_b.factors.inclination.weight,
            f.length * set_l.inclination.weight,
        );
        let weight_side = if reach_b <= reach_l {
            Side::Width
        } else {
            Side::Length
        };
        let set_l_capacity = assemble(case, set_l, set_b.combination)?;
        let strength = |c: &Capacity| c.cohesion_term + c.overburden_term;
        let strength_side = if strength(&set_b) <= strength(&set_l_capacity) {
            Side::Width
        } else {
            Side::Length
        };

        let mut factors = match strength_side {
            Side::Width => set_b.factors,
            Side::Length => set_l,
        };
        // `assemble` takes the length of the weight term from the width of the footing.
        let mut governing = *case;
        if case.soil.friction_angle > 0.0 {
            (factors.inclination.weight, factors.shape.weight) = match weight_side {
                Side::Width => (
                    set_b.factors.inclination.weight,
                    (1.0 - 0.4 * f.width / reach_l).max(0.6),
                ),
                Side::Length => (set_l.inclination.weight, 0.6),
            };
            if weight_side == Side::Length {
                governing.footing.width = f.length;
            }
        }
        Ok(GoverningCapacity {
            capacity: assemble(&governing, factors, set_b.combination)?,
            strength_side,
            weight_side,
        })
    }

    /// Factors for failure past the short sides, on level ground with a level base; the
    /// shape factor of the weight term depends on both sets and is left at 1.
    fn length_set(&self, case: &Case, bearing: PerTerm) -> Factors {
        let (f, s) = (&case.footing, &case.soil);
        let phi = s.friction_angle;
        let load = case.load.along_length.abs();
        let ratio = f.width / f.length;
        let mut along = *case;
        along.footing.full_width = self.full_length;
        let k = depth_ratio(&along);
        let only_cohesion = |cohesion| PerTerm {
            cohesion,
            ..PerTerm::ONE
        };
        if phi == 0.0 {
            let root = math::sqrt(1.0 - load / (area(case) * s.base_adhesion));
            return Factors {
                shape: only_cohesion(1.0 + 0.2 * ratio.max(root / ratio)),
                depth: only_cohesion(1.0 + 0.4 * k),
                inclination: only_cohesion(0.5 + 0.5 * root),
                ..Factors::level(bearing)
            };
        }
        let (nc, nq) = prandtl(phi);
        let tan_phi = math::tan(phi);
        let (sin_phi, _) = math::sin_cos(phi);
        let chi = load / (case.load.vertical + area(case) * s.base_adhesion / tan_phi);
        let i_q = math::powi(1.0 - 0.5 * chi, 5);
        let shape = ratio.max(i_q / ratio);
        Factors {
            shape: PerTerm {
                cohesion: 1.0 + nq * shape / nc,
                overburden: 1.0 + shape * tan_phi,
                weight: 1.0,
            },
            depth: PerTerm {
                cohesion: 1.0 + 0.4 * k,
                overburden: 1.0 + 2.0 * tan_phi * (1.0 - sin_phi) * (1.0 - sin_phi) * k,
                weight: 1.0,
            },
            inclination: PerTerm {
                cohesion: cohesion_from_overburden(i_q, nq),
                overburden: i_q,
                weight: math::powi(1.0 - 0.7 * chi, 5),
            },
            ..Factors::level(bearing)
        }
    }
}

impl Method for HansenGeneral {
    fn name(&self) -> &'static str {
        "HansenGeneral"
    }

    fn capacity(&self, case: &Case) -> EResult<Capacity> {
        Ok(self.governing(case)?.capacity)
    }
}
