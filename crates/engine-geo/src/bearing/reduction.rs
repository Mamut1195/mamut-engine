//! Factors that multiply the three terms of a capacity already computed.
use super::{finite, invalid, Capacity, PerTerm};
use engine_core::{EResult, Real};

/// Factors for the three terms of a [`Capacity`], from an effect outside the methods.
///
/// Built by [`SeismicCoefficients`](super::SeismicCoefficients) and
/// [`Stiffness`](super::Stiffness); applied by [`Capacity::reduced`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reduction {
    /// One factor for each term.
    pub terms: PerTerm,
    /// The factors already include the inclination of the load, so they only multiply a
    /// capacity computed without horizontal load.
    pub includes_load_inclination: bool,
}

/// Capacity after one or more [`Reduction`]s, Pa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReducedCapacity {
    /// Ultimate pressure: the sum of the three terms.
    pub ultimate: Real,
    /// Cohesion term.
    pub cohesion_term: Real,
    /// Overburden term.
    pub overburden_term: Real,
    /// Weight term.
    pub weight_term: Real,
}

impl Capacity {
    /// Multiplies each term by its factor in every reduction. A term that is already
    /// negative works against the footing, so no factor below 1 makes it smaller.
    ///
    /// Errors: `ENG-E-0008` for a non-finite factor or result; `ENG-E-0010` for a negative
    /// factor, for a negative total, and for a reduction that already includes the load
    /// inclination when this capacity has inclination factors too.
    pub fn reduced(&self, reductions: &[Reduction]) -> EResult<ReducedCapacity> {
        let mut terms = [self.cohesion_term, self.overburden_term, self.weight_term];
        for r in reductions {
            if r.includes_load_inclination && self.factors.inclination != PerTerm::ONE {
                return Err(invalid(
                    "the reduction already includes the inclination of the load; compute the \
                     capacity without horizontal load, or use soil_inertia",
                ));
            }
            let factors = [r.terms.cohesion, r.terms.overburden, r.terms.weight];
            for (term, factor) in terms.iter_mut().zip(factors) {
                finite(factor)?;
                if factor < 0.0 {
                    return Err(invalid("a reduction factor must be nonnegative"));
                }
                *term *= if *term < 0.0 { factor.max(1.0) } else { factor };
            }
        }
        let [cohesion_term, overburden_term, weight_term] = terms;
        let ultimate = finite(cohesion_term + overburden_term + weight_term)?;
        if ultimate < 0.0 {
            return Err(invalid(
                "the reduced ultimate pressure is negative; the case is outside the method",
            ));
        }
        Ok(ReducedCapacity {
            ultimate,
            cohesion_term,
            overburden_term,
            weight_term,
        })
    }
}
