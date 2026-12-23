use super::{invalid, validate_damping};
use crate::finite;
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Componentwise modal combination, preserving signs before summation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalCombination {
    /// √Σ R_n²; statistically independent modes.
    Srss,
    /// √Σ_iΣ_j ρ_ij R_i R_j with ζ from each modal table.
    Cqc,
}

/// Combination of directional envelopes with explicit user factors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DirectionalCombination {
    /// √Σ_d (a_d R_d)².
    Srss,
    /// Σ_d a_d R_d. A weighted envelope, not an equilibrated state.
    WeightedSum,
    /// The greatest `a_p R_p + secondary Σ_{d≠p} a_d R_d` among the directions `p`, such as
    /// 100 % of one with 30 % of the others.
    Percentage {
        /// Share of the other directions, in `[0, 1]`.
        secondary: Real,
    },
    /// Greatest response when the first two spectra, on perpendicular axes, take any angle
    /// about the third axis. The third direction, if any, adds with SRSS.
    /// It is not a function of the directional envelopes: [`combine_directions`] rejects it.
    Cqc3,
}

/// Wilson–Der Kiureghian–Bayo (1981) CQC correlation, formula from the request.
///
/// r=ω_j/ω_i; numerator=8√(ζ_iζ_j)(ζ_i+rζ_j)r^(3/2);
/// denominator=(1−r²)²+4ζ_iζ_j r(1+r²)+4(ζ_i²+ζ_j²)r².
/// Reduces to the common-ζ formula. Swaps i,j to use r≤1 and avoid
/// overflow; the expression is symmetric. Returns 0≤ρ≤1.
/// For equal frequencies and ζ_i=ζ_j (including zero), ρ=1 by convention;
/// with both ζ=0 and distinct frequencies, ρ=0. For equal frequencies and
/// distinct ζ, ρ=2√(ζ_iζ_j)/(ζ_i+ζ_j), zero if only one has ζ=0.
/// Nonfinite values: ENG-E-0008; ω≤0 or ζ outside [0,1): ENG-E-0010.
pub fn cqc_correlation(omega_i: Real, omega_j: Real, zi: Real, zj: Real) -> EResult<Real> {
    validate_frequency(omega_i)?;
    validate_frequency(omega_j)?;
    validate_damping(zi)?;
    validate_damping(zj)?;
    if omega_i == omega_j {
        if zi == zj {
            return Ok(1.0);
        }
        let scale = zi.max(zj);
        let (a, b) = (zi / scale, zj / scale);
        return Ok(2.0 * math::sqrt(a) * math::sqrt(b) / (a + b));
    }
    let (high, low, zh, zl) = if omega_i > omega_j {
        (omega_i, omega_j, zi, zj)
    } else {
        (omega_j, omega_i, zj, zi)
    };
    let r = low / high;
    let root_product = math::sqrt(zh) * math::sqrt(zl);
    let denominator_root = math::hypot(
        math::hypot(
            1.0 - r * r,
            2.0 * root_product * math::sqrt(r * (1.0 + r * r)),
        ),
        2.0 * r * math::hypot(zh, zl),
    );
    let rho = 8.0
        * (root_product / denominator_root)
        * ((zh + r * zl) / denominator_root)
        * r
        * math::sqrt(r);
    finite(&[rho])?;
    // Only rounding at the mathematical bounds of a correlation.
    Ok(rho.clamp(0.0, 1.0))
}

pub(super) fn validate_frequency(omega: Real) -> EResult<()> {
    finite(&[omega])?;
    if omega <= 0.0 {
        return Err(invalid(
            "Positive modal frequencies are required; rigid modes are not allowed.",
        ));
    }
    Ok(())
}

