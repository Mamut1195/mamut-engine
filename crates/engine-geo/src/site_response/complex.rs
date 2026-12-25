//! The few operations with complex numbers that the waves need.
use engine_core::math;
use engine_core::Real;
use std::ops::{Add, Div, Mul, Sub};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Complex {
    pub(super) re: Real,
    pub(super) im: Real,
}

impl Complex {
    pub(super) const ZERO: Self = Self::new(0.0, 0.0);
    pub(super) const ONE: Self = Self::new(1.0, 0.0);
    pub(super) const I: Self = Self::new(0.0, 1.0);

    pub(super) const fn new(re: Real, im: Real) -> Self {
        Self { re, im }
    }

    pub(super) fn conjugate(self) -> Self {
        Self::new(self.re, -self.im)
    }

    pub(super) fn times(self, scale: Real) -> Self {
        Self::new(self.re * scale, self.im * scale)
    }

    /// `e` raised to this number.
    pub(super) fn exponential(self) -> Self {
        let (sine, cosine) = math::sin_cos(self.im);
        Self::new(cosine, sine).times(math::exp(self.re))
    }

    /// Square root with positive real part, of a number whose real part is positive.
    pub(super) fn root(self) -> Self {
        let re = math::sqrt((math::hypot(self.re, self.im) + self.re) / 2.0);
        Self::new(re, self.im / (2.0 * re))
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

impl Mul for Complex {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        Self::new(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }
}

impl Div for Complex {
    type Output = Self;
    fn div(self, other: Self) -> Self {
        let size = other.re * other.re + other.im * other.im;
        (self * other.conjugate()).times(1.0 / size)
    }
}
