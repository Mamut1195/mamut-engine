//! Straight bar with large displacements and small strains.
//!
//! The axis turns with the ends (corotational), and the force is `N = EA (l − L)/L`, with `L` the
//! length without force. The tangent `(EA/L) t tᵀ + (N/l)(I − t tᵀ)` is exact and symmetric.
//! The elongation comes from the displacements, `(2 X·u + u·u)/(l + l₀)`, so it keeps its digits
//! when they are small. Buckling of the bar between its ends is not checked.
use crate::vector::{add, dot, finite_vector, norm, scale, Matrix, Vector};
use crate::{finite, invalid, positive};
use engine_core::{EResult, Real};

/// Forces that a bar can take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Acts {
    /// Tension and compression.
    #[default]
    Both,
    /// Only tension, as a straight cable or a tie.
    Tension,
    /// Only compression, as a strut that rests on its ends.
    Compression,
}

/// Bar before it is placed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    unstressed_length: Real,
    ea: Real,
    load: Vector,
    acts: Acts,
}

/// Bar between two points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarState {
    /// Axial force, N, positive in tension.
    pub force: Real,
    /// Distance between the ends, m.
    pub length: Real,
    /// Unit vector from the first end to the second.
    pub direction: [Real; 3],
    /// Derivative of the force on the second end with respect to its position, N/m.
    pub stiffness: [[Real; 3]; 3],
}

impl Bar {
    /// Bar that measures `unstressed_length` m without force, of axial stiffness `ea` N.
    pub fn new(unstressed_length: Real, ea: Real) -> EResult<Self> {
        positive(unstressed_length, "Unstressed length of the bar (m)")?;
        positive(ea, "Axial stiffness EA of the bar (N)")?;
        Ok(Self {
            unstressed_length,
            ea,
            load: [0.0; 3],
            acts: Acts::Both,
        })
    }

    /// Bar that has the axial force `force` N when it measures `length` m: a pretension if the
    /// length is that of the model.
    pub fn with_force_at(length: Real, force: Real, ea: Real) -> EResult<Self> {
        positive(ea, "Axial stiffness EA of the bar (N)")?;
        let stretch = positive(
            1.0 + finite(force, "Pretension (N)")? / ea,
            "One plus the strain of the pretension",
        )?;
        Self::new(length / stretch, ea)
    }

    /// The same bar for only some forces.
    pub fn acting(self, acts: Acts) -> Self {
        Self { acts, ..self }
    }

    /// The same bar with a load in N per meter of unstressed length. Half goes to each end,
    /// which is exact for the nodes; the bar stays straight.
    pub fn with_load(self, load: [Real; 3]) -> EResult<Self> {
        finite_vector(load, "Load of the bar (N/m)")?;
        Ok(Self { load, ..self })
    }

    /// The same bar after a strain that needs no force, such as `α ΔT`. Its total load is kept.
    pub fn elongated(self, strain: Real) -> EResult<Self> {
        let factor = positive(1.0 + strain, "One plus the free strain of the bar")?;
        Ok(Self {
            unstressed_length: self.unstressed_length * factor,
            load: scale(self.load, 1.0 / factor),
            ..self
        })
    }

    /// Length without force, m.
    pub fn unstressed_length(&self) -> Real {
        self.unstressed_length
    }

    /// Axial stiffness, N.
    pub fn ea(&self) -> Real {
        self.ea
    }

    /// Load per unstressed length, N/m.
    pub fn load(&self) -> [Real; 3] {
        self.load
    }

    /// Forces and stiffness when the second end is at `chord` m from the first in the model and
    /// then moves by `relative` m with respect to it.
    ///
    /// `ENG-E-0010` if both ends coincide, where the axis has no direction.
    pub fn place(&self, chord: [Real; 3], relative: [Real; 3]) -> EResult<BarState> {
        finite_vector(chord, "Chord of the bar (m)")?;
        let now = finite_vector(add(chord, relative), "Relative displacement of the bar (m)")?;
        let (before, length) = (norm(chord), norm(now));
        if length <= 1e-12 * self.unstressed_length {
            return Err(invalid(
                "Bar: its two ends coincide; separate the nodes or make the step smaller.",
            ));
        }
        let growth = (2.0 * dot(&chord, &relative) + dot(&relative, &relative)) / (before + length);
        let elongation = (before - self.unstressed_length) + growth;
        let mut force = finite(
            self.ea * (elongation / self.unstressed_length),
            "Axial force of the bar (N)",
        )?;
        let works = match self.acts {
            Acts::Both => true,
            Acts::Tension => force >= 0.0,
            Acts::Compression => force <= 0.0,
        };
        let mut stiff = self.ea / self.unstressed_length;
        if !works {
            force = 0.0;
            stiff = 0.0;
        }
        let direction = now.map(|v| v / length);
        Ok(BarState {
            force,
            length,
            direction,
            stiffness: tangent(stiff, force, length, direction),
        })
    }
}

/// `k t tᵀ + (N/l)(I − t tᵀ)`.
pub(crate) fn tangent(axial: Real, force: Real, length: Real, t: Vector) -> Matrix {
    let turn = force / length;
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..=i {
            let identity = if i == j { turn } else { 0.0 };
            out[i][j] = identity + (axial - turn) * (t[i] * t[j]);
            out[j][i] = out[i][j];
        }
    }
    out
}
