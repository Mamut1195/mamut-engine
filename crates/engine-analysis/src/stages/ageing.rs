//! How a material ages: modulus, creep, and shrinkage, with numbers that the caller gives.
//!
//! Times and ages are in one unit, such as days, that every input of a run shares.

use super::invalid;
use crate::finite;
use engine_core::math;
use engine_core::{EResult, Real};

/// Growth from 0 at `t = 0` to 1 after a long time, `(t^p / (d + t^p))^q`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Growth {
    /// `d`, in the unit of time to the power `p`; positive.
    pub delay: Real,
    /// `p`, positive.
    pub power: Real,
    /// `q`, positive.
    pub exponent: Real,
}

impl Growth {
    fn check(&self) -> EResult<()> {
        let all = [self.delay, self.power, self.exponent];
        finite(&all)?;
        if all.iter().any(|v| *v <= 0.0) {
            return Err(invalid(
                "delay, power, and exponent of a growth must be positive.",
            ));
        }
        Ok(())
    }

    fn at(&self, time: Real) -> Real {
        if time <= 0.0 {
            return 0.0;
        }
        let grown = math::powf(time, self.power);
        math::powf(grown / (self.delay + grown), self.exponent)
    }
}

/// `factor / (shift + age^power) · growth(t − age)`, a term of a creep coefficient.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreepTerm {
    /// Final value for an age where `shift + age^power` is 1.
    pub factor: Real,
    /// Not negative.
    pub shift: Real,
    /// Not negative: a load at a greater age creeps less.
    pub power: Real,
    /// Development with the time under load.
    pub growth: Growth,
}

/// Creep coefficient `φ(t, t')`: creep strain at age `t` of a stress applied at age `t'`,
/// over the elastic strain of that stress with the modulus of the model.
#[derive(Clone, Debug, PartialEq)]
pub enum Creep {
    /// Sum of terms.
    Terms(Vec<CreepTerm>),
    /// Values linear between ages at loading and between durations of the load.
    Table {
        /// Ages at loading, increasing. An earlier or later one takes the first or last.
        ages: Vec<Real>,
        /// Times under load, increasing from 0.
        durations: Vec<Real>,
        /// One row per age, with a value per duration that starts at 0.
        values: Vec<Vec<Real>>,
    },
}

/// Value that depends on the age.
#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    /// `(age, value)`, linear between points and constant outside.
    Table(Vec<[Real; 2]>),
    /// `final_value · growth(age − start)`; zero before `start`.
    Growth {
        /// Value after a long time.
        final_value: Real,
        /// Age where it starts, such as the end of curing.
        start: Real,
        /// Its development.
        growth: Growth,
    },
    /// `exp(rate · (1 − (reference / age)^power))`: 1 at the age `reference`.
    Exponential {
        /// Not negative.
        rate: Real,
        /// Positive.
        reference: Real,
        /// Positive.
        power: Real,
    },
}

/// Time dependence of the material of some parts.
#[derive(Clone, Debug, PartialEq)]
pub struct Ageing {
    /// Modulus over the one of the model; none is always 1.
    pub modulus: Option<Curve>,
    /// Creep; none does not creep.
    pub creep: Option<Creep>,
    /// Strain without stress since casting, negative when it shortens; none is zero.
    pub shrinkage: Option<Curve>,
    /// Ageing coefficient χ of the age-adjusted effective modulus. With it, each interval
    /// between events is solved in one step; none adds the steps of the superposition.
    pub coefficient: Option<Real>,
}

fn increasing(values: impl Iterator<Item = Real>, what: &str) -> EResult<()> {
    let mut last = Real::NEG_INFINITY;
    for value in values {
        finite(&[value])?;
        if value <= last {
            return Err(invalid(format!("{what} must increase.")));
        }
        last = value;
    }
    if last == Real::NEG_INFINITY {
        return Err(invalid(format!("{what} need at least one value.")));
    }
    Ok(())
}

