//! Correlations with a cone penetration test.
//!
//! - Eslami and Fellenius (1997), as given in FHWA NHI-16-009, 7.2.1.3.6, and in Fellenius,
//!   *Basics of Foundation Design* (2024), 7.9.7: from the cone stress less the pore pressure
//!   behind the cone, for any soil. It needs that pressure measured.
//! - Nottingham and Schmertmann (1975), as given in FHWA NHI-16-009, 7.2.1.3.7: from the sleeve
//!   friction on the shaft and a path of least cone stresses around the toe.
//!
//! The readings are joined by straight lines and integrated exactly along them, so the result
//! does not depend on how often the cone was read.
use super::super::check::{finite, invalid, non_negative, positive};
use super::Friction;
use crate::soil_tests::cpt::effective_tip;
use engine_core::math;
use engine_core::{EResult, Real};

/// One reading of the cone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// Depth, m.
    pub depth: Real,
    /// Measured cone stress qc, Pa.
    pub cone: Real,
    /// Sleeve friction fs, Pa.
    pub sleeve: Real,
    /// Pore pressure behind the cone u2, Pa; it can be negative.
    pub pore: Real,
}

/// Readings of a cone, from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Sounding {
    readings: Vec<Reading>,
}

/// Ground beside the shaft in [`Sounding::nottingham_schmertmann_shaft`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    /// Sand: half of the friction counts in the first eight widths.
    Sand,
    /// Clay.
    Clay,
}

type Line = Friction;

impl Sounding {
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for fewer than two readings,
    /// depths that do not increase, or a negative depth, cone stress, or sleeve friction.
    pub fn new(readings: Vec<Reading>) -> EResult<Self> {
        if readings.len() < 2 {
            return Err(invalid("a cone test needs at least two readings."));
        }
        for reading in &readings {
            non_negative(reading.depth, "depth of a reading (m)")?;
            non_negative(reading.cone, "cone stress (Pa)")?;
            non_negative(reading.sleeve, "sleeve friction (Pa)")?;
            finite(reading.pore, "pore pressure behind the cone (Pa)")?;
        }
        if readings.windows(2).any(|r| r[1].depth <= r[0].depth) {
            return Err(invalid("the depths of the readings must increase."));
        }
        Ok(Self { readings })
    }

    /// Straight lines of a quantity between two depths.
    fn lines(
        &self,
        [top, bottom]: [Real; 2],
        value: impl Fn(&Reading) -> Real,
    ) -> EResult<Vec<Line>> {
        let first = self.readings[0].depth;
        let last = self.readings[self.readings.len() - 1].depth;
        finite(top, "top (m)")?;
        finite(bottom, "bottom (m)")?;
        if bottom <= top || top < first || bottom > last {
            return Err(invalid(format!(
                "the cone was read from {first} m to {last} m, and the method needs it from {top} m to {bottom} m."
            )));
        }
        let mut lines = Vec::new();
        for pair in self.readings.windows(2) {
            let (z0, z1) = (pair[0].depth, pair[1].depth);
            let (v0, v1) = (value(&pair[0]), value(&pair[1]));
            let (from, to) = (z0.max(top), z1.min(bottom));
            if to > from {
                let at = |z: Real| v0 + (v1 - v0) * ((z - z0) / (z1 - z0));
                lines.push(Line {
                    depths: [from, to],
                    resistance: [at(from), at(to)],
                });
            }
        }
        Ok(lines)
    }

    /// `qE = qc + u2·(1 − a) − u2` along the depth, Pa.
    fn effective_cone(&self, depths: [Real; 2], area_ratio: Real) -> EResult<Vec<Line>> {
        non_negative(area_ratio, "area ratio of the cone")?;
        if area_ratio > 1.0 {
            return Err(invalid("the area ratio of the cone cannot exceed 1."));
        }
        let lines = self.lines(depths, |r| effective_tip(r.cone, r.pore, area_ratio))?;
        if lines.iter().flat_map(|l| l.resistance).any(|q| q <= 0.0) {
            return Err(invalid(
                "the effective cone stress is not positive; check the pore pressures, or use another method in this soft ground.",
            ));
        }
        Ok(lines)
    }

    /// Shaft of Eslami and Fellenius: `τ = Cs·qE`.
    ///
    /// `area_ratio` is that of the cone, `a` in `qt = qc + u2·(1 − a)`. The authors give Cs by
    /// soil: 0.08 soft and sensitive, 0.05 clay, 0.025 stiff clay with silt, 0.015 sandy silt,
    /// 0.01 fine or silty sand, 0.004 sand.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for depths that were not read, a
    /// negative coefficient, or an effective cone stress that is not positive.
    pub fn eslami_fellenius_shaft(
        &self,
        depths: [Real; 2],
        area_ratio: Real,
        coefficient: Real,
    ) -> EResult<Vec<Friction>> {
        non_negative(coefficient, "shaft coefficient Cs")?;
        let mut lines = self.effective_cone(depths, area_ratio)?;
        for line in &mut lines {
            line.resistance = line.resistance.map(|q| coefficient * q);
        }
        Ok(lines)
    }

