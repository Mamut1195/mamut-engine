//! Strength of members and of slender walls from a curve that the caller gives.
//!
//! Every code compares the load that yields a part with the one that buckles it, and reads a
//! reduction from its curve. Which curve, which limits, and which factors change from one to
//! another, and here they are data.
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Reduction as a function of the slenderness `λ = √(yield/critical)`.
#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    /// Bar with an initial bow that fails when its worst fiber yields (Ayrton and Perry):
    /// `χ = 1/(φ + √(φ² − βλ²))` with `φ = (1 + α(λ − λ₀) + βλ²)/2`, at most 1 and `1/λ²`.
    Perry {
        /// Imperfection α.
        imperfection: Real,
        /// Slenderness λ₀ up to which there is no reduction.
        plateau: Real,
        /// Weight β of the slenderness; 1 in the theory of a bar.
        weight: Real,
    },
    /// `base^(λ²)` up to a limit, and `elastic/λ²` beyond.
    Exponential {
        /// Base, between 0 and 1.
        base: Real,
        /// Slenderness where buckling becomes elastic.
        limit: Real,
        /// Share of the elastic load that is left there.
        elastic: Real,
    },
    /// Strength after buckling of a wall, `(first − second/λ)/λ`, and 1 below where it
    /// reaches it (Winter; with 1 and 0, von Kármán).
    Winter {
        /// First coefficient.
        first: Real,
        /// Second coefficient.
        second: Real,
    },
    /// Straight lines through `(λ, χ)`, constant outside them.
    Points(Vec<(Real, Real)>),
}

impl Curve {
    fn check(&self) -> EResult<()> {
        let valid = match self {
            Self::Perry {
                imperfection,
                plateau,
                weight,
            } => {
                imperfection.is_finite()
                    && plateau.is_finite()
                    && weight.is_finite()
                    && *imperfection >= 0.0
                    && *plateau >= 0.0
                    && *weight > 0.0
                    && *weight <= 1.0
            }
            Self::Exponential {
                base,
                limit,
                elastic,
            } => {
                let share = |v: Real| v > 0.0 && v <= 1.0;
                share(*base) && share(*elastic) && *limit > 0.0 && limit.is_finite()
            }
            Self::Winter { first, second } => {
                *first > 0.0 && first.is_finite() && *second >= 0.0 && second.is_finite()
            }
            Self::Points(points) => {
                !points.is_empty()
                    && points.windows(2).all(|w| w[0].0 < w[1].0)
                    && points
                        .iter()
                        .all(|(x, y)| x.is_finite() && *y > 0.0 && *y <= 1.0)
            }
        };
        if valid {
            Ok(())
        } else {
            Err(invalid(
                "Resistance curve: a coefficient is out of range, or its points do not increase in slenderness with reductions above 0 and up to 1.",
            ))
        }
    }

    /// Whether a larger slenderness never has a larger reduction.
    pub(super) fn falls(&self) -> bool {
        match self {
            Self::Perry { .. } | Self::Winter { .. } => true,
            Self::Exponential {
                base,
                limit,
                elastic,
            } => elastic / (limit * limit) <= math::powf(*base, limit * limit),
            Self::Points(points) => points.windows(2).all(|w| w[1].1 <= w[0].1),
        }
    }

    /// Reduction, above 0 and up to 1.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a slenderness or a curve out of range.
    pub fn reduction(&self, slenderness: Real) -> EResult<Real> {
        self.check()?;
        let x = finite(slenderness, "slenderness")?;
        if x < 0.0 {
            return Err(invalid("The slenderness cannot be negative."));
        }
        let square = x * x;
        Ok(match self {
            Self::Perry {
                imperfection,
                plateau,
                weight,
            } => {
                if x <= *plateau {
                    1.0
                } else {
                    let half = (1.0 + imperfection * (x - plateau) + weight * square) / 2.0;
                    let root = math::sqrt((half * half - weight * square).max(0.0));
                    (1.0 / (half + root)).min(1.0).min(1.0 / square)
                }
            }
            Self::Exponential {
                base,
                limit,
                elastic,
            } => {
                if x <= *limit {
                    math::powf(*base, square)
                } else {
                    (elastic / square).min(1.0)
                }
            }
            Self::Winter { first, second } => {
                // Where it reaches 1, or its highest point if it never does.
                let inside = first * first - 4.0 * second;
                let start = if inside >= 0.0 {
                    (first + math::sqrt(inside)) / 2.0
                } else {
                    2.0 * second / first
                };
                let x = x.max(start);
                ((first - second / x) / x).min(1.0)
            }
            Self::Points(points) => match points.iter().position(|p| p.0 >= x) {
                Some(0) => points[0].1,
                Some(i) => {
                    let ((x0, y0), (x1, y1)) = (points[i - 1], points[i]);
                    y0 + (y1 - y0) * (x - x0) / (x1 - x0)
                }
                None => points[points.len() - 1].1,
            },
        })
    }
}

/// Where the safety goes. All three multiply; 1 leaves the value as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Safety {
    /// Yield stress, for codes that reduce the material. It also lowers the slenderness.
    pub yield_stress: Real,
    /// Moduli, and with them the critical load.
    pub stiffness: Real,
    /// Strength of the member, for codes that reduce the result.
    pub strength: Real,
}

