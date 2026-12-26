//! Laws of plane stress, for the layers of walls and slabs.
//!
//! Derivation in `provenance/ENG-MAT-005.md`.
use crate::{finite, positive, vector};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Parameters of [`CrackedConcrete`]: positive magnitudes, also those of compression.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrackedConcreteParams {
    /// Strength in compression, Pa.
    pub fc: Real,
    /// Strain at that strength.
    pub ec0: Real,
    /// Stress kept after crushing, Pa: from 0 to `fc`.
    pub fcu: Real,
    /// Strain where the residual stress starts, greater than `ec0`, in a zone as long as
    /// `crushing_length`.
    pub ecu: Real,
    /// Strength in tension, Pa: from 0 to `fc`.
    pub ft: Real,
    /// Energy that opens a crack, J/m²; not used without `ft`.
    pub fracture_energy: Real,
}

/// Response of a law of plane stress, for `[εx, εy, γxy]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneResponse {
    /// Stresses `[σx, σy, τxy]`, Pa.
    pub stress: [Real; 3],
    /// The symmetric part of their derivatives, Pa. All of it, unless the loss grows with
    /// strains of the same sign in both principal directions.
    pub tangent: [[Real; 3]; 3],
    /// The same with the slope of the line to the origin where the curve softens, so it is never
    /// negative. The stress over the strain never grows along the curve, so a correction with it
    /// does not go past where the energy falls.
    pub steady: [[Real; 3]; 3],
}

/// Concrete that cracks across the greatest strain and crushes along the least one: a rotating
/// smeared crack.
///
/// The principal directions of stress are those of strain, and along each one the stress is
/// that of a uniaxial curve. In compression, a parabola, a straight softening, and a residual
/// stress; in tension, a line of slope 2 fc/ec0 up to ft and a straight softening. There is no
/// Poisson effect, and no gain or loss of strength from one direction to the other.
///
/// The softening parts belong to a zone of the size of the element, so the energy of a crack
/// and that of a crushed zone do not depend on the mesh.
///
/// History is `[greatest tensile strain, greatest compressive strain]`, both as magnitudes.
/// Inside them the stress follows the line to the origin: a crack closes without a gap, and
/// what crushed keeps its loss, in any direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrackedConcrete {
    params: CrackedConcreteParams,
    /// Strain where a crack carries nothing.
    open: Real,
}

impl CrackedConcrete {
    /// Values of the history.
    pub const STATE_LEN: usize = 2;

    /// Law for elements of `size` meters. `ecu` belongs to `crushing_length`.
    ///
    /// ENG-E-0010 for parameters out of range, or elements so large that a crack would release
    /// more energy than it takes; ENG-E-0008 for nonfinite values.
    pub fn new(
        mut params: CrackedConcreteParams,
        crushing_length: Real,
        size: Real,
    ) -> EResult<Self> {
        for (value, name) in [
            (params.fc, "fc (Pa)"),
            (params.ec0, "ec0"),
            (crushing_length, "crushing_length (m)"),
            (size, "Element size (m)"),
        ] {
            positive(value, name)?;
        }
        for value in [params.fcu, params.ecu, params.ft, params.fracture_energy] {
            finite(value, "Concrete parameter")?;
        }
        let CrackedConcreteParams {
            fc,
            ec0,
            fcu,
            ecu,
            ft,
            fracture_energy,
        } = params;
        let invalid = |message: String| Err(EngineError::new("ENG-E-0010", message));
        if !(0.0..=fc).contains(&fcu) || !(0.0..=fc).contains(&ft) || ecu <= ec0 {
            return invalid(
                "Concrete requires 0 ≤ fcu ≤ fc, 0 ≤ ft ≤ fc, and ecu > ec0; all are positive magnitudes."
                    .into(),
            );
        }
        params.ecu = ec0 + (ecu - ec0) * crushing_length / size;
        let modulus = 2.0 * fc / ec0;
        let mut open = 0.0;
        if ft > 0.0 {
            if fracture_energy <= 0.0 {
                return invalid("Concrete with ft needs a positive fracture_energy.".into());
            }
            open = 2.0 * fracture_energy / (ft * size);
            if open <= 1.001 * ft / modulus {
                return invalid(format!(
                    "Concrete: elements of {size} m are too large for its fracture_energy; divide them to less than {} m.",
                    2.0 * fracture_energy * modulus / (ft * ft)
                ));
            }
        }
        Ok(Self { params, open })
    }

    /// Modulus at rest, `2 fc/ec0`, Pa.
    pub fn modulus(&self) -> Real {
        2.0 * self.params.fc / self.params.ec0
    }

