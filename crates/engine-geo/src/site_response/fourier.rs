//! Discrete transform of Fourier of real series whose length is a power of two.
use super::complex::Complex;
use engine_core::math;
use engine_core::Real;

/// Plan for a length, with its roots of one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Fourier {
    /// `exp(−2πi·k/n)` for the first half.
    roots: Vec<Complex>,
    length: usize,
}

impl Fourier {
    /// `length` must be a power of two, of at least two.
    pub(super) fn new(length: usize) -> Self {
        let angle = -2.0 * std::f64::consts::PI / length as Real;
        let root = |k: usize| {
            let (sine, cosine) = math::sin_cos(angle * k as Real);
            Complex::new(cosine, sine)
        };
        Self {
            roots: (0..length / 2).map(root).collect(),
            length,
        }
    }

    pub(super) fn length(&self) -> usize {
        self.length
    }

    /// Terms of frequency `0..=n/2` of a series, filled with zeros to the length.
    pub(super) fn forward(&self, series: &[Real]) -> Vec<Complex> {
        let value = |i: usize| Complex::new(series.get(i).copied().unwrap_or(0.0), 0.0);
        let mut data: Vec<Complex> = (0..self.length).map(value).collect();
        self.transform(&mut data);
        data.truncate(self.length / 2 + 1);
        data
    }

    /// Series with those terms; the ones of negative frequency are their conjugates.
    pub(super) fn backward(&self, terms: impl Iterator<Item = Complex>) -> Vec<Real> {
        let mut data = vec![Complex::ZERO; self.length];
        for (i, term) in terms.take(self.length / 2 + 1).enumerate() {
            // The inverse is the direct transform of the conjugates.
            data[(self.length - i) % self.length] = term;
            data[i] = term.conjugate();
        }
        data[0].im = 0.0;
        data[self.length / 2].im = 0.0;
        self.transform(&mut data);
        let scale = 1.0 / self.length as Real;
        data.into_iter().map(|v| v.re * scale).collect()
    }

    /// Radix two, in place.
    fn transform(&self, data: &mut [Complex]) {
        let n = self.length;
        let bits = n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                data.swap(i, j);
            }
        }
        let mut half = 1;
        while half < n {
            let stride = n / (2 * half);
            for block in data.chunks_exact_mut(2 * half) {
                let (low, high) = block.split_at_mut(half);
                for (k, (a, b)) in low.iter_mut().zip(high).enumerate() {
                    let turned = *b * self.roots[k * stride];
                    (*a, *b) = (*a + turned, *a - turned);
                }
            }
            half *= 2;
        }
    }
}