/// Indices around a value and how far it is from the first one, without extrapolation.
fn around(points: &[Real], value: Real) -> (usize, usize, Real) {
    match points.iter().position(|p| *p >= value) {
        None => (points.len() - 1, points.len() - 1, 0.0),
        Some(0) => (0, 0, 0.0),
        Some(i) => {
            let share = (value - points[i - 1]) / (points[i] - points[i - 1]);
            (i - 1, i, share)
        }
    }
}

impl Creep {
    fn check(&self) -> EResult<()> {
        match self {
            Self::Terms(terms) => {
                for term in terms {
                    finite(&[term.factor, term.shift, term.power])?;
                    if term.factor < 0.0 || term.shift < 0.0 || term.power < 0.0 {
                        return Err(invalid(
                            "factor, shift, and power of a creep term cannot be negative.",
                        ));
                    }
                    term.growth.check()?;
                }
                Ok(())
            }
            Self::Table {
                ages,
                durations,
                values,
            } => {
                increasing(ages.iter().copied(), "ages of a creep table")?;
                increasing(durations.iter().copied(), "durations of a creep table")?;
                if durations[0] != 0.0
                    || values.len() != ages.len()
                    || values.iter().any(|row| row.len() != durations.len())
                {
                    return Err(invalid(
                        "a creep table needs a row per age, a value per duration, and 0 as its first duration.",
                    ));
                }
                for row in values {
                    finite(row)?;
                    if row[0] != 0.0 || row.windows(2).any(|w| w[1] < w[0]) {
                        return Err(invalid(
                            "each row of a creep table starts at 0 and never decreases.",
                        ));
                    }
                }
                Ok(())
            }
        }
    }

    /// Value after any time: the end of the terms, or the longest duration of the table.
    fn last(&self, loaded: Real) -> Real {
        match self {
            Self::Terms(terms) => terms
                .iter()
                .map(|t| t.factor / (t.shift + math::powf(loaded, t.power)))
                .sum(),
            Self::Table { ages, values, .. } => {
                let (a, b, share) = around(ages, loaded);
                let end = |i: usize| values[i][values[i].len() - 1];
                end(a) + share * (end(b) - end(a))
            }
        }
    }

    fn at(&self, age: Real, loaded: Real) -> EResult<Real> {
        let duration = age - loaded;
        if duration <= 0.0 {
            return Ok(0.0);
        }
        match self {
            Self::Terms(terms) => Ok(terms
                .iter()
                .map(|t| t.factor / (t.shift + math::powf(loaded, t.power)) * t.growth.at(duration))
                .sum()),
            Self::Table {
                ages,
                durations,
                values,
            } => {
                let longest = durations[durations.len() - 1];
                if duration > longest * (1.0 + 1e-12) {
                    return Err(invalid(format!(
                        "a load lasts {duration}, more than the longest duration of its creep table, {longest}: extend the table."
                    )));
                }
                let (a, b, age) = around(ages, loaded);
                let (c, d, time) = around(durations, duration);
                let row = |i: usize| values[i][c] + time * (values[i][d] - values[i][c]);
                Ok(row(a) + age * (row(b) - row(a)))
            }
        }
    }
}

impl Curve {
    fn check(&self) -> EResult<()> {
        match self {
            Self::Table(points) => {
                increasing(points.iter().map(|p| p[0]), "ages of a table")?;
                finite(&points.iter().map(|p| p[1]).collect::<Vec<_>>())
            }
            Self::Growth {
                final_value,
                start,
                growth,
            } => {
                finite(&[*final_value, *start])?;
                growth.check()
            }
            Self::Exponential {
                rate,
                reference,
                power,
            } => {
                finite(&[*rate, *reference, *power])?;
                if *rate < 0.0 || *reference <= 0.0 || *power <= 0.0 {
                    return Err(invalid(
                        "an exponential needs a rate that is not negative, and a positive reference and power.",
                    ));
                }
                Ok(())
            }
        }
    }