impl Safety {
    /// Nominal values.
    pub fn none() -> Self {
        Self {
            yield_stress: 1.0,
            stiffness: 1.0,
            strength: 1.0,
        }
    }

    pub(super) fn checked(self) -> EResult<Self> {
        positive(self.yield_stress, "yield stress factor")?;
        positive(self.stiffness, "stiffness factor")?;
        positive(self.strength, "strength factor")?;
        Ok(self)
    }
}

/// Strength of a member that can buckle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemberStrength {
    /// `√(yield/critical)`, with their factors.
    pub slenderness: Real,
    /// Reduction of the curve.
    pub reduction: Real,
    /// Strength with its factors, in the unit of `yielding`.
    pub strength: Real,
}

/// Strength of a member from the force that yields its section and the one that buckles it.
///
/// It is the same operation for compression, `A·f_y` against [`super::column_buckling`]; for
/// bending, `Z·f_y` against [`super::LateralBuckling`]; and for a web in shear. With slender
/// walls, `yielding` takes the effective area or modulus.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range.
pub fn member_strength(
    yielding: Real,
    critical: Real,
    curve: &Curve,
    safety: Safety,
) -> EResult<MemberStrength> {
    let safety = safety.checked()?;
    let yielding = positive(yielding, "force that yields the section")? * safety.yield_stress;
    let critical = positive(critical, "critical force")? * safety.stiffness;
    let slenderness = math::sqrt(yielding / critical);
    let reduction = curve.reduction(slenderness)?;
    Ok(MemberStrength {
        slenderness,
        reduction,
        strength: safety.strength * reduction * yielding,
    })
}

/// Limits of the slenderness of a wall for what its section reaches in bending.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Compactness {
    /// Up to here it reaches the plastic moment.
    pub plastic: Real,
    /// Up to here it yields before it buckles.
    pub elastic: Real,
    /// Whether the moment falls in a line between both limits. Otherwise it falls at once.
    pub gradual: bool,
}

impl Compactness {
    /// Moment of the section between its plastic and its elastic one. `None` for a slender
    /// wall, which needs an effective section.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or limits out of order.
    pub fn moment(&self, slenderness: Real, plastic: Real, elastic: Real) -> EResult<Option<Real>> {
        finite(slenderness, "wall slenderness")?;
        positive(plastic, "plastic moment (N·m)")?;
        positive(elastic, "elastic moment (N·m)")?;
        if positive(self.plastic, "plastic limit")? >= positive(self.elastic, "elastic limit")? {
            return Err(invalid(
                "The plastic limit of a wall has to be below its elastic limit.",
            ));
        }
        Ok(if slenderness <= self.plastic {
            Some(plastic)
        } else if slenderness > self.elastic {
            None
        } else if self.gradual {
            let share = (slenderness - self.plastic) / (self.elastic - self.plastic);
            Some(plastic + share * (elastic - plastic))
        } else {
            Some(elastic)
        })
    }
}

/// One condition on the ratios of axial force and both moments to their strengths:
/// `Σ coefficient·ratio^exponent ≤ 1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interaction {
    /// Axial ratios `[from, to]` where it applies.
    pub axial: [Real; 2],
    /// Coefficients of the axial force and of the moments about both axes.
    pub coefficients: [Real; 3],
    /// Their exponents.
    pub exponents: [Real; 3],
}

/// Largest sum of the conditions that apply to some ratios, taken as positive.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for values out of range, or when no condition applies.
pub fn interaction(ratios: [Real; 3], conditions: &[Interaction]) -> EResult<Real> {
    for ratio in ratios {
        finite(ratio, "ratio of force to strength")?;
    }
    let ratios = ratios.map(Real::abs);
    let mut largest: Option<Real> = None;
    for condition in conditions {
        for k in 0..3 {
            if finite(condition.coefficients[k], "interaction coefficient")? < 0.0 {
                return Err(invalid(
                    "The coefficients of an interaction are not negative.",
                ));
            }
            positive(condition.exponents[k], "interaction exponent")?;
        }
        if condition.axial.iter().any(|v| v.is_nan()) {
            return Err(invalid(
                "The axial range of an interaction has to be a number.",
            ));
        }
        if ratios[0] < condition.axial[0] || ratios[0] > condition.axial[1] {
            continue;
        }
        let sum = (0..3)
            .map(|k| condition.coefficients[k] * math::powf(ratios[k], condition.exponents[k]))
            .sum();
        largest = Some(largest.map_or(sum, |other| other.max(sum)));
    }
    largest.ok_or_else(|| {
        invalid(format!(
            "No interaction condition covers an axial ratio of {}: extend their ranges.",
            ratios[0]
        ))
    })
}

/// Growth of the moments of a bar in compression, `factor/(1 − N/N_cr)`.
///
/// `factor` turns the diagram into the uniform one that it is worth.
///
/// # Errors
/// `ENG-E-0007` when the compression reaches the critical one, and `ENG-E-0008` or
/// `ENG-E-0010` for values out of range.
pub fn amplification(factor: Real, compression: Real, critical: Real) -> EResult<Real> {
    let ratio = finite(compression, "compression (N)")?.max(0.0)
        / positive(critical, "critical force (N)")?;
    if ratio >= 1.0 {
        return Err(EngineError::new(
            "ENG-E-0007",
            format!("The compression is {ratio:.3} times the one that buckles the bar."),
        ));
    }
    Ok(positive(factor, "moment factor")? / (1.0 - ratio))
}
