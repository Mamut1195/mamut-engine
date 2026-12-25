//! Seven Lobatto sections of a bar that starts from equilibrium, plane or spatial.
//! Derivation: `provenance/ENG-ELM-010.md`.
use engine_core::math;
use engine_core::Real;

/// Integrated sections of the bar.
pub const SECTIONS: usize = 7;
/// Sections between the ends.
pub const INNER: usize = SECTIONS - 2;

/// Integration over a unit length, and the deflection that curvatures cause.
#[derive(Clone)]
pub struct Rule {
    /// From end i to end j.
    pub position: [Real; SECTIONS],
    /// They add up to one.
    pub weight: [Real; SECTIONS],
    /// Coefficients, by power, of the deflection from the chord for a unit curvature at one
    /// of the inner sections and zero at the others. The end sections only turn the chord:
    /// a hinge there does not bend the bar.
    pub deflection: [[Real; INNER + 2]; INNER],
    /// ∫ w′ w′ of each pair of those deflections.
    pub slopes: [[Real; INNER]; INNER],
}

impl Default for Rule {
    fn default() -> Self {
        Self::new()
    }
}

impl Rule {
    /// Lobatto points: the ends, the middle, and the roots of P₆′.
    pub fn new() -> Self {
        let root = math::sqrt(5.0 / 3.0);
        let far = math::sqrt((5.0 + 2.0 * root) / 11.0);
        let near = math::sqrt((5.0 - 2.0 * root) / 11.0);
        let r = 7.0 * math::sqrt(15.0);
        let (a, b, c) = (1.0 / 42.0, (124.0 - r) / 700.0, (124.0 + r) / 700.0);
        let position = [-1.0, -far, -near, 0.0, near, far, 1.0].map(|t| 0.5 * (1.0 + t));
        let mut deflection = [[0.0; INNER + 2]; INNER];
        let inner = &position[1..=INNER];
        for (j, out) in deflection.iter_mut().enumerate() {
            // Lagrange polynomial of the section.
            let mut shape = [0.0; INNER];
            shape[0] = 1.0;
            for (k, &zero) in inner.iter().enumerate() {
                if k != j {
                    for power in (0..INNER).rev() {
                        let below = if power > 0 { shape[power - 1] } else { 0.0 };
                        shape[power] = (below - zero * shape[power]) / (inner[j] - zero);
                    }
                }
            }
            // Integrated twice, and zero at both ends.
            for (power, value) in shape.iter().enumerate() {
                out[power + 2] = value / ((power + 1) * (power + 2)) as Real;
            }
            out[1] = -out[2..].iter().sum::<Real>();
        }
        let slopes = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                // The same order of sums for both halves keeps it exactly symmetric.
                let (a, b) = (&deflection[i.min(j)], &deflection[i.max(j)]);
                let mut sum = 0.0;
                for (p, a) in a.iter().enumerate().skip(1) {
                    for (q, b) in b.iter().enumerate().skip(1) {
                        sum += a * b * ((p * q) as Real / (p + q - 1) as Real);
                    }
                }
                sum
            })
        });
        Self {
            position,
            weight: [a, b, c, 128.0 / 525.0, c, b, a],
            deflection,
            slopes,
        }
    }
}