pub(super) fn correlations_with_check(
    frequencies: &[Real],
    dampings: &[Real],
    method: ModalCombination,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Vec<Vec<Real>>> {
    if frequencies.is_empty() || frequencies.len() != dampings.len() {
        return Err(invalid("Empty modes or incompatible damping dimensions."));
    }
    for (&omega, &zeta) in frequencies.iter().zip(dampings) {
        validate_frequency(omega)?;
        validate_damping(zeta)?;
    }
    let mut rows = Vec::new();
    for (i, &omega) in frequencies.iter().enumerate() {
        check()?;
        let mut row = Vec::new();
        for (j, &other) in frequencies.iter().enumerate() {
            row.push(if i == j {
                1.0
            } else if method == ModalCombination::Srss {
                0.0
            } else {
                cqc_correlation(omega, other, dampings[i], dampings[j])?
            });
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Combines one signed scalar per mode (e.g. a recovered member action).
/// Equal nonempty dimensions; frequencies in rad/s, ζ∈[0,1). Returns a
/// nonnegative magnitude. Actions are recovered with `Element::recover` at
/// EACH modal displacement before combining; recovery at the combined
/// envelope would lose the signs and correlations of the modes.
pub fn combine_modal(
    values: &[Real],
    frequencies: &[Real],
    dampings: &[Real],
    method: ModalCombination,
) -> EResult<Real> {
    let rho = correlations_with_check(frequencies, dampings, method, &mut || Ok(()))?;
    if values.len() != frequencies.len() {
        return Err(invalid("Incompatible response and mode dimensions."));
    }
    quadratic(values, &rho)
}

/// `Σ_iΣ_j ρ_ij a_i b_j`.
fn bilinear(a: &[Real], b: &[Real], rho: &[Vec<Real>]) -> Real {
    // Four partial sums, which the compiler can vectorize.
    let dot = |row: &[Real]| {
        let (rows, columns) = (row.chunks_exact(4), b.chunks_exact(4));
        let mut rest = 0.0;
        for (r, b) in rows.remainder().iter().zip(columns.remainder()) {
            rest += r * b;
        }
        let mut lanes = [0.0; 4];
        for (r, b) in rows.zip(columns) {
            for (lane, (r, b)) in lanes.iter_mut().zip(r.iter().zip(b)) {
                *lane += r * b;
            }
        }
        lanes[0] + lanes[1] + lanes[2] + lanes[3] + rest
    };
    a.iter().zip(rho).map(|(a, row)| a * dot(row)).sum()
}

fn quadratic(values: &[Real], rho: &[Vec<Real>]) -> EResult<Real> {
    finite(values)?;
    let scale = greatest(values);
    if scale == 0.0 {
        return Ok(0.0);
    }
    let scaled: Vec<_> = values.iter().map(|v| v / scale).collect();
    let sum = bilinear(&scaled, &scaled, rho);
    finite(&[sum])?;
    let tolerance = 64.0 * Real::EPSILON * math::powi(values.len() as Real, 2);
    if sum < -tolerance {
        return Err(EngineError::new(
            "ENG-E-0012",
            "CQC: negative quadratic form.",
        ));
    }
    let result = scale * math::sqrt(sum.max(0.0));
    finite(&[result])?;
    Ok(result)
}

fn greatest(values: &[Real]) -> Real {
    values.iter().fold(0.0, |s: Real, v| s.max(v.abs()))
}

/// One response to one direction of the ground motion with one spectrum: a value per mode,
/// with its sign, and that of the mass outside the modes.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Row {
    pub modes: Vec<Real>,
    pub residual: Real,
}

/// Axis of the motion and spectrum of each [`Row`], as indices of the directions.
pub(super) type Source = (usize, usize);

/// Combination between modes and then between directions, the same for every response.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Combiner {
    /// Modal correlations of each spectrum.
    correlations: Vec<Vec<Vec<Real>>>,
    factors: Vec<Real>,
    method: DirectionalCombination,
}

impl Combiner {
    pub fn new(
        correlations: Vec<Vec<Vec<Real>>>,
        factors: &[Real],
        method: DirectionalCombination,
    ) -> Self {
        Self {
            correlations,
            factors: factors.to_vec(),
            method,
        }
    }

    /// The rows that the combination needs: each direction with its spectrum and, in CQC3,
    /// then the first two directions with the spectrum of the other.
    pub fn sources(&self) -> Vec<Source> {
        let mut sources: Vec<_> = (0..self.factors.len()).map(|d| (d, d)).collect();
        if self.method == DirectionalCombination::Cqc3 {
            sources.extend([(1, 0), (0, 1)]);
        }
        sources
    }

    /// Covariance of two responses to the spectrum `s`.
    fn covariance(&self, s: usize, a: &Row, b: &Row) -> Real {
        bilinear(&a.modes, &b.modes, &self.correlations[s]) + a.residual * b.residual
    }

    /// Greatest value for one direction with its spectrum, without its factor.
    pub fn along(&self, direction: usize, row: &Row) -> EResult<Real> {
        let modes = quadratic(&row.modes, &self.correlations[direction])?;
        let value = math::hypot(modes, row.residual);
        finite(&[value])?;
        Ok(value)
    }

    /// Greatest value for each direction, without its factor, and for all of them.
    /// `rows` follows [`Self::sources`].
    pub fn combine(&self, rows: &[Row]) -> EResult<Vec<Real>> {
        let mut values = Vec::with_capacity(self.factors.len() + 1);
        for (d, row) in rows.iter().take(self.factors.len()).enumerate() {
            values.push(self.along(d, row)?);
        }
        let total = if self.method == DirectionalCombination::Cqc3 {
            let scale = rows.iter().fold(0.0, |s: Real, row| {
                s.max(greatest(&row.modes)).max(row.residual.abs())
            });
            if scale == 0.0 {
                0.0
            } else {
                let rows: Vec<_> = rows.iter().map(|row| row.scaled(1.0 / scale)).collect();
                let [mean, cosine, sine] = self.turn(&rows, &rows);
                scale * math::sqrt((mean + math::hypot(cosine, sine)).max(0.0))
            }
        } else {
            combine_directions(&values, &self.factors, self.method)?
        };
        values.push(total);
        finite(&values)?;
        Ok(values)
    }

    /// Covariance of two responses when the first two spectra turn an angle θ together:
    /// `mean + cosine cos 2θ + sine sin 2θ`. The other directions are in `mean`.
    fn turn(&self, a: &[Row], b: &[Row]) -> [Real; 3] {
        let n = self.factors.len();
        let square = |s: usize| self.factors[s] * self.factors[s];
        let term = |s: usize, i: usize, j: usize| square(s) * self.covariance(s, &a[i], &b[j]);
        // Rows of the major spectrum along both axes, and of the minor one.
        let (major, minor) = ([0, n], [n + 1, 1]);
        let [major_x, major_y] = major.map(|i| term(0, i, i));
        let [minor_x, minor_y] = minor.map(|i| term(1, i, i));
        let crossed = |s: usize, [x, y]: [usize; 2]| term(s, x, y) + term(s, y, x);
        let others: Real = (2..n).map(|s| term(s, s, s)).sum();
        [
            (major_x + major_y + minor_x + minor_y) / 2.0 + others,
            (major_x - major_y - minor_x + minor_y) / 2.0,
            (crossed(0, major) - crossed(1, minor)) / 2.0,
        ]
    }

    /// The values of three responses when each of them is greatest, by the entries of
    /// [`Self::combine`]: `[i][j]` is the value of `j` at the maximum of `i`.
    pub fn concurrent(&self, responses: &[Vec<Row>; 3]) -> EResult<Vec<Coupled>> {
        let directions = self.factors.len();
        let mut result: Vec<_> = (0..directions)
            .map(|s| coupled(|i, j| self.covariance(s, &responses[i][s], &responses[j][s])))
            .collect();
        let mut total = [[0.0; 3]; 3];
        for (i, row) in total.iter_mut().enumerate() {
            match self.method {
                DirectionalCombination::Cqc3 => {
                    let own = self.turn(&responses[i], &responses[i]);
                    let radius = math::hypot(own[1], own[2]);
                    let greatest = math::sqrt((own[0] + radius).max(0.0));
                    if greatest == 0.0 {
                        continue;
                    }
                    let (c, s) = if radius > 0.0 {
                        (own[1] / radius, own[2] / radius)
                    } else {
                        (1.0, 0.0)
                    };
                    for (j, value) in row.iter_mut().enumerate() {
                        let [mean, cosine, sine] = self.turn(&responses[i], &responses[j]);
                        *value = (mean + cosine * c + sine * s) / greatest;
                    }
                }
                _ => *row = self.weighted(i, &result),
            }
        }
        result.push(total);
        for row in result.iter().flatten() {
            finite(row)?;
        }
        Ok(result)
    }

    /// Row `i` of the combination of the matrices of each direction, except in CQC3.
    fn weighted(&self, i: usize, parts: &[Coupled]) -> [Real; 3] {
        let peaks: Vec<_> = parts.iter().map(|m| m[i][i]).collect();
        let weights = direction_weights(&peaks, &self.factors, self.method);
        let mut row = [0.0; 3];
        for (weight, part) in weights.into_iter().zip(parts) {
            for (value, part) in row.iter_mut().zip(part[i]) {
                *value += weight * part;
            }
        }
        row
    }

    /// Adds to the values of [`Self::combine`] a static response of each direction that can
    /// take both signs, always with that of the greatest value.
    pub fn add_static(&self, values: &mut [Real], statics: &[Real]) -> EResult<()> {
        let directions = self.factors.len();
        let peaks: Vec<_> = statics.iter().map(|v| v.abs()).collect();
        for (value, peak) in values.iter_mut().zip(&peaks) {
            *value += peak;
        }
        values[directions] = if self.method == DirectionalCombination::Cqc3 {
            values[directions]
                + combine_directions(&peaks, &self.factors, DirectionalCombination::Srss)?
        } else {
            combine_directions(&values[..directions], &self.factors, self.method)?
        };
        finite(values)
    }

    /// [`Self::add_static`] for the matrices of [`Self::concurrent`]. `statics` has the three
    /// responses of each direction, which change sign together.
    pub fn add_static_concurrent(&self, values: &mut [Coupled], statics: &[[Real; 3]]) {
        // The sign that makes `i` greatest or, if it has no static part, `j`.
        let sign = |lead: Real, own: Real, dynamic: Real| {
            let same = if lead == 0.0 {
                (own < 0.0) == (dynamic < 0.0)
            } else {
                lead > 0.0
            };
            if same {
                1.0
            } else {
                -1.0
            }
        };
        let directions = self.factors.len();
        for (matrix, own) in values.iter_mut().zip(statics) {
            for (i, row) in matrix.iter_mut().enumerate() {
                for (value, t) in row.iter_mut().zip(own) {
                    *value += sign(own[i], *t, *value) * t;
                }
            }
        }
        let (parts, total) = values.split_at_mut(directions);
        for (i, row) in total[0].iter_mut().enumerate() {
            if self.method != DirectionalCombination::Cqc3 {
                *row = self.weighted(i, parts);
                continue;
            }
            let peaks: Vec<_> = statics.iter().map(|t| t[i].abs()).collect();
            let weights = direction_weights(&peaks, &self.factors, DirectionalCombination::Srss);
            for (weight, own) in weights.into_iter().zip(statics) {
                for (value, t) in row.iter_mut().zip(own) {
                    *value += weight * sign(own[i], *t, *value) * t;
                }
            }
        }
    }
}

/// `[i][j]`: value of the response `j` when `i` is greatest.
pub(super) type Coupled = [[Real; 3]; 3];

/// `C_ij/√C_ii`: the expected value of `j` at the maximum of `i`.
fn coupled(covariance: impl Fn(usize, usize) -> Real) -> Coupled {
    let mut result = [[0.0; 3]; 3];
    for (i, row) in result.iter_mut().enumerate() {
        let peak = math::sqrt(covariance(i, i).max(0.0));
        if peak > 0.0 {
            for (j, value) in row.iter_mut().enumerate() {
                *value = covariance(i, j) / peak;
            }
        }
    }
    result
}

/// Weights with which the greatest values of each direction add up to the combined one.
fn direction_weights(
    peaks: &[Real],
    factors: &[Real],
    method: DirectionalCombination,
) -> Vec<Real> {
    let terms: Vec<_> = peaks.iter().zip(factors).map(|(p, f)| p * f).collect();
    match method {
        DirectionalCombination::Srss => {
            let total = terms.iter().fold(0.0, |s, &t| math::hypot(s, t));
            let share = |(t, f): (&Real, &Real)| if total > 0.0 { t / total * f } else { 0.0 };
            terms.iter().zip(factors).map(share).collect()
        }
        DirectionalCombination::Percentage { secondary } => {
            let main = principal(&terms);
            let weight = |(d, f): (usize, &Real)| if d == main { *f } else { secondary * f };
            factors.iter().enumerate().map(weight).collect()
        }
        // `Cqc3` is not a sum over directions: its combination does not come here.
        DirectionalCombination::WeightedSum | DirectionalCombination::Cqc3 => factors.to_vec(),
    }
}

/// The first of the greatest terms.
fn principal(terms: &[Real]) -> usize {
    let mut main = 0;
    for (d, term) in terms.iter().enumerate() {
        if *term > terms[main] {
            main = d;
        }
    }
    main
}

impl Row {
    fn scaled(&self, factor: Real) -> Self {
        Self {
            modes: self.modes.iter().map(|v| v * factor).collect(),
            residual: self.residual * factor,
        }
    }
}

/// Combines directional scalars with finite nonnegative factors.
/// ENG-E-0010 for empty/incompatible lists or negative factors;
/// ENG-E-0008 for nonfinite values/overflow. No factor is built in.
pub fn combine_directions(
    values: &[Real],
    factors: &[Real],
    method: DirectionalCombination,
) -> EResult<Real> {
    if values.is_empty() || values.len() != factors.len() {
        return Err(invalid("Empty directions or incompatible factors."));
    }
    finite(values)?;
    finite(factors)?;
    if factors.iter().any(|&v| v < 0.0) {
        return Err(invalid("Directional factors must be nonnegative."));
    }
    if let DirectionalCombination::Percentage { secondary } = method {
        finite(&[secondary])?;
        if !(0.0..=1.0).contains(&secondary) {
            return Err(invalid("The secondary factor must be in [0,1]."));
        }
    }
    let terms: Vec<_> = values.iter().zip(factors).map(|(v, f)| v * f).collect();
    finite(&terms)?;
    let result = match method {
        DirectionalCombination::Srss => terms.iter().fold(0.0, |s, &t| math::hypot(s, t)),
        DirectionalCombination::WeightedSum => terms.iter().sum(),
        DirectionalCombination::Percentage { secondary } => {
            let main = principal(&terms);
            let share = |(d, t): (usize, &Real)| if d == main { *t } else { secondary * t };
            terms.iter().enumerate().map(share).sum()
        }
        DirectionalCombination::Cqc3 => {
            return Err(invalid("CQC3 needs the modal responses of both axes."));
        }
    };
    finite(&[result])?;
    Ok(result)
}
