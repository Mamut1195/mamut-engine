//! Complex numbers: the amplitude and phase of a harmonic value.

use super::invalid;
use crate::finite;
use engine_core::math;
use engine_core::{EResult, Real};
use std::ops::{Add, Mul, Neg, Sub};

/// `re + i·im`. A harmonic value is the real part of this number times `e^(iωt)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex {
    /// Part in phase with `cos ωt`.
    pub re: Real,
    /// Part in phase with `−sin ωt`.
    pub im: Real,
}

impl Complex {
    /// Both parts.
    pub const fn new(re: Real, im: Real) -> Self {
        Self { re, im }
    }

    /// `amplitude · e^(i·phase)`, with the phase in rad.
    pub fn polar(amplitude: Real, phase: Real) -> Self {
        let (sine, cosine) = math::sin_cos(phase);
        Self::new(amplitude * cosine, amplitude * sine)
    }

    /// Greatest value along a cycle.
    pub fn amplitude(self) -> Real {
        math::hypot(self.re, self.im)
    }

    /// Angle in rad, in `(−π, π]`: a negative one lags behind `cos ωt`. Zero without
    /// amplitude.
    pub fn phase(self) -> Real {
        if self.re == 0.0 && self.im == 0.0 {
            return 0.0;
        }
        math::atan2(self.im, self.re)
    }

    /// The other sign of the imaginary part.
    pub fn conjugate(self) -> Self {
        Self::new(self.re, -self.im)
    }

    /// Times a real number.
    pub fn scaled(self, factor: Real) -> Self {
        Self::new(self.re * factor, self.im * factor)
    }

    /// `1/z`; not finite for zero.
    pub fn inverse(self) -> Self {
        // Scaled by the greatest part, so that its square does not overflow.
        let scale = self.re.abs().max(self.im.abs());
        let (re, im) = (self.re / scale, self.im / scale);
        let square = (re * re + im * im) * scale;
        Self::new(re / square, -im / square)
    }
}

impl Add for Complex {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.re + other.re, self.im + other.im)
    }
}

impl Sub for Complex {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.re - other.re, self.im - other.im)
    }
}

impl Neg for Complex {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.re, -self.im)
    }
}

impl Mul for Complex {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        Self::new(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }
}

/// Solves a dense system by rows, with row interchanges.
pub(super) fn solve(mut matrix: Vec<Complex>, mut rhs: Vec<Complex>) -> EResult<Vec<Complex>> {
    let n = rhs.len();
    let size = |c: Complex| c.re.abs() + c.im.abs();
    for k in 0..n {
        let mut pivot = k;
        for row in k + 1..n {
            if size(matrix[row * n + k]) > size(matrix[pivot * n + k]) {
                pivot = row;
            }
        }
        if pivot != k {
            for column in k..n {
                matrix.swap(pivot * n + column, k * n + column);
            }
            rhs.swap(pivot, k);
        }
        let inverse = matrix[k * n + k].inverse();
        if !inverse.re.is_finite() || !inverse.im.is_finite() {
            return Err(invalid(
                "a frequency is a natural frequency without damping; give it some damping or move the frequency.",
            ));
        }
        let (above, below) = matrix.split_at_mut((k + 1) * n);
        let line = &above[k * n + k + 1..];
        for (i, row) in below.chunks_exact_mut(n).enumerate() {
            let factor = row[k] * inverse;
            if factor == Complex::default() {
                continue;
            }
            for (value, u) in row[k + 1..].iter_mut().zip(line) {
                *value = *value - factor * *u;
            }
            rhs[k + 1 + i] = rhs[k + 1 + i] - factor * rhs[k];
        }
    }
    for k in (0..n).rev() {
        let mut sum = rhs[k];
        for column in k + 1..n {
            sum = sum - matrix[k * n + column] * rhs[column];
        }
        rhs[k] = sum * matrix[k * n + k].inverse();
        finite(&[rhs[k].re, rhs[k].im])?;
    }
    Ok(rhs)
}
