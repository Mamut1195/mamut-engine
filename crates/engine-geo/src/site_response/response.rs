//! Equivalent linear iteration and its results.
use super::complex::Complex;
use super::fourier::Fourier;
use super::waves::{Medium, Waves};
use super::{finite, invalid, positive, Column, Input, Record};
use engine_core::math;
use engine_core::{EResult, Real};

/// Points of the longest record: with it, each layer takes 4 MB.
const LONGEST: usize = 1 << 18;

/// How the modulus and the damping are looked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Iteration {
    /// Strain that enters the curves over the largest one, in (0, 1]. It is usually 0.65, or
    /// `(M − 1)/10` for an earthquake of magnitude `M`.
    pub strain_ratio: Real,
    /// Largest relative change of modulus and damping in the last iteration.
    pub tolerance: Real,
    /// Iterations allowed.
    pub limit: usize,
}

impl Default for Iteration {
    /// Ratio of 0.65, tolerance of 0.001 and 100 iterations.
    fn default() -> Self {
        Self {
            strain_ratio: 0.65,
            tolerance: 1e-3,
            limit: 100,
        }
    }
}

/// State of a layer. The strain and stress are those of its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerResponse {
    /// Largest shear strain, as a fraction.
    pub strain: Real,
    /// Largest shear stress, Pa.
    pub stress: Real,
    /// Secant shear modulus used, Pa.
    pub modulus: Real,
    /// Damping used, as a fraction.
    pub damping: Real,
}

/// Motion of the column.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    /// State of each layer, from the surface down.
    pub layers: Vec<LayerResponse>,
    /// Times that the waves were solved.
    pub iterations: usize,
    waves: Waves,
    fourier: Fourier,
    input: Vec<Complex>,
    step: Real,
    /// Points of the record.
    length: usize,
}

impl Column {
    /// Response to a record at the rock, with the modulus and damping of each layer that go with
    /// `strain_ratio` times its largest strain.
    ///
    /// Behind the record go as many zeros as points it has, or more, for the soil to come to
    /// rest. If it still moves at the end, which happens in thick columns with little damping,
    /// that motion would come back at the start: add zeros to the record.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for data out of range, a
    /// record of less than 2 points or more than 262144, or an iteration that does not
    /// settle.
    pub fn response(
        &self,
        record: &Record,
        input: Input,
        iteration: &Iteration,
    ) -> EResult<Response> {
        self.check()?;
        positive(iteration.strain_ratio, "strain ratio")?;
        positive(iteration.tolerance, "tolerance")?;
        if iteration.strain_ratio > 1.0 {
            return Err(invalid("the strain ratio must not be above 1."));
        }
        positive(record.step, "time step (s)")?;
        let length = record.acceleration.len();
        if !(2..=LONGEST).contains(&length) {
            return Err(invalid(format!(
                "the record must have from 2 to {LONGEST} points."
            )));
        }
        for a in &record.acceleration {
            finite(*a, "acceleration (m/s²)")?;
        }
        let fourier = Fourier::new((2 * length).next_power_of_two());
        let spectrum = fourier.forward(&record.acceleration);
        let mut state: Vec<(Real, Real)> = self.layers.iter().map(|l| l.curve.at(0.0)).collect();
        for iterations in 1..=iteration.limit {
            let media = self
                .layers
                .iter()
                .zip(&state)
                .map(|(l, (ratio, damping))| Medium {
                    thickness: l.thickness,
                    density: l.density,
                    modulus: ratio * l.density * l.velocity * l.velocity,
                    damping: *damping,
                });
            let mut response = Response {
                layers: Vec::new(),
                iterations,
                waves: Waves::new(media.collect(), self.rock, input),
                fourier: fourier.clone(),
                input: spectrum.clone(),
                step: record.step,
                length,
            };
            response.solve()?;
            let next: Vec<(Real, Real)> = self
                .layers
                .iter()
                .zip(&response.layers)
                .map(|(l, r)| l.curve.at(iteration.strain_ratio * r.strain))
                .collect();
            let change = |(old, new): (&(Real, Real), &(Real, Real))| {
                let relative = |a: Real, b: Real| {
                    if a == b {
                        0.0
                    } else {
                        (a - b).abs() / a.max(b)
                    }
                };
                relative(old.0, new.0).max(relative(old.1, new.1))
            };
            if state.iter().zip(&next).map(change).fold(0.0, Real::max) <= iteration.tolerance {
                return Ok(response);
            }
            state = next;
        }
        Err(invalid(format!(
            "the modulus and damping do not settle in {} iterations; allow more or a larger \
             tolerance, and check that the curves are smooth.",
            iteration.limit
        )))
    }
}

