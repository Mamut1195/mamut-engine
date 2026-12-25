//! Loss of stress of a steel whose strain does not change, and of one whose strain does.
use super::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};

/// Share of the initial stress that a steel loses at constant strain, which depends on the
/// time and on that stress over `reference`, such as its strength.
#[derive(Clone, Debug, PartialEq)]
pub enum Relaxation {
    /// Linear between ratios and between times; zero below the first ratio.
    Table {
        /// Stress of the ratios, Pa.
        reference: Real,
        /// Initial stress over the reference, increasing.
        ratios: Vec<Real>,
        /// Times since stressing, increasing from 0.
        times: Vec<Real>,
        /// One row per ratio, with a share lost per time that starts at 0.
        values: Vec<Vec<Real>>,
    },
    /// `factor · exp(rate·r) · (t / time)^(power·(1 − r))` with the ratio `r`.
    Power {
        /// Stress of the ratio, Pa.
        reference: Real,
        /// Not negative.
        factor: Real,
        /// Growth with the ratio.
        rate: Real,
        /// Time of the test, positive.
        time: Real,
        /// Positive.
        power: Real,
    },
    /// `log₁₀(1 + t / time) / divisor · (r − threshold)`, zero below the threshold.
    Logarithmic {
        /// Stress of the ratio, Pa.
        reference: Real,
        /// Positive.
        time: Real,
        /// Positive.
        divisor: Real,
        /// Ratio without relaxation.
        threshold: Real,
    },
}

impl Relaxation {
    /// Rejects numbers out of range.
    ///
    /// # Errors
    /// ENG-E-0008 for nonfinite values, ENG-E-0010 for the others.
    pub fn check(&self) -> EResult<()> {
        let good = match self {
            Self::Table {
                reference,
                ratios,
                times,
                values,
            } => {
                finite(&[*reference])?;
                finite(ratios)?;
                finite(times)?;
                finite(&values.concat())?;
                let grows = |list: &[Real]| list.windows(2).all(|w| w[1] > w[0]);
                *reference > 0.0
                    && !ratios.is_empty()
                    && grows(ratios)
                    && times.first() == Some(&0.0)
                    && grows(times)
                    && values.len() == ratios.len()
                    && values.iter().all(|row| {
                        row.len() == times.len()
                            && row[0] == 0.0
                            && row.windows(2).all(|w| w[1] >= w[0])
                            && row[row.len() - 1] < 1.0
                    })
            }
            Self::Power {
                reference,
                factor,
                rate,
                time,
                power,
            } => {
                finite(&[*reference, *factor, *rate, *time, *power])?;
                *reference > 0.0 && *factor >= 0.0 && *time > 0.0 && *power > 0.0
            }
            Self::Logarithmic {
                reference,
                time,
                divisor,
                threshold,
            } => {
                finite(&[*reference, *time, *divisor, *threshold])?;
                *reference > 0.0 && *time > 0.0 && *divisor > 0.0
            }
        };
        if !good {
            return Err(invalid(
                "relaxation needs a positive reference, time, power, and divisor, and in a table a row per ratio that starts at 0, never decreases, and stays under 1.",
            ));
        }
        Ok(())
    }

    /// Share lost after a time by an initial stress in Pa. A table keeps its last values
    /// beyond its greatest ratio, and rejects a longer time.
    ///
    /// # Errors
    /// ENG-E-0010 for a time out of the table; ENG-E-0008 for a nonfinite result.
    pub fn lost(&self, stress: Real, time: Real) -> EResult<Real> {
        if time <= 0.0 || stress <= 0.0 {
            return Ok(0.0);
        }
        let share = match self {
            Self::Table {
                reference,
                ratios,
                times,
                values,
            } => {
                let ratio = stress / reference;
                if ratio < ratios[0] {
                    return Ok(0.0);
                }
                let Some(j) = times.iter().position(|t| *t * (1.0 + 1e-12) >= time) else {
                    return Err(invalid(format!(
                        "relaxation is needed after {time}, beyond its table: extend it."
                    )));
                };
                let j = j.max(1);
                let part = (time - times[j - 1]) / (times[j] - times[j - 1]);
                let row = |i: usize| values[i][j - 1] + part * (values[i][j] - values[i][j - 1]);
                match ratios.iter().position(|r| *r > ratio) {
                    None => row(ratios.len() - 1),
                    Some(i) => {
                        let part = (ratio - ratios[i - 1]) / (ratios[i] - ratios[i - 1]);
                        row(i - 1) + part * (row(i) - row(i - 1))
                    }
                }
            }
            Self::Power {
                reference,
                factor,
                rate,
                time: test,
                power,
            } => {
                let ratio = stress / reference;
                factor
                    * math::exp(rate * ratio)
                    * math::powf(time / test, power * (1.0 - ratio).max(0.0))
            }
            Self::Logarithmic {
                reference,
                time: unit,
                divisor,
                threshold,
            } => {
                math::log10(1.0 + time / unit) / divisor * (stress / reference - threshold).max(0.0)
            }
        };
        finite(&[share])?;
        Ok(share.clamp(0.0, 1.0))
    }

    /// Stress lost between two times by a steel that has `stress` at the first one, whatever
    /// made it change before.
    ///
    /// It is the loss, in that interval, of the initial stress that relaxation alone would
    /// have brought down to `stress`: exact at constant strain, and less than that when the
    /// concrete shortens and unloads the steel.
    ///
    /// # Errors
    /// Those of [`Self::lost`].
    pub fn step(&self, stress: Real, [from, to]: [Real; 2]) -> EResult<Real> {
        if stress <= 0.0 || to <= from {
            return Ok(0.0);
        }
        let left =
            |initial: Real| -> EResult<Real> { Ok(initial * (1.0 - self.lost(initial, from)?)) };
        let (mut low, mut high) = (stress, stress);
        for _ in 0..60 {
            if left(high)? >= stress {
                break;
            }
            low = high;
            high *= 1.1;
        }
        for _ in 0..200 {
            let middle = low + (high - low) / 2.0;
            if middle <= low || middle >= high {
                break;
            }
            if left(middle)? < stress {
                low = middle;
            } else {
                high = middle;
            }
        }
        Ok(high * (self.lost(high, to)? - self.lost(high, from)?))
    }
}