    /// Stress and slope of the curve for a strain never reached.
    fn envelope(&self, strain: Real) -> [Real; 2] {
        let CrackedConcreteParams {
            fc,
            ec0,
            fcu,
            ecu,
            ft,
            ..
        } = self.params;
        let modulus = self.modulus();
        if strain > 0.0 {
            let cracks = ft / modulus;
            return if strain <= cracks {
                [modulus * strain, modulus]
            } else if strain < self.open {
                let slope = ft / (self.open - cracks);
                [ft - slope * (strain - cracks), -slope]
            } else {
                [0.0, 0.0]
            };
        }
        let compression = -strain;
        if compression <= ec0 {
            let x = compression / ec0;
            [-fc * x * (2.0 - x), modulus * (1.0 - x)]
        } else if compression < ecu {
            let slope = (fc - fcu) / (ecu - ec0);
            [slope * (compression - ec0) - fc, -slope]
        } else {
            [-fcu, 0.0]
        }
    }

    /// Stress and slope along one principal direction, with the greatest strains `reached`,
    /// which include this one.
    fn along(&self, strain: Real, reached: [Real; 2]) -> [Real; 2] {
        let (reached, sense) = if strain > 0.0 {
            (reached[0], 1.0)
        } else {
            (reached[1], -1.0)
        };
        if strain.abs() >= reached {
            return self.envelope(strain);
        }
        let slope = self.envelope(sense * reached)[0] / (sense * reached);
        [slope * strain, slope]
    }

    /// Response to strains `[εx, εy, γxy]` with engineering shear strain. Writes the new
    /// history in `trial`; read again from it, the same strains give the same stress.
    ///
    /// ENG-E-0010 for a history of another size or negative; ENG-E-0008 for nonfinite values.
    pub fn respond(
        &self,
        [ex, ey, gamma]: [Real; 3],
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<PlaneResponse> {
        vector(committed, Self::STATE_LEN, "Accepted history of concrete")?;
        finite(ex + ey + gamma, "Strain")?;
        let reached = [committed[0], committed[1]];
        if reached[0] < 0.0 || reached[1] < 0.0 {
            return Err(EngineError::new(
                "ENG-E-0010",
                "Concrete: the greatest strains reached must not be negative.",
            ));
        }
        let mean = 0.5 * (ex + ey);
        let radius = math::hypot(0.5 * (ex - ey), 0.5 * gamma);
        let (e1, e2) = (mean + radius, mean - radius);
        // Cosine and sine of twice the angle of the first direction.
        let (c2, s2) = if radius > 0.0 {
            (0.5 * (ex - ey) / radius, 0.5 * gamma / radius)
        } else {
            (1.0, 0.0)
        };
        // The greatest strains include those of now: both directions share one loss, whether
        // the point is on its way or accepted.
        trial[0] = reached[0].max(e1);
        trial[1] = reached[1].max(-e2);
        let reached = [trial[0], trial[1]];
        let ([s1, t1], [s2_, t2]) = (self.along(e1, reached), self.along(e2, reached));
        let (half, across) = (0.5 * (s1 + s2_), 0.5 * (s1 - s2_));
        let stress = [half + across * c2, half - across * c2, across * s2];
        let first = [0.5 * (1.0 + c2), 0.5 * (1.0 - c2), 0.5 * s2];
        let second = [0.5 * (1.0 - c2), 0.5 * (1.0 + c2), -0.5 * s2];
        let shear = [-s2, s2, c2];
        // Half of what the greater strain takes from the stress of the other as it grows.
        let taken = |greater: Real, [stress, slope]: [Real; 2], other: Real, reached: Real| {
            if greater * other > 0.0 && greater.abs() > reached {
                0.5 * other * (slope - stress / greater) / greater
            } else {
                0.0
            }
        };
        let shared = taken(e1, [s1, t1], e2, committed[0]) + taken(e2, [s2_, t2], e1, committed[1]);
        // Directions 1 and 2 keep their slopes; the shear between them turns the stress.
        let turned = |t1: Real, t2: Real, shared: Real| {
            let turning = if radius > 1e-12 * (e1.abs() + e2.abs()) {
                across / (2.0 * radius)
            } else {
                0.25 * (t1 + t2)
            };
            std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    t1 * first[i] * first[j]
                        + t2 * second[i] * second[j]
                        + shared * (first[i] * second[j] + second[i] * first[j])
                        + turning * shear[i] * shear[j]
                })
            })
        };
        let steady = |stress: Real, slope: Real, strain: Real| {
            if slope < 0.0 {
                stress / strain
            } else {
                slope
            }
        };
        for value in stress {
            finite(value, "Stress of concrete (Pa)")?;
        }
        Ok(PlaneResponse {
            stress,
            tangent: turned(t1, t2, shared),
            steady: turned(steady(s1, t1, e1), steady(s2_, t2, e2), 0.0),
        })
    }
}