    pub(super) fn at(&self, age: Real) -> Real {
        match self {
            Self::Table(points) => {
                let ages: Vec<_> = points.iter().map(|p| p[0]).collect();
                let (a, b, share) = around(&ages, age);
                points[a][1] + share * (points[b][1] - points[a][1])
            }
            Self::Growth {
                final_value,
                start,
                growth,
            } => final_value * growth.at(age - start),
            Self::Exponential {
                rate,
                reference,
                power,
            } => math::exp(rate * (1.0 - math::powf(reference / age, *power))),
        }
    }
}

impl Ageing {
    /// Rejects numbers out of range.
    ///
    /// # Errors
    /// ENG-E-0008 for nonfinite values, ENG-E-0010 for the others.
    pub fn check(&self) -> EResult<()> {
        for curve in [&self.modulus, &self.shrinkage].into_iter().flatten() {
            curve.check()?;
        }
        if let Some(Curve::Growth { .. }) = self.modulus {
            return Err(invalid(
                "a modulus cannot start at zero: use a table or an exponential.",
            ));
        }
        if let Some(creep) = &self.creep {
            creep.check()?;
        }
        if let Some(chi) = self.coefficient {
            finite(&[chi])?;
            if !(0.0..=1.0).contains(&chi) {
                return Err(invalid("the ageing coefficient goes from 0 to 1."));
            }
        }
        Ok(())
    }

    fn modulus_at(&self, age: Real) -> EResult<Real> {
        let modulus = self.modulus.as_ref().map_or(1.0, |m| m.at(age));
        if !modulus.is_finite() || modulus <= 0.0 {
            return Err(invalid(format!(
                "the modulus at the age {age} is {modulus} times the one of the model: it must be positive."
            )));
        }
        Ok(modulus)
    }

    fn creep_at(&self, age: Real, loaded: Real) -> EResult<Real> {
        let creep = self.creep.as_ref();
        let value = creep.map_or(Ok(0.0), |c| c.at(age, loaded))?;
        finite(&[value])?;
        Ok(value)
    }

    /// Strain at an age, by the modulus of the model, of a unit stress that grew between two
    /// ages. Equal ages are a sudden stress.
    pub(super) fn compliance(&self, age: Real, [from, to]: [Real; 2]) -> EResult<Real> {
        if let (Some(chi), true) = (self.coefficient, to > from) {
            return Ok(1.0 / self.modulus_at(from)? + chi * self.creep_at(age, from)?);
        }
        let sudden = |loaded| -> EResult<Real> {
            Ok(1.0 / self.modulus_at(loaded)? + self.creep_at(age, loaded)?)
        };
        if from == to {
            return sudden(from);
        }
        Ok((sudden(from)? + sudden(to)?) / 2.0)
    }

    /// Strain, by the modulus of the model, of a unit stress applied suddenly at an age, once its
    /// creep ends. Not finite if the formula has no end for that age.
    pub(super) fn final_compliance(&self, loaded: Real) -> EResult<Real> {
        let creep = self.creep.as_ref().map_or(0.0, |c| c.last(loaded));
        Ok(1.0 / self.modulus_at(loaded)? + creep)
    }

    pub(super) fn shrinkage_at(&self, age: Real) -> EResult<Real> {
        let value = self.shrinkage.as_ref().map_or(0.0, |s| s.at(age));
        finite(&[value])?;
        Ok(value)
    }
}

/// Ends of the steps of an interval, from its start: five per decade, the first ones shorter,
/// because creep and shrinkage are fastest just after a change.
pub(super) fn steps(length: Real, count: usize) -> Vec<Real> {
    let decades = (count as Real / 5.0).min(5.0);
    (1..=count)
        .map(|i| {
            if i == count {
                length
            } else {
                let left = (count - i) as Real / (count - 1) as Real;
                length * math::powf(10.0, -decades * left)
            }
        })
        .collect()
}
