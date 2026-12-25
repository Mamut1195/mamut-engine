//! Shear waves that go up and down through the layers at one frequency.
use super::complex::Complex;
use super::{Input, Rock};
use engine_core::math;
use engine_core::Real;

/// Linear layer with damping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Medium {
    pub(super) thickness: Real,
    pub(super) density: Real,
    /// Shear modulus, Pa.
    pub(super) modulus: Real,
    pub(super) damping: Real,
}

impl Medium {
    /// Complex modulus. Its size is the modulus, and it loses in a cycle what the damping says.
    pub(super) fn complex_modulus(&self) -> Complex {
        let d = self.damping;
        Complex::new(1.0 - 2.0 * d * d, 2.0 * d * math::sqrt(1.0 - d * d)).times(self.modulus)
    }

    fn complex_velocity(&self) -> Complex {
        self.complex_modulus().times(1.0 / self.density).root()
    }
}

/// Layers and rock whose waves are solved.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Waves {
    media: Vec<Medium>,
    /// Complex velocity of each layer.
    velocities: Vec<Complex>,
    /// `ρ·v` of each layer over that of the next one.
    ratios: Vec<Complex>,
    input: Input,
}

/// Motion at one frequency for an input of 1.
pub(super) struct Motion {
    /// Waves going up and down at the top of each layer, and of the rock.
    pub(super) tops: Vec<[Complex; 2]>,
    /// Shear strain in the middle of each layer.
    pub(super) strains: Vec<Complex>,
}

impl Waves {
    pub(super) fn new(media: Vec<Medium>, rock: Rock, input: Input) -> Self {
        let velocities: Vec<Complex> = media.iter().map(Medium::complex_velocity).collect();
        let impedance = |i: usize| velocities[i].times(media[i].density);
        let last = media.len() - 1;
        // Over a rigid base the lowest layer goes on without end, and the record is within.
        let (base, input) = match rock {
            Rock::Elastic {
                density,
                velocity,
                damping,
            } => {
                let rock = Medium {
                    thickness: 0.0,
                    density,
                    modulus: density * velocity * velocity,
                    damping,
                };
                (rock.complex_velocity().times(density), input)
            }
            Rock::Rigid => (impedance(last), Input::Within),
        };
        let next = |i: usize| if i < last { impedance(i + 1) } else { base };
        let ratios = (0..media.len()).map(|i| impedance(i) / next(i)).collect();
        Self {
            media,
            velocities,
            ratios,
            input,
        }
    }

    pub(super) fn media(&self) -> &[Medium] {
        &self.media
    }

    /// Motion at a frequency `omega`, rad/s, for a base acceleration of 1.
    ///
    /// With the depth `z` in a layer, the displacement is `A·e^{ikz} + B·e^{−ikz}`. The first
    /// term grows with the thickness, so it is taken out of each step and multiplied back, as
    /// its inverse, from the rock up: nothing overflows.
    pub(super) fn at(&self, omega: Real) -> Motion {
        let n = self.media.len();
        let mut tops = Vec::with_capacity(n + 1);
        let mut halves = Vec::with_capacity(n);
        let mut now = [Complex::ONE, Complex::ONE]; // no stress at the surface
        tops.push(now);
        for ((medium, velocity), ratio) in self.media.iter().zip(&self.velocities).zip(&self.ratios)
        {
            // e^{−ikh/2}
            let half =
                (Complex::new(0.0, -0.5 * omega * medium.thickness) / *velocity).exponential();
            let square = half * half;
            let back = now[1] * square * square;
            let (sum, difference) = (now[0] + back, (now[0] - back) * *ratio);
            now = [(sum + difference).times(0.5), (sum - difference).times(0.5)];
            tops.push(now);
            halves.push(half);
        }
        let base = match self.input {
            Input::Outcrop => now[0].times(2.0),
            Input::Within => now[0] + now[1],
        };
        let mut scale = Complex::ONE / base;
        tops[n] = tops[n].map(|w| w * scale);
        let mut strains = vec![Complex::ZERO; n];
        for i in (0..n).rev() {
            let half = halves[i];
            if omega > 0.0 {
                // u' = ik·(A·e^{ikz} − B·e^{−ikz}), with u = −a/ω² and k = ω/v.
                let [up, down] = tops[i];
                let slope = (up - down * half * half) * half * scale;
                strains[i] = Complex::I.times(-1.0 / omega) * slope / self.velocities[i];
            }
            scale = scale * half * half;
            tops[i] = tops[i].map(|w| w * scale);
        }
        Motion { tops, strains }
    }
}