    /// Toe of Eslami and Fellenius, Pa: the geometric mean of qE from `above` widths over the toe
    /// to four widths under it, times `1/(3b)`, `b` in m, for a width over 0.4 m.
    ///
    /// The authors take `above = 8` when the pile goes through weak ground into dense, and 2 from
    /// dense into weak. Their size factor jumps from 1 to 0.83 at 0.4 m.
    ///
    /// # Errors
    /// As [`Self::eslami_fellenius_shaft`].
    pub fn eslami_fellenius_toe(
        &self,
        toe: Real,
        width: Real,
        area_ratio: Real,
        above: Real,
    ) -> EResult<Real> {
        positive(width, "pile width (m)")?;
        non_negative(above, "widths above the toe")?;
        let zone = [toe - above * width, toe + 4.0 * width];
        let lines = self.effective_cone(zone, area_ratio)?;
        let logarithm: Real = lines
            .iter()
            .map(|line| {
                let ([z0, z1], [q0, q1]) = (line.depths, line.resistance);
                (z1 - z0) * mean_logarithm(q0, q1)
            })
            .sum();
        let size = if width > 0.4 {
            1.0 / (3.0 * width)
        } else {
            1.0
        };
        Ok(size * math::exp(logarithm / (zone[1] - zone[0])))
    }

    /// Shaft of Nottingham and Schmertmann: `τ = ratio·fs`, and half of it in sand in the first
    /// eight widths. The ratio comes from the charts of the authors: Ks in sand, by the depth and
    /// material of the pile, and α' in clay, by the sleeve friction.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for depths that were not read or
    /// a negative ratio.
    pub fn nottingham_schmertmann_shaft(
        &self,
        depths: [Real; 2],
        width: Real,
        ratio: Real,
        ground: Ground,
    ) -> EResult<Vec<Friction>> {
        positive(width, "pile width (m)")?;
        non_negative(ratio, "ratio of shaft resistance to sleeve friction")?;
        let [top, bottom] = depths;
        let change = 8.0 * width;
        let mut parts = Vec::new();
        if ground == Ground::Sand && top < change {
            parts.push(([top, bottom.min(change)], 0.5 * ratio));
            if bottom > change {
                parts.push(([change, bottom], ratio));
            }
        } else {
            parts.push((depths, ratio));
        }
        let mut pieces = Vec::new();
        for (depths, ratio) in parts {
            for mut line in self.lines(depths, |r| r.sleeve)? {
                line.resistance = line.resistance.map(|f| ratio * f);
                pieces.push(line);
            }
        }
        Ok(pieces)
    }

    /// Toe of Nottingham and Schmertmann, Pa: `(qc1 + qc2)/2`.
    ///
    /// `qc1` is the mean cone stress down to `x` widths under the toe and back up, taking on the
    /// way back the least value met so far; `x` goes from 0.7 to 3.75, in steps of 0.05, and the
    /// least mean counts. `qc2` is the mean over the eight widths above, with the same rule of the
    /// least value carried on. The authors also put a limit on the result, which is up to the
    /// caller.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for depths that were not read.
    pub fn nottingham_schmertmann_toe(&self, toe: Real, width: Real) -> EResult<Real> {
        positive(width, "pile width (m)")?;
        let cone = |r: &Reading| r.cone;
        let over = self.lines([toe - 8.0 * width, toe], cone)?;
        // The deepest zone tells whether the cone went deep enough.
        self.lines([toe, toe + 3.75 * width], cone)?;
        let mut best: Option<(Real, Real)> = None;
        for step in 0..=61 {
            let height = (0.7 + 0.05 * Real::from(step)) * width;
            let under = self.lines([toe, toe + height], cone)?;
            let down: Real = under
                .iter()
                .map(|l| 0.5 * (l.depths[1] - l.depths[0]) * (l.resistance[0] + l.resistance[1]))
                .sum();
            let (up, least) = least_path(&under, Real::INFINITY);
            let mean = (down + up) / (2.0 * height);
            if best.is_none_or(|(found, _)| mean < found) {
                best = Some((mean, least));
            }
        }
        let (first, least) = best.ok_or_else(|| invalid("no zone under the toe."))?;
        let (above, _) = least_path(&over, least);
        Ok(0.5 * (first + above / (8.0 * width)))
    }
}

/// `∫₀¹ ln(q0 + (q1 − q0)·t) dt`.
fn mean_logarithm(q0: Real, q1: Real) -> Real {
    let change = (q1 - q0) / q0;
    if change.abs() < 1e-4 {
        // Series of the closed form, which loses its digits here.
        return math::ln(q0) + change / 2.0 - change * change / 6.0;
    }
    (q1 * math::ln(q1) - q0 * math::ln(q0)) / (q1 - q0) - 1.0
}

/// Goes up the lines from the deepest, taking at each depth the least value met, starting from
/// `least`. Gives the integral and the least value at the end.
fn least_path(lines: &[Line], mut least: Real) -> (Real, Real) {
    let mut integral = 0.0;
    for line in lines.iter().rev() {
        let height = line.depths[1] - line.depths[0];
        let [end, start] = line.resistance;
        least = least.min(start);
        if end >= least {
            integral += height * least;
        } else {
            // The value stays until the line falls below it, and follows the line from there.
            let stays = if start > end {
                (start - least) / (start - end)
            } else {
                0.0
            };
            integral += height * (stays * least + (1.0 - stays) * 0.5 * (least + end));
            least = end;
        }
    }
    (integral, least)
}
