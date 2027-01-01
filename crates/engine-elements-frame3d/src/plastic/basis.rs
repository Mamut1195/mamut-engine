//! Curvatures that the equations of the bar use as unknowns.
use engine_core::math;
use engine_core::{EResult, Real};
use engine_elements_frame::lobatto::{Rule, INNER, SECTIONS};
use engine_linalg::{DMat, LinAlgBackend, ReferenceBackend, SymMatrix};

/// Those of each section, or the modes in which the axial force joins those between the ends.
/// The ones of both ends, which do not bend the bar, are always of their sections.
#[derive(Clone)]
pub(super) struct Basis {
    /// What each one weighs in the work.
    pub weight: [Real; SECTIONS],
    /// Curvature for a unit moment at end i and at end j.
    pub arms: [[Real; 2]; SECTIONS],
    /// As in [`Rule`], for these curvatures.
    pub deflection: [[Real; INNER + 2]; INNER],
    /// Loss of moment in each curvature for the others: `slopes` over the weight, with its place.
    pub bending: [[(usize, Real); INNER]; INNER],
    /// Curvatures of the sections in each mode.
    modes: Option<[[Real; INNER]; INNER]>,
}

impl Basis {
    pub fn sections(rule: &Rule) -> Self {
        Self {
            weight: rule.weight,
            arms: rule.position.map(|at| [at - 1.0, at]),
            deflection: rule.deflection,
            bending: std::array::from_fn(|i| {
                std::array::from_fn(|j| (j, rule.slopes[i][j] / rule.weight[i + 1]))
            }),
            modes: None,
        }
    }

    /// Modes φ of `slopes·φ = λ·weight·φ`. With equal sections, which elastic ones are, the
    /// equation of each one has no other curvature.
    pub fn modes(rule: &Rule) -> EResult<Self> {
        let square = |value: &dyn Fn(usize, usize) -> Real| {
            let at = |i| value(i / INNER, i % INNER);
            SymMatrix::new(DMat::new(
                INNER,
                INNER,
                (0..INNER * INNER).map(at).collect(),
            )?)
        };
        let inner = |i: usize| rule.weight[i + 1];
        let found = ReferenceBackend.generalized_eigen(
            &square(&|i, j| rule.slopes[i][j])?,
            &square(&|i, j| if i == j { inner(i) } else { 0.0 })?,
        )?;
        // The least weight, so that the error of the equations never counts less than that
        // of the sections.
        let weight = (0..INNER).map(inner).fold(Real::INFINITY, Real::min);
        let size = math::sqrt(weight);
        let vectors = found.vectors.values();
        let modes: [[Real; INNER]; INNER] =
            std::array::from_fn(|q| std::array::from_fn(|k| size * vectors[k * INNER + q]));
        let mut out = Self::sections(rule);
        for (q, mode) in modes.iter().enumerate() {
            out.weight[q + 1] = weight;
            out.bending[q] =
                std::array::from_fn(|j| (j, if j == q { found.eigenvalues[q] } else { 0.0 }));
            out.deflection[q] = std::array::from_fn(|power| {
                let parts = mode.iter().zip(&rule.deflection);
                parts.map(|(m, shape)| m * shape[power]).sum()
            });
        }
        out.modes = Some(modes);
        let mut arms = [[0.0; 3]; SECTIONS];
        for (row, arm) in arms.iter_mut().zip(out.arms) {
            *row = [0.0, arm[0], arm[1]];
        }
        out.project(rule, arms.as_flattened_mut());
        out.arms = arms.map(|[_, first, second]| [first, second]);
        Ok(out)
    }

    /// Curvatures or moments of the sections, after the axial value of each one, to those of
    /// this basis. By sections: one axial value and two about the axes.
    pub fn project(&self, rule: &Rule, values: &mut [Real]) {
        let Some(modes) = &self.modes else { return };
        for moment in 1..3 {
            let of: [Real; INNER] =
                std::array::from_fn(|k| rule.weight[k + 1] * values[3 * k + 3 + moment]);
            for (q, mode) in modes.iter().enumerate() {
                let sum: Real = mode.iter().zip(of).map(|(m, v)| m * v).sum();
                values[3 * q + 3 + moment] = sum / self.weight[q + 1];
            }
        }
    }

    /// Curvatures of this basis to those of the sections.
    pub fn expand(&self, values: &mut [Real]) {
        let Some(modes) = &self.modes else { return };
        for moment in 1..3 {
            let of: [Real; INNER] = std::array::from_fn(|q| values[3 * q + 3 + moment]);
            for k in 0..INNER {
                let parts = modes.iter().zip(of);
                values[3 * k + 3 + moment] = parts.map(|(mode, v)| mode[k] * v).sum();
            }
        }
    }
}