impl Response {
    /// Frequency of a term, rad/s.
    fn omega(&self, term: usize) -> Real {
        2.0 * std::f64::consts::PI * term as Real / (self.fourier.length() as Real * self.step)
    }

    fn solve(&mut self) -> EResult<()> {
        let n = self.waves.media().len();
        let mut strains = vec![Vec::with_capacity(self.input.len()); n];
        for (i, input) in self.input.iter().enumerate() {
            let motion = self.waves.at(self.omega(i));
            for (all, strain) in strains.iter_mut().zip(&motion.strains) {
                all.push(*strain * *input);
            }
        }
        for (medium, strain) in self.waves.media().iter().zip(strains) {
            let modulus = medium.complex_modulus();
            let stress = strain.iter().map(|s| *s * modulus);
            let stress = largest(&self.fourier.backward(stress));
            let strain = largest(&self.fourier.backward(strain.into_iter()));
            self.layers.push(LayerResponse {
                strain: finite(strain, "strain of a layer")?,
                stress: finite(stress, "stress of a layer (Pa)")?,
                modulus: medium.modulus,
                damping: medium.damping,
            });
        }
        Ok(())
    }

    /// Accelerations at the top of a layer, for the whole time with its zeros.
    fn motion(&self, layer: usize, place: Input) -> EResult<Vec<Real>> {
        let n = self.waves.media().len();
        if layer > n {
            return Err(invalid(format!(
                "there is no layer {layer}; the surface is 0 and the rock {n}."
            )));
        }
        let term = |(i, input): (usize, &Complex)| {
            let [up, down] = self.waves.at(self.omega(i)).tops[layer];
            *input
                * match place {
                    Input::Outcrop => up.times(2.0),
                    Input::Within => up + down,
                }
        };
        let motion = self
            .fourier
            .backward(self.input.iter().enumerate().map(term));
        for a in &motion {
            finite(*a, "acceleration of the soil (m/s²)")?;
        }
        Ok(motion)
    }

    /// Accelerations at the top of a layer, m/s², as many as the record had. The layer 0 gives the
    /// surface, and the number of layers the rock.
    ///
    /// `place` asks for the motion there, or for the one that the same soil would have at the
    /// surface without what is above it.
    ///
    /// # Errors
    /// `ENG-E-0010` for a layer that is not there, and `ENG-E-0008` if the motion overflows.
    pub fn acceleration(&self, layer: usize, place: Input) -> EResult<Vec<Real>> {
        let mut motion = self.motion(layer, place)?;
        motion.truncate(self.length);
        Ok(motion)
    }

    /// Largest acceleration at the top of a layer, m/s², also after the record ends.
    ///
    /// # Errors
    /// Those of [`Self::acceleration`].
    pub fn peak_acceleration(&self, layer: usize) -> EResult<Real> {
        Ok(largest(&self.motion(layer, Input::Within)?))
    }

    /// Acceleration of the surface over that of the record at a frequency, Hz, with the final
    /// modulus and damping: amplification and phase, rad.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a frequency that is not positive, and `ENG-E-0008` at a
    /// resonance without damping.
    pub fn amplification(&self, frequency: Real) -> EResult<(Real, Real)> {
        let omega = 2.0 * std::f64::consts::PI * positive(frequency, "frequency (Hz)")?;
        let [up, down] = self.waves.at(omega).tops[0];
        let ratio = up + down;
        Ok((
            finite(math::hypot(ratio.re, ratio.im), "amplification")?,
            math::atan2(ratio.im, ratio.re),
        ))
    }
}

fn largest(series: &[Real]) -> Real {
    // Not `max`, which hides values that are not numbers.
    let larger = |a: Real, b: &Real| if b.abs() <= a { a } else { b.abs() };
    series.iter().fold(0.0, larger)
}
