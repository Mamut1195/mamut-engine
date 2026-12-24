//! One-dimensional compressibility of a soil under a rise of effective stress.
use super::{finite, invalid, non_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::LN_10;

/// Largest effective stress the soil has carried.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Preconsolidation {
    /// The same stress σ'p at every depth of the layer, Pa.
    Stress(Real),
    /// Overconsolidation ratio σ'p / σ'0, at least 1; 1 is normally consolidated.
    Ratio(Real),
}

/// Compressibility of a layer, from an oedometer test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Compressibility {
    /// Straight lines in void ratio against log₁₀ of effective stress.
    Indices {
        /// Compression index Cc, slope beyond σ'p.
        compression: Real,
        /// Recompression index Cr, slope below σ'p; from 0 to Cc.
        recompression: Real,
        /// Void ratio e0 at the initial effective stress.
        void_ratio: Real,
        /// Preconsolidation stress.
        preconsolidation: Preconsolidation,
    },
    /// Coefficient of volume compressibility mv, 1/Pa: strain over stress increase.
    Volume(Real),
}

/// Checked data of one strain.
enum Law {
    /// mv, 1/Pa.
    Volume(Real),
    Indices {
        compression: Real,
        recompression: Real,
        void_ratio: Real,
        /// σ'p, Pa.
        past: Real,
        /// σ'f, Pa.
        last: Real,
    },
}

impl Compressibility {
    /// Vertical strain when the effective stress rises from `initial` by `increase`, Pa.
    ///
    /// With indices, `ε = [Cr log₁₀(min(σ'f, σ'p) / σ'0) + Cc log₁₀(max(σ'f, σ'p) / σ'p)] / (1 + e0)`
    /// with `σ'f = σ'0 + Δσ`. That is the normally consolidated case when `σ'p = σ'0`, the
    /// overconsolidated case when `σ'f ≤ σ'p`, and both lines when it crosses `σ'p`.
    /// With mv, `ε = mv Δσ`.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for a negative increase
    /// (swelling is not modelled), indices or mv that are not positive, Cr > Cc, a ratio
    /// below 1, a non-positive initial stress with indices, or σ'p below σ'0.
    pub fn strain(&self, initial: Real, increase: Real) -> EResult<Real> {
        match self.law(initial, increase)? {
            Law::Volume(mv) => finite(mv * increase, "strain"),
            Law::Indices {
                compression,
                recompression,
                void_ratio,
                past,
                last,
            } => {
                let recompressed = recompression * math::log10(last.min(past) / initial);
                let compressed = compression * math::log10(last.max(past) / past);
                finite((recompressed + compressed) / (1.0 + void_ratio), "strain")
            }
        }
    }

    /// Slope of [`Self::strain`] against the stress increase, 1/Pa: how much more the soil
    /// strains under a little more stress.
    ///
    /// `mv`, or `C / ((1 + e0) ln 10 σ'f)` with `C = Cr` below σ'p and `C = Cc` from σ'p on. At
    /// σ'p itself the slope jumps, and this is the one for further loading.
    ///
    /// # Errors
    /// As [`Self::strain`].
    pub fn tangent(&self, initial: Real, increase: Real) -> EResult<Real> {
        match self.law(initial, increase)? {
            Law::Volume(mv) => Ok(mv),
            Law::Indices {
                compression,
                recompression,
                void_ratio,
                past,
                last,
            } => {
                let index = if last < past {
                    recompression
                } else {
                    compression
                };
                finite(
                    index / ((1.0 + void_ratio) * LN_10 * last),
                    "slope of the strain (1/Pa)",
                )
            }
        }
    }

    /// Checks the data and gives the stresses that decide the strain.
    fn law(&self, initial: Real, increase: Real) -> EResult<Law> {
        finite(initial, "initial effective stress (Pa)")?;
        non_negative(increase, "effective stress increase (Pa)")?;
        match *self {
            Self::Volume(mv) => {
                positive(mv, "coefficient of volume compressibility (1/Pa)").map(Law::Volume)
            }
            Self::Indices {
                compression,
                recompression,
                void_ratio,
                preconsolidation,
            } => {
                positive(compression, "compression index")?;
                positive(recompression, "recompression index")?;
                positive(void_ratio, "void ratio")?;
                if recompression > compression {
                    return Err(invalid(format!(
                        "recompression index {recompression} exceeds compression index {compression}; check that they are not swapped."
                    )));
                }
                positive(initial, "initial effective stress (Pa) with indices")?;
                let past = match preconsolidation {
                    Preconsolidation::Stress(stress) => {
                        positive(stress, "preconsolidation stress (Pa)")?
                    }
                    Preconsolidation::Ratio(ratio) => {
                        finite(ratio, "overconsolidation ratio")?;
                        if ratio < 1.0 {
                            return Err(invalid(format!(
                                "overconsolidation ratio {ratio} is below 1; this model has no underconsolidated soil."
                            )));
                        }
                        finite(ratio * initial, "preconsolidation stress (Pa)")?
                    }
                };
                if past < initial {
                    return Err(invalid(format!(
                        "preconsolidation stress {past} Pa is below the initial effective stress {initial} Pa; raise it, or give an overconsolidation ratio for a layer that is normally consolidated."
                    )));
                }
                let last = finite(initial + increase, "final effective stress (Pa)")?;
                Ok(Law::Indices {
                    compression,
                    recompression,
                    void_ratio,
                    past,
                    last,
                })
            }
        }
    }
}
